//! Linux shell entry to an already authorised private Gallery. No root
//! discovery, directory creation or store maintenance. The worker and
//! Services remain the single command and window admission owners.

use crate::{
    dispatch::SessionToken,
    document_session::Error as SessionError,
    document_worker::{Command, Config, Event, Outcome, Refusal, Ticket},
    gallery_open_bridge::selected::Source,
    platform_services::{
        Document,
        host_bridge::{Effect, GalleryChoice, HostBridge, Request},
    },
};
use menrva_core::ArtworkStore;
use rustix::fs::{Mode, OFlags, inotify, openat};
use std::{
    fs::{self, File},
    io,
    os::{fd::AsRawFd, unix::fs::MetadataExt},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

fn require(ok: bool) -> io::Result<()> {
    ok.then_some(()).ok_or_else(|| io::Error::other("Gallery profile or lock ownership changed"))
}

fn child(parent: &File, name: &std::ffi::OsStr) -> io::Result<File> {
    let flags = OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::RDONLY;
    Ok(File::from(openat(parent, name, flags, Mode::empty())?))
}

fn verify(held: &File, named: &Path, uid: u32, forbidden: u32) -> io::Result<()> {
    let a = held.metadata()?;
    let b = fs::symlink_metadata(named)?;
    require(
        a.is_dir()
            && b.is_dir()
            && a.uid() == uid
            && a.mode() & forbidden == 0
            && a.ino() != 0
            && (a.dev(), a.ino()) == (b.dev(), b.ino()),
    )
}

/// The shell supplies its open private app directory and existing store.
/// Only a direct child store and the same profile's existing open/
/// directory are admitted. Keep this profile exclusive to the trusted user.
pub struct PrivateGallery {
    directory: File,
    gallery: File,
    locks: File,
    store: Arc<ArtworkStore>,
    root: PathBuf,
}

impl PrivateGallery {
    pub fn authorize(directory: File, store: Arc<ArtworkStore>) -> io::Result<Self> {
        let root = PathBuf::from(store.root());
        require(root.is_absolute() && root.canonicalize()?.as_os_str() == root.as_os_str())?;
        let gallery = child(&directory, root.file_name().ok_or(io::ErrorKind::InvalidInput)?)?;
        let locks = child(&directory, "open".as_ref())?;
        let profile = Self { directory, gallery, locks, store, root };
        profile.check()?;
        // The same root can have a widget's for_reading handle. Such a
        // handle cannot capture a mobile Open, even for a valid saved row.
        // Core's root capture checks the editing capability without listing,
        // reserving a child or opening (and sweeping) the store again.
        if profile.store.capture_new_artwork_destination(None).is_none() {
            return Err(io::Error::new(io::ErrorKind::PermissionDenied, "Gallery requires an editing store"));
        }
        Ok(profile)
    }

    // DocumentSession accepts a directory path. Point it at the pinned
    // directory itself, so replacing a parent cannot redirect lock creation.
    fn descriptor(&self) -> PathBuf {
        PathBuf::from(format!("/proc/self/fd/{}", self.locks.as_raw_fd()))
    }

    fn check(&self) -> io::Result<()> {
        let parent = self.root.parent().ok_or(io::ErrorKind::InvalidInput)?;
        let uid = fs::metadata("/proc/self")?.uid();
        verify(&self.directory, parent, uid, 0o077)?;
        verify(&self.gallery, &self.root, uid, 0o022)?;
        verify(&self.locks, &parent.join("open"), uid, 0o022)?;
        let gallery = self.gallery.metadata()?;
        let locks = self.locks.metadata()?;
        let by_fd = fs::metadata(self.descriptor())?;
        require(
            (gallery.dev(), gallery.ino()) != (locks.dev(), locks.ino())
                && (locks.dev(), locks.ino()) == (by_fd.dev(), by_fd.ino()),
        )
    }

    fn config(&self) -> io::Result<Config> {
        self.check()?;
        Ok(Config {
            store: Arc::clone(&self.store),
            locks: self.descriptor(),
            capacity: 4,
            request_limit: 64,
            weight_limit: 128,
        })
    }

    // Same leaf as document_session::acquire and desktop::held_artwork.
    // Only the worker takes the editing lock. A new leaf is allowed on Open.
    fn lock_leaf(&self, reviewed: &str) -> io::Result<PathBuf> {
        let mut parts = reviewed.rsplit(['/', '\\']).filter(|s| !s.is_empty());
        let member = parts.next().ok_or(io::ErrorKind::InvalidInput)?;
        let parent = parts.next().ok_or(io::ErrorKind::InvalidInput)?;
        let name: String = format!("{parent}-{member}")
            .chars()
            .map(|c| if c.is_alphanumeric() || c == '-' { c } else { '_' })
            .collect();
        Ok(self.descriptor().join(format!("{name}.lock")))
    }

    fn check_leaf(&self, path: &Path, required: bool) -> io::Result<()> {
        self.check()?;
        match fs::symlink_metadata(path) {
            Err(e) if !required && e.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e),
            Ok(m) => {
                require(
                    m.is_file() && m.nlink() == 1 && m.uid() == self.locks.metadata()?.uid() && m.mode() & 0o022 == 0,
                )?;
                if required {
                    // A worker receipt alone cannot detect an unlinked lease.
                    // A separate Linux file description must conflict with
                    // its exclusive flock. Never open a redirected leaf.
                    let flags = OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK | OFlags::RDONLY;
                    let file = File::from(rustix::fs::open(path, flags, Mode::empty())?);
                    let held = file.metadata()?;
                    require((m.dev(), m.ino()) == (held.dev(), held.ino()))?;
                    require(matches!(file.try_lock_shared(), Err(fs::TryLockError::WouldBlock)))?;
                    require(file.metadata()?.nlink() == 1)?;
                    let now = fs::symlink_metadata(path)?;
                    require((m.dev(), m.ino()) == (now.dev(), now.ino()))?;
                }
                Ok(())
            }
        }
    }
}

// An exclusive lock on a replacement is still the wrong lock. Watch just
// the interval from final admission to the receipt. A first creation of
// the leaf by DocumentSession is normal. Any removal or move invalidates it.
struct LockWatch {
    leaf: PathBuf,
    fd: std::os::fd::OwnedFd,
    source: Option<Source>,
}

impl LockWatch {
    fn arm(profile: &PrivateGallery, leaf: &Path) -> io::Result<Self> {
        use inotify::{CreateFlags as C, WatchFlags as W};
        let fd = inotify::init(C::NONBLOCK | C::CLOEXEC)?;
        inotify::add_watch(
            &fd,
            profile.descriptor(),
            W::ONLYDIR | W::DELETE | W::MOVE | W::DELETE_SELF | W::MOVE_SELF,
        )?;
        profile.check_leaf(leaf, false)?;
        Ok(Self { leaf: leaf.to_owned(), fd, source: None })
    }

    fn admits(&self, profile: &PrivateGallery) -> bool {
        profile.check_leaf(&self.leaf, true).is_ok()
            && self.unchanged()
            && self.source.as_ref().is_none_or(Source::current)
    }

    fn unchanged(&self) -> bool {
        use std::os::unix::ffi::OsStrExt;
        let Some(leaf) = self.leaf.file_name() else { return false };
        let mut buf = [std::mem::MaybeUninit::uninit(); 1024];
        let mut reader = inotify::Reader::new(&self.fd, &mut buf);
        for _ in 0..64 {
            match reader.next() {
                Err(rustix::io::Errno::WOULDBLOCK) => return true,
                Ok(event) if event.file_name().is_some_and(|name| name.to_bytes() != leaf.as_bytes()) => {}
                // Includes watch loss, directory movement and queue overflow.
                _ => return false,
            }
        }
        false
    }
}

#[derive(Debug)]
pub enum Failure {
    Profile(io::Error),
    Window(crate::platform_services::Error),
    Document(SessionError),
    Queue(Refusal),
    Busy,
    Stale,
}

impl From<io::Error> for Failure {
    fn from(error: io::Error) -> Self {
        Self::Profile(error)
    }
}

/// Run on the background executor. The window's reservation retains the
/// original OpenRequest until HostBridge reports a terminal outcome.
#[must_use]
pub struct Preparation {
    profile: Arc<PrivateGallery>,
    live: Arc<AtomicBool>,
    leaf: PathBuf,
    choice: GalleryChoice,
    source: Option<Source>,
}

#[must_use]
pub struct Ready {
    live: Arc<AtomicBool>,
    leaf: PathBuf,
    request: Request,
    source: Option<Source>,
}

impl Preparation {
    pub fn run(self) -> Result<Ready, Failure> {
        let Self { profile, live, leaf, choice, source } = self;
        if !live.load(Ordering::Acquire) || source.as_ref().is_some_and(|s| !s.current()) {
            return Err(Failure::Stale);
        }
        profile.check_leaf(&leaf, false)?;
        let request = choice.prepare(&profile.store).map_err(Failure::Document)?;
        if !live.load(Ordering::Acquire) || source.as_ref().is_some_and(|s| !s.current()) {
            return Err(Failure::Stale);
        }
        Ok(Ready { live, leaf, request, source })
    }
}

/// The worker remains attached in all three cases. A claimed failure may
/// have changed state. Do not repeat the barrier or resume normal dispatch.
#[derive(Debug)]
pub enum RetirementFailure {
    Submission(Refusal),
    Returned(Refusal),
    Failed(SessionError),
}

#[must_use]
#[derive(Debug)]
pub enum Completion {
    Bind(SessionToken),
    /// The worker confirmed BeginRetirement. Continue at Advance.
    Draining(SessionToken),
    Retained {
        token: SessionToken,
        reason: RetirementFailure,
    },
    /// Dismissed without submitting an Open. A background preparation may
    /// still own the platform reservation until its result is dropped.
    Cancelled,
    /// The submitted Open came back unclaimed, including a winning cancel.
    Unstarted(Refusal),
    Failed(SessionError),
}

/// One terminal decision with its own worker and service gate. Only Bind
/// permits a viewport. Keep Retained in the persistent failure owner.
#[must_use]
pub struct Transfer<J, D> {
    pub pump: HostBridge<J, D>,
    pub completion: Completion,
}

enum Pending {
    Open(LockWatch),
    Retirement(Ticket),
}

/// A single presentation and its worker. Keep in the persistent Studio
/// driver, including while hidden. A remount gets a fresh Gallery revision.
#[must_use]
pub struct GalleryOwner<J, D> {
    profile: Arc<PrivateGallery>,
    pump: Option<HostBridge<J, D>>,
    ticket: Ticket,
    document: Document,
    live: Arc<AtomicBool>,
    pending: Option<Pending>,
    fault: Option<Refusal>,
    #[cfg(feature = "core-adapter")]
    finder: Option<native::Finder>,
    #[cfg(feature = "core-adapter")]
    window: Option<gpui::AnyWindowHandle>,
    #[cfg(feature = "core-adapter")]
    browse: Option<gpui::WeakEntity<crate::gallery_view::native::GalleryPane>>,
}

impl<J: Send + 'static, D: Send + 'static> GalleryOwner<J, D> {
    pub fn document(&self) -> Document {
        self.document
    }

    fn available(&self) -> Result<(), Failure> {
        if self.pending.is_some() {
            return Err(Failure::Busy);
        }
        if !self.live.load(Ordering::Acquire)
            || self.pump.as_ref().ok_or(Failure::Stale)?.ticket().map_err(Failure::Queue)? != self.ticket
        {
            return Err(Failure::Stale);
        }
        self.profile.check()?;
        Ok(())
    }

    fn accept(&self, ready: &Ready) -> Result<LockWatch, Failure> {
        self.available()?;
        if !Arc::ptr_eq(&self.live, &ready.live) || ready.source.as_ref().is_some_and(|s| !s.current()) {
            return Err(Failure::Stale);
        }
        Ok(LockWatch::arm(&self.profile, &ready.leaf)?)
    }

    /// Before claim this invalidates the request. After claim, keep polling
    /// even if the Gallery window has gone away.
    pub fn cancel(&mut self) {
        self.live.store(false, Ordering::Release);
        #[cfg(feature = "core-adapter")]
        drop(self.finder.take());
        if matches!(self.pending, Some(Pending::Open(_)))
            && self.fault.is_none()
            && let Some(pump) = &self.pump
        {
            pump.cancel(self.ticket);
        }
    }

    /// Observation only. This command was already submitted. Neither a
    /// second dismissal nor a second polling turn should issue it again.
    pub fn retirement_ticket(&self) -> Option<Ticket> {
        match self.pending {
            Some(Pending::Retirement(ticket)) => Some(ticket),
            _ => None,
        }
    }

    /// Poll outside weak window updates, including after dismissal. None
    /// still owns a credit. On receipt loss retain this owner and stop.
    pub fn poll(&mut self) -> Result<Option<Transfer<J, D>>, Refusal> {
        if let Some(reason) = self.fault {
            return Err(reason);
        }
        if self.pump.is_none() || (self.pending.is_none() && self.live.load(Ordering::Acquire)) {
            return Err(Refusal::Invalid);
        }
        let completion = match self.advance() {
            Ok(None) => return Ok(None),
            Ok(Some(completion)) => completion,
            Err(reason) => {
                self.live.store(false, Ordering::Release);
                self.fault = Some(reason);
                return Err(reason);
            }
        };
        self.pending = None;
        let pump = self.pump.take().ok_or(Refusal::Protocol)?;
        Ok(Some(Transfer { pump, completion }))
    }

    fn advance(&mut self) -> Result<Option<Completion>, Refusal> {
        if let Some(Pending::Open(watch)) = &self.pending
            && watch.source.as_ref().is_some_and(|s| !s.unchanged())
        {
            self.cancel();
        }
        let pump = self.pump.as_mut().ok_or(Refusal::Protocol)?;
        let watch = match &self.pending {
            Some(Pending::Open(watch)) => watch,
            Some(Pending::Retirement(ticket)) => return poll_retirement(pump, *ticket),
            None if pump.ticket()? == self.ticket && self.ticket.generation().is_none() => {
                return Ok(Some(Completion::Cancelled));
            }
            None => return Err(Refusal::Protocol),
        };
        let Some((ticket, document, effect, revoked)) =
            pump.poll(|ticket, document, effect, revoked| (ticket, document, effect, revoked))?
        else {
            return Ok(None);
        };
        let admitted = self.live.swap(false, Ordering::AcqRel) && !revoked;
        if ticket != self.ticket || document != self.document || ticket.generation().is_some() {
            return Err(Refusal::Protocol);
        }
        let next = pump.ticket()?;
        let outcome = match effect {
            Effect::Returned(reason) if next.generation().is_none() => Completion::Unstarted(reason),
            Effect::Failed(error) if next.generation().is_none() => Completion::Failed(error),
            Effect::Opened { token, source: None } if next.generation() == Some(token) => {
                if admitted && watch.admits(&self.profile) {
                    Completion::Bind(token)
                } else {
                    match pump.idle_worker()?.submit(next, Command::BeginRetirement) {
                        Ok(()) => {
                            self.pending = Some(Pending::Retirement(next));
                            return Ok(None);
                        }
                        Err((reason, _)) => {
                            Completion::Retained { token, reason: RetirementFailure::Submission(reason) }
                        }
                    }
                }
            }
            _ => return Err(Refusal::Protocol),
        };
        Ok(Some(outcome))
    }
}

// A raw barrier has no Services reservation. HostBridge::poll would wait
// forever and HostBridge::ticket intentionally reports Busy until it drains.
fn poll_retirement<J: Send + 'static, D: Send + 'static>(
    pump: &mut HostBridge<J, D>,
    issued: Ticket,
) -> Result<Option<Completion>, Refusal> {
    let token = issued.generation().ok_or(Refusal::Protocol)?;
    let worker = pump.idle_worker()?;
    let next = worker.ticket();
    if worker.pending() != 1 || next == issued || next.generation() != Some(token) {
        return Err(Refusal::Protocol);
    }
    let Some(reply) = worker.poll()? else { return Ok(None) };
    if reply.ticket != issued || reply.current != Some(token) || worker.ticket() != next || worker.pending() != 0 {
        return Err(Refusal::Protocol);
    }
    let reason = match reply.outcome {
        Outcome::Ran(Ok(Event::Draining)) => return Ok(Some(Completion::Draining(token))),
        Outcome::Returned(reason, Command::BeginRetirement) => RetirementFailure::Returned(reason),
        Outcome::Ran(Err(error)) => RetirementFailure::Failed(error),
        _ => return Err(Refusal::Protocol),
    };
    Ok(Some(Completion::Retained { token, reason }))
}

#[cfg(feature = "core-adapter")]
pub use native::{BrowseAction, Click};

#[cfg(feature = "core-adapter")]
mod native {
    use super::*;
    use crate::{
        document_session::HostWork,
        document_worker::{DocumentWorker, WorkerHost},
        gallery_finder::native::FinderPanel,
        gallery_model::OpenRequest,
        gallery_open_bridge::{self, Host},
        gallery_view::{BrowsePick, browse::BrowseRoster, native::GalleryPane},
        platform_services::{Services, host_bridge::Denied},
        search_editor::{EditorPermit, SearchEditor},
        studio_theme::Theme,
    };
    use gpui::{App, AppContext, Entity, Window};
    use std::sync::atomic::AtomicU64;

    #[must_use]
    pub struct Click(Document, OpenRequest);

    #[must_use]
    pub struct BrowseAction {
        document: Document,
        expected: BrowseRoster,
        pick: BrowsePick,
    }

    pub(super) struct Finder(Entity<FinderPanel>, EditorPermit);

    impl Drop for Finder {
        fn drop(&mut self) {
            self.1.revoke();
        }
    }

    impl<J: Send + 'static, D: Send + 'static> GalleryOwner<J, D> {
        /// One worker for the whole Gallery -> canvas -> retire sequence.
        /// Move this owner to the persistent pump before enabling the pane.
        pub fn spawn<H: WorkerHost<Job = J, Delivery = D> + 'static>(
            profile: PrivateGallery,
            mut host: impl FnMut() -> H + Send + 'static,
        ) -> Result<Self, Failure> {
            static NEXT: AtomicU64 = AtomicU64::new(1);
            let epoch = NEXT
                .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
                .map_err(|_| Failure::Queue(Refusal::Exhausted))?;
            let profile = Arc::new(profile);
            let retained = Arc::clone(&profile);
            let worker = DocumentWorker::spawn(profile.config()?, move || {
                // The factory is owned by the worker thread until its last
                // command finishes, even if the presenting window disappears.
                let _keep_directory = &retained;
                host()
            })?;
            Ok(Self {
                ticket: worker.ticket(),
                pump: Some(HostBridge::new(worker)),
                profile,
                document: Document::Gallery(epoch),
                live: Arc::new(AtomicBool::new(true)),
                pending: None,
                fault: None,
                finder: None,
                window: None,
                browse: None,
            })
        }

        /// Install exactly once for this revision. No second window may
        /// borrow a callback or claim the current window's reservation.
        pub fn pane(
            &mut self,
            window: &Window,
            app: &mut App,
            mut route: impl FnMut(Click, &mut Window, &mut App) + 'static,
        ) -> Result<Entity<GalleryPane>, Failure> {
            self.available()?;
            if self.window.is_some() {
                return Err(Failure::Busy);
            }
            self.window = Some(window.window_handle());
            let root = self.profile.store.root();
            let document = self.document;
            Ok(app.new(move |cx| {
                GalleryPane::new(
                    root,
                    Some(Box::new(move |row, window, app| {
                        route(Click(document, row), window, app);
                    })),
                    cx,
                )
            }))
        }

        /// Attach the existing chooser-backed pane once, only on an
        /// independently authorised private owner. Never construct a second view.
        pub fn mount_browse(&mut self, pane: &Entity<GalleryPane>, window: &Window, app: &App) -> Result<(), Failure> {
            self.available()?;
            if self.window.is_some() || self.ticket.generation().is_some() {
                return Err(Failure::Busy);
            }
            if !pane.read(app).mounted_at(&self.profile.root) {
                return Err(Failure::Stale);
            }
            self.window = Some(window.window_handle());
            self.browse = Some(pane.downgrade());
            Ok(())
        }

        /// Capture alongside the root's control publication, never in the
        /// activation listener. Roster equality alone cannot prove continuity.
        pub fn browse_action(&self, pane: &Entity<GalleryPane>, window: &Window, app: &App) -> Option<BrowseAction> {
            if !self.live.load(Ordering::Acquire)
                || self.pending.is_some()
                || self.finder.is_some()
                || self.window != Some(window.window_handle())
                || pane != self.browse.as_ref()?
            {
                return None;
            }
            let (expected, pick) = pane.read(app).browse_pick(&self.profile.root)?;
            Some(BrowseAction { document: self.document, expected, pick })
        }

        /// Only for a separately admitted Open action on the original Studio
        /// publication. Row selection is never an Open. Dismissal must call cancel.
        pub fn begin_browse(
            &self,
            action: BrowseAction,
            pane: &Entity<GalleryPane>,
            services: &mut Services,
            window: &mut Window,
            app: &mut App,
            work: HostWork,
        ) -> Result<Preparation, Failure> {
            self.action_allowed(services, window)?;
            if self.finder.is_some() || work != HostWork::Settled {
                return Err(Failure::Busy);
            }
            if action.document != self.document || self.browse.as_ref().is_none_or(|original| pane != original) {
                return Err(Failure::Stale);
            }
            let (row, source) = pane
                .update(app, |gallery, cx| {
                    gallery.take_browse(&action.expected, action.pick, &self.profile.root, window, cx)
                })
                .map_err(|_| Failure::Stale)?;
            self.reserve(row, Some(source), services, window)
        }

        fn reserve(
            &self,
            row: OpenRequest,
            source: Option<Source>,
            services: &mut Services,
            window: &Window,
        ) -> Result<Preparation, Failure> {
            self.available()?;
            let leaf = self.profile.lock_leaf(row.reviewed_path().ok_or(Failure::Stale)?)?;
            let choice = services.worker_open(window, self.ticket, self.document, row).map_err(Failure::Window)?;
            Ok(Preparation { profile: self.profile.clone(), live: self.live.clone(), leaf, choice, source })
        }

        pub fn begin(
            &self,
            click: Click,
            services: &mut Services,
            window: &Window,
            work: HostWork,
        ) -> Result<Preparation, Failure> {
            self.available()?;
            if self.browse.is_some() || click.0 != self.document || self.window != Some(window.window_handle()) {
                return Err(Failure::Stale);
            }
            if self.finder.is_some() || work != HostWork::Settled {
                return Err(Failure::Busy);
            }
            self.reserve(click.1, None, services, window)
        }

        /// Call on the same window after background preparation. The Services
        /// lease checks both the ticket and the current window at submission.
        pub fn submit(
            &mut self,
            ready: Ready,
            services: &Services,
            window: &Window,
            work: HostWork,
        ) -> Result<(), Failure> {
            if self.window != Some(window.window_handle()) || self.browse.is_some() != ready.source.is_some() {
                return Err(Failure::Stale);
            }
            let mut watch = self.accept(&ready)?;
            watch.source = ready.source;
            // Arming the lock watch may itself have blocked on metadata.
            if watch.source.as_ref().is_some_and(|s| !s.current()) {
                return Err(Failure::Stale);
            }
            if self.finder.is_some() {
                return Err(Failure::Busy);
            }
            self.pump
                .as_mut()
                .ok_or(Failure::Stale)?
                .submit(services, window, self.document, work, ready.request)
                .map_err(|error| match error {
                    Denied::Platform(e) => Failure::Window(e),
                    Denied::Queue(e) => Failure::Queue(e),
                    Denied::Unsupported(_) => Failure::Queue(Refusal::Protocol),
                })?;
            self.pending = Some(Pending::Open(watch));
            Ok(())
        }

        fn action_allowed(&self, services: &Services, window: &Window) -> Result<(), Failure> {
            self.available()?;
            if self.window != Some(window.window_handle()) {
                return Err(Failure::Stale);
            }
            if services.busy() || window.has_active_prompt() {
                return Err(Failure::Busy);
            }
            Ok(())
        }

        pub fn show_finder(
            &mut self,
            editor: Entity<SearchEditor>,
            theme: Theme,
            services: &Services,
            window: &Window,
            app: &mut App,
        ) -> Result<Entity<FinderPanel>, Failure> {
            self.action_allowed(services, window)?;
            if self.finder.is_some() {
                return Err(Failure::Busy);
            }
            let permit = editor.read(app).permit().clone();
            let panel = FinderPanel::mount(self.profile.root.clone(), editor, theme, app)?;
            self.finder = Some(Finder(panel.clone(), permit));
            Ok(panel)
        }

        /// Synchronous explicit Finder intent only. It has no route to Open.
        pub fn preview(
            &self,
            source: &Entity<FinderPanel>,
            services: &Services,
            window: &Window,
            app: &mut App,
        ) -> Result<bool, Failure> {
            self.action_allowed(services, window)?;
            let finder = self.finder.as_ref().ok_or(Failure::Stale)?;
            gallery_open_bridge::public_preview(source, &finder.0, Host::ReadOnly, app).map_err(|_| Failure::Stale)
        }

        pub fn hide_finder(&mut self, app: &mut App) {
            if let Some(finder) = self.finder.take() {
                finder.1.revoke();
                finder.0.update(app, |panel, cx| panel.suspend(cx));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt, symlink};
    use std::sync::atomic::AtomicUsize;

    struct Root(PathBuf, Arc<ArtworkStore>);
    impl Root {
        fn new() -> io::Result<Self> {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let path = std::env::temp_dir().canonicalize()?.join(format!(
                "menrva-private-gallery-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::DirBuilder::new().mode(0o700).create(&path)?;
            // Open only the newly created empty test store, before installing fixtures.
            let gallery = path.join("artworks");
            fs::create_dir(&gallery)?;
            let store = ArtworkStore::open(gallery.to_string_lossy().into_owned());
            Ok(Self(path, store))
        }

        fn profile(&self) -> io::Result<PrivateGallery> {
            PrivateGallery::authorize(File::open(&self.0)?, Arc::clone(&self.1))
        }
    }

    impl Drop for Root {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_read_only_reference_to_the_same_gallery_cannot_enable_open() -> io::Result<()> {
        let root = Root::new()?;
        let locks = root.0.join("open");
        fs::create_dir(&locks)?;
        let reading = ArtworkStore::for_reading(root.1.root());
        assert!(matches!(
            PrivateGallery::authorize(File::open(&root.0)?, reading),
            Err(e) if e.kind() == io::ErrorKind::PermissionDenied
        ));
        let profile = root.profile()?;
        assert!(Arc::ptr_eq(&profile.store, &root.1));
        assert_eq!(fs::read_dir(root.0.join("artworks"))?.count(), 0);
        assert_eq!(fs::read_dir(locks)?.count(), 0);
        Ok(())
    }

    #[test]
    fn mounting_neither_provisions_nor_sweeps() -> io::Result<()> {
        let root = Root::new()?;
        let locks = root.0.join("open");
        assert!(root.profile().is_err());
        assert!(!locks.try_exists()?);
        fs::create_dir(&locks)?;
        let orphan = root.0.join("artworks/unpublished");
        fs::create_dir(&orphan)?;
        let profile = root.profile()?;
        let config = profile.config()?;
        assert!(Arc::ptr_eq(&config.store, &profile.store));
        assert!(orphan.is_dir());
        assert_eq!(fs::read_dir(config.locks)?.count(), 0);
        fs::set_permissions(&root.0, fs::Permissions::from_mode(0o755))?;
        assert!(profile.config().is_err());
        Ok(())
    }

    #[test]
    fn lock_directory_replacement_never_redirects_the_worker() -> io::Result<()> {
        let root = Root::new()?;
        let locks = root.0.join("open");
        let old = root.0.join("old");
        fs::create_dir(&locks)?;
        let profile = root.profile()?;
        let config = profile.config()?;
        fs::rename(&locks, &old)?;
        fs::create_dir(&locks)?;
        assert!(profile.config().is_err());
        assert_eq!(fs::metadata(&config.locks)?.ino(), fs::metadata(&old)?.ino());
        assert_ne!(fs::metadata(&config.locks)?.ino(), fs::metadata(&locks)?.ino());
        Ok(())
    }

    #[test]
    fn neither_replacing_nor_relocking_a_leaf_preserves_the_lease() -> io::Result<()> {
        let root = Root::new()?;
        fs::create_dir(root.0.join("open"))?;
        let profile = root.profile()?;
        let leaf = profile.lock_leaf("/artworks/Ink")?;
        let active = File::create_new(&leaf)?;
        active.try_lock().map_err(|e| io::Error::other(format!("{e:?}")))?;
        let watch = LockWatch::arm(&profile, &leaf)?;
        profile.check_leaf(&leaf, true)?;
        fs::rename(&leaf, root.0.join("prior"))?;
        let replacement = File::create_new(&leaf)?;
        assert!(profile.check_leaf(&leaf, true).is_err());
        replacement.try_lock().map_err(|e| io::Error::other(format!("{e:?}")))?;
        profile.check_leaf(&leaf, true)?;
        assert!(!watch.unchanged());
        Ok(())
    }

    #[test]
    fn a_late_lock_receipt_needs_the_same_live_browse_selection() -> io::Result<()> {
        let root = Root::new()?;
        fs::create_dir(root.0.join("open"))?;
        let profile = root.profile()?;
        let member = profile.root.join("Ink");
        fs::create_dir(&member)?;
        fs::write(member.join("artwork.json"), br#"{"name":"Ink","document":{"width":12,"height":20}}"#)?;
        let selection = Arc::new(());
        let source = Source::arm(&profile.root, &member, Arc::downgrade(&selection))?;
        let leaf = profile.lock_leaf(member.to_str().ok_or(io::ErrorKind::InvalidInput)?)?;
        let mut watch = LockWatch::arm(&profile, &leaf)?;
        watch.source = Some(source);
        assert!(!watch.admits(&profile));
        let held = File::create_new(&leaf)?;
        held.try_lock().map_err(|e| io::Error::other(format!("{e:?}")))?;
        assert!(watch.admits(&profile));
        drop(selection);
        assert!(!watch.admits(&profile));
        profile.check_leaf(&leaf, true)?;
        Ok(())
    }

    #[test]
    fn foreign_profile_link_and_aliased_lock_refuse() -> io::Result<()> {
        let root = Root::new()?;
        let foreign = Root::new()?;
        let locks = root.0.join("open");
        symlink(&foreign.0, &locks)?;
        assert!(root.profile().is_err());
        fs::remove_file(&locks)?;
        fs::create_dir(&locks)?;
        let profile = root.profile()?;
        assert!(PrivateGallery::authorize(File::open(foreign.0.as_path())?, profile.store.clone()).is_err());
        let leaf = profile.lock_leaf("/artworks/Ink 雪")?;
        let other = root.0.join("saved");
        fs::write(&other, b"preserve")?;
        symlink(&other, &leaf)?;
        assert!(profile.check_leaf(&leaf, false).is_err());
        fs::remove_file(&leaf)?;
        fs::hard_link(&other, &leaf)?;
        assert!(profile.check_leaf(&leaf, false).is_err());
        assert_eq!(fs::read(other)?, b"preserve");
        Ok(())
    }

    #[test]
    fn the_original_worker_drains_one_submitted_barrier_before_transfer() -> Result<(), String> {
        use crate::{
            app_actions::DirectCoreOnly,
            document_session::{HostWork, Leave, Next, Start},
            document_worker::DocumentWorker,
        };
        use std::{
            convert::Infallible,
            time::{Duration, Instant},
        };

        type Worker = DocumentWorker<Infallible, Infallible>;
        fn detail(e: impl std::fmt::Debug) -> String {
            format!("{e:?}")
        }
        fn wait<T>(mut step: impl FnMut() -> Result<Option<T>, Refusal>) -> Result<T, String> {
            let deadline = Instant::now() + Duration::from_secs(10);
            while Instant::now() < deadline {
                if let Some(value) = step().map_err(detail)? {
                    return Ok(value);
                }
                std::thread::yield_now();
            }
            Err("worker receipt timeout".into())
        }
        fn issue(worker: &mut Worker, command: Command<Infallible>) -> Result<Event<Infallible, Infallible>, String> {
            let ticket = worker.ticket();
            worker.submit(ticket, command).map_err(|(why, _)| detail(why))?;
            let reply = wait(|| worker.poll())?;
            assert_eq!(reply.ticket, ticket);
            match reply.outcome {
                Outcome::Ran(Ok(event)) => Ok(event),
                _ => Err("unexpected worker receipt".into()),
            }
        }
        fn stop(worker: &mut Worker) -> Result<(), String> {
            assert!(matches!(issue(worker, Command::Stop)?, Event::Stopped));
            wait(|| worker.try_join().map(|done| done.then_some(())))
        }

        let root = Root::new().map_err(detail)?;
        fs::create_dir(root.0.join("open")).map_err(detail)?;
        let spawn = || GalleryOwner::spawn(root.profile().map_err(detail)?, || DirectCoreOnly).map_err(detail);
        let mut idle = spawn()?;
        assert!(matches!(idle.poll(), Err(Refusal::Invalid)));
        idle.cancel();
        let mut cancelled = idle.poll().map_err(detail)?.ok_or("missing cancelled transfer")?;
        assert!(matches!(cancelled.completion, Completion::Cancelled));
        assert!(matches!(idle.poll(), Err(Refusal::Invalid)));
        stop(cancelled.pump.idle_worker().map_err(detail)?)?;

        // A real temporary document supplies the token. Start here at the
        // already-submitted barrier, independent of any GPUI window.
        let mut owner = spawn()?;
        let worker = owner.pump.as_mut().ok_or("worker missing")?.idle_worker().map_err(detail)?;
        let Event::Opened(token) = issue(worker, Command::Open(Start::New { width: 24, height: 18 }))? else {
            return Err("missing document".into());
        };
        let issued = worker.ticket();
        worker.submit(issued, Command::BeginRetirement).map_err(|(why, _)| detail(why))?;
        let next = worker.ticket();
        owner.pending = Some(Pending::Retirement(issued));
        owner.cancel();
        assert_eq!(owner.retirement_ticket(), Some(issued));
        let Transfer { mut pump, completion } = wait(|| owner.poll())?;
        assert!(matches!(completion, Completion::Draining(got) if got == token));
        assert_eq!(pump.ticket().map_err(detail)?, next);
        assert!(matches!(owner.poll(), Err(Refusal::Invalid)));
        let worker = pump.idle_worker().map_err(detail)?;
        assert!(matches!(issue(worker, Command::Advance)?, Event::Progress(_)));
        let Event::Reviewing(stamp) = issue(worker, Command::FinishRetirement)? else {
            return Err("review missing".into());
        };
        assert_eq!(stamp.token(), token);
        let close = Command::Commit(stamp, Leave::DiscardReviewedChanges, Next::Close, HostWork::Settled);
        assert!(matches!(issue(worker, close)?, Event::Committed { stamp: got, next: None } if got == stamp));
        stop(worker)
    }
}
