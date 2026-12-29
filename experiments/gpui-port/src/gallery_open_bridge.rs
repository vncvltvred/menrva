//! A Gallery click may open an idle document worker. A Finder action may
//! only ask the current panel for a public snapshot. Neither creates a store,
//! chooses a path, retires a document, or assumes that a cancelled open lost
//! the worker's claim. Mount once per Gallery owner and revoke on dismissal.

/// Mirrors the actual module gates in this experiment. The host still needs
/// an editing store and a worker for Open, and a live Finder panel for preview.
pub const GALLERY_OPEN: bool = cfg!(unix);
pub const FINDER_PREVIEW: bool = cfg!(target_os = "linux");

// Only the original accepted Browse view can create this selection. It
// never supplies a store or an editing lock. The owner supplies both.
#[cfg(target_os = "linux")]
pub(crate) mod selected {
    use rustix::fs::inotify::{self, CreateFlags as C, WatchFlags as W};
    use std::{
        io,
        os::fd::OwnedFd,
        path::{Component, Path, PathBuf},
        sync::{
            Weak,
            atomic::{AtomicBool, Ordering},
        },
    };

    /// Observe the admitted root, optional stack, member and marker from
    /// explicit activation through the terminal report. A rename away and
    /// back can fool a final path comparison even with the original held.
    pub(crate) struct Source {
        epoch: Weak<()>,
        events: OwnedFd,
        member: PathBuf,
        revoked: AtomicBool,
    }

    impl Source {
        pub(crate) fn arm(root: &Path, member: &Path, epoch: Weak<()>) -> io::Result<Self> {
            let local = member.strip_prefix(root).map_err(|_| io::ErrorKind::InvalidInput)?;
            if epoch.strong_count() == 0
                || !(1..=2).contains(&local.components().count())
                || !local.components().all(|part| matches!(part, Component::Normal(_)))
                || member.canonicalize()?.as_os_str() != member.as_os_str()
            {
                return Err(io::ErrorKind::InvalidInput.into());
            }
            let events = inotify::init(C::NONBLOCK | C::CLOEXEC)?;
            let moved = W::DONT_FOLLOW | W::DELETE_SELF | W::MOVE_SELF;
            let mut dir = root.to_owned();
            inotify::add_watch(&events, &dir, moved | W::ONLYDIR)?;
            for component in local.components() {
                dir.push(component);
                // Include the member's and optional stack's listing controls.
                inotify::add_watch(&events, &dir, moved | W::ONLYDIR | W::MOVE | W::DELETE | W::CREATE)?;
            }
            inotify::add_watch(&events, member.join("artwork.json"), moved | W::MODIFY | W::ATTRIB | W::CLOSE_WRITE)?;
            Ok(Self { epoch, events, member: dir, revoked: AtomicBool::new(false) })
        }

        fn live(&self) -> bool {
            self.epoch.strong_count() != 0 && !self.revoked.load(Ordering::Acquire)
        }

        pub(crate) fn current(&self) -> bool {
            if !self.live() {
                return false;
            }
            if !self.member.canonicalize().is_ok_and(|p| p.as_os_str() == self.member.as_os_str()) {
                self.revoked.store(true, Ordering::Release);
                return false;
            }
            self.unchanged()
        }

        /// The pump may poll without another filesystem walk. Ignore names
        /// unrelated to the core listing. Watch loss and overflow fail closed.
        pub(crate) fn unchanged(&self) -> bool {
            if !self.live() {
                return false;
            }
            let mut buf = [std::mem::MaybeUninit::uninit(); 1024];
            let mut reader = inotify::Reader::new(&self.events, &mut buf);
            for _ in 0..64 {
                match reader.next() {
                    Err(rustix::io::Errno::WOULDBLOCK) => return self.live(),
                    Ok(event)
                        if event.file_name().is_some_and(|name| {
                            !matches!(name.to_bytes(), b"artwork.json" | b"stack.json" | b"making.run" | b"import.run")
                        }) => {}
                    _ => break,
                }
            }
            self.revoked.store(true, Ordering::Release);
            false
        }
    }
}

#[cfg(unix)]
pub use ordinary::*;

#[cfg(unix)]
mod ordinary {
    use crate::{
        dispatch::SessionToken,
        document_session::{Error, Phase, Snapshot, Start},
        document_worker::{Command, DocumentWorker, Event, Outcome, Refusal, Ticket},
        gallery_model::OpenRequest,
    };
    use menrva_core::ArtworkStore;
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };

    /// Re-read from the shell both at ingress and before enqueue. Busy includes
    /// an active prompt, unresolved recovery choice, other modal or host work.
    #[derive(Clone, Copy)]
    pub enum Host<'a> {
        Ready,
        ReadOnly,
        Busy,
        Saving,
        Document(&'a Snapshot),
    }

    #[derive(Debug)]
    pub enum Block {
        Busy,
        Saving,
        ReadOnly,
        Stale,
        Cancelled,
        Attached(SessionToken),
        Document {
            token: SessionToken,
            phase: Phase,
            dirty: bool,
        },
        /// Receipt capture failed, or a claimed Open ran and failed.
        Owner(Error),
        /// The worker did not start this command.
        Unstarted(Refusal),
        /// Stop normal dispatch. The worker may have acquired an owner.
        ReceiptLost(Refusal),
    }

    impl Host<'_> {
        fn check(self, edit: bool) -> Result<(), Block> {
            match self {
                Self::Ready => Ok(()),
                Self::ReadOnly if !edit => Ok(()),
                Self::ReadOnly => Err(Block::ReadOnly),
                Self::Busy => Err(Block::Busy),
                Self::Saving => Err(Block::Saving),
                Self::Document(snapshot) => {
                    Err(Block::Document { token: snapshot.stamp.token(), phase: snapshot.phase, dirty: snapshot.dirty })
                }
            }
        }
    }

    fn detached<J: Send + 'static, D: Send + 'static>(
        worker: &DocumentWorker<J, D>,
        host: Host<'_>,
    ) -> Result<Ticket, Block> {
        let ticket = worker.ticket();
        if let Host::Document(snapshot) = host
            && ticket.generation() != Some(snapshot.stamp.token())
        {
            return Err(Block::Stale);
        }
        host.check(true)?;
        if let Some(token) = ticket.generation() {
            return Err(Block::Attached(token));
        }
        if worker.pending() != 0 {
            return Err(Block::Busy);
        }
        Ok(ticket)
    }

    /// Captured in the original Gallery's callback. A recycled shell,
    /// even one still holding the same detached worker, gets a new origin.
    #[derive(Clone)]
    struct Origin(Arc<AtomicBool>);

    /// A reviewed Gallery row together with its originating mount. Keep the
    /// two inseparable while delivering a click to the document driver.
    #[must_use]
    pub struct Offer {
        origin: Origin,
        request: OpenRequest,
    }

    impl Origin {
        fn check(&self) -> Result<(), Block> {
            if self.0.load(Ordering::Acquire) { Err(Block::Cancelled) } else { Ok(()) }
        }
    }

    /// One explicit attempt. After a refusal refresh the Gallery and mount a
    /// new bridge. Never retry a consumed review or silently choose a new row.
    pub struct GalleryOpenBridge {
        origin: Origin,
        ticket: Ticket,
        store: Arc<ArtworkStore>,
        started: bool,
    }

    impl GalleryOpenBridge {
        /// Pass the same authorised store as the worker Config. A reading
        /// store cannot issue a GalleryMobileOpen, even if mislabelled Ready.
        pub fn mount<J: Send + 'static, D: Send + 'static>(
            store: Arc<ArtworkStore>,
            worker: &DocumentWorker<J, D>,
            host: Host<'_>,
        ) -> Result<Self, Block> {
            Ok(Self {
                origin: Origin(Arc::new(AtomicBool::new(false))),
                ticket: detached(worker, host)?,
                store,
                started: false,
            })
        }

        /// Bind this callback once when mounting a declarative GalleryView.
        /// GalleryPane hosts should use handoff instead.
        pub fn capture(&self) -> impl Fn(OpenRequest) -> Offer + use<> {
            let origin = self.origin.clone();
            move |request| Offer { origin: origin.clone(), request }
        }

        #[cfg(feature = "core-adapter")]
        pub fn handoff(
            &self,
            mut route: impl FnMut(Offer, &mut gpui::Window, &mut gpui::App) + 'static,
        ) -> crate::gallery_view::native::OpenHandoff {
            let capture = self.capture();
            Box::new(move |request, window, app| route(capture(request), window, app))
        }

        fn current<J: Send + 'static, D: Send + 'static>(
            &self,
            origin: &Origin,
            worker: &DocumentWorker<J, D>,
            host: Host<'_>,
        ) -> Result<(), Block> {
            if !Arc::ptr_eq(&origin.0, &self.origin.0) || self.ticket != worker.ticket() {
                return Err(Block::Stale);
            }
            origin.check()?;
            detached(worker, host)?;
            Ok(())
        }

        pub fn begin<J: Send + 'static, D: Send + 'static>(
            &mut self,
            offer: Offer,
            worker: &DocumentWorker<J, D>,
            host: Host<'_>,
        ) -> Result<Review, Block> {
            let Offer { origin, request } = offer;
            self.current(&origin, worker, host)?;
            if self.started {
                return Err(Block::Busy);
            }
            self.started = true;
            Ok(Review { origin, request, store: Arc::clone(&self.store) })
        }

        /// Revokes even a completed background result. After submit, use
        /// Opening::cancel instead and keep polling through its final receipt.
        pub fn cancel(&mut self) -> bool {
            !self.origin.0.swap(true, Ordering::AcqRel)
        }

        pub fn submit<'a, J: Send + 'static, D: Send + 'static>(
            &mut self,
            reviewed: Reviewed,
            worker: &'a mut DocumentWorker<J, D>,
            host: Host<'_>,
        ) -> Result<Opening<'a, J, D>, Block> {
            self.current(&reviewed.origin, worker, host)?;
            self.cancel();
            let start = reviewed.start?;
            let ticket = self.ticket;
            worker.submit(ticket, Command::Open(start)).map_err(|(reason, _)| Block::Unstarted(reason))?;
            Ok(Opening { worker, ticket, held: Some(reviewed.request) })
        }
    }

    impl Drop for GalleryOpenBridge {
        fn drop(&mut self) {
            self.cancel();
        }
    }

    #[must_use]
    pub struct Review {
        origin: Origin,
        request: OpenRequest,
        store: Arc<ArtworkStore>,
    }

    #[must_use]
    pub struct Reviewed {
        origin: Origin,
        request: OpenRequest,
        start: Result<Start, Block>,
    }

    impl Review {
        /// Run on the background executor. Keep the original row pinned
        /// across both Start::reviewed checks and the worker's own checks.
        pub fn run(self) -> Reviewed {
            let Self { origin, request, store } = self;
            let start =
                origin.check().and_then(|()| Start::reviewed(&store, || request.reviewed_path()).map_err(Block::Owner));
            Reviewed { origin, request, start }
        }
    }

    /// Exclusive worker borrow prevents a second consumer stealing this
    /// receipt. The shell must drive it to completion even while closing.
    #[must_use = "poll through the terminal open receipt, including after cancellation"]
    pub struct Opening<'a, J, D> {
        worker: &'a mut DocumentWorker<J, D>,
        ticket: Ticket,
        held: Option<OpenRequest>,
    }

    impl<J: Send + 'static, D: Send + 'static> Opening<'_, J, D> {
        /// False includes a worker that already claimed the open. Its actual
        /// token or error still belongs to this driver, even after UI dismissal.
        pub fn cancel(&self) -> bool {
            self.held.is_some() && self.worker.cancel(self.ticket)
        }

        /// Only Ok(None) is pending. A late success must use normal document
        /// binding or retirement, never abandonment or an automatic reopen.
        pub fn poll(&mut self) -> Result<Option<SessionToken>, Block> {
            if self.held.is_none() {
                return Err(Block::Stale);
            }
            let reply = match self.worker.poll() {
                Ok(None) => return Ok(None),
                Ok(Some(reply)) => reply,
                Err(reason) => {
                    self.held = None;
                    return Err(Block::ReceiptLost(reason));
                }
            };
            self.held = None;
            if reply.ticket != self.ticket || reply.current != self.worker.ticket().generation() {
                return Err(Block::ReceiptLost(Refusal::Protocol));
            }
            match reply.outcome {
                Outcome::Ran(Ok(Event::Opened(token))) if reply.current == Some(token) => Ok(Some(token)),
                Outcome::Ran(Err(error)) if reply.current.is_none() => Err(Block::Owner(error)),
                Outcome::Returned(reason, Command::Open(_)) if reply.current.is_none() => Err(Block::Unstarted(reason)),
                _ => Err(Block::ReceiptLost(Refusal::Protocol)),
            }
        }
    }

    /// Synchronous keyboard route, after the shell's focus and IME checks.
    /// Never queue a selection-free command to run against a later selection.
    /// Pointer actions retain FinderPanel's own per-choice witness. The panel
    /// owns its held read lease, public pixels and cancellation, with no worker.
    #[cfg(all(target_os = "linux", feature = "core-adapter"))]
    pub fn public_preview(
        source: &gpui::Entity<crate::gallery_finder::native::FinderPanel>,
        current: &gpui::Entity<crate::gallery_finder::native::FinderPanel>,
        host: Host<'_>,
        app: &mut gpui::App,
    ) -> Result<bool, Block> {
        if source != current {
            return Err(Block::Stale);
        }
        host.check(false)?;
        Ok(current.update(app, |panel, cx| panel.command(crate::gallery_finder::FinderCommand::Preview, cx)))
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use crate::gallery_view::GalleryView;
        use std::{fs, io, path::PathBuf, sync::atomic::AtomicUsize};

        #[test]
        fn read_only_allows_only_inspection_and_saving_blocks_both() {
            assert!(Host::ReadOnly.check(false).is_ok());
            assert!(matches!(Host::ReadOnly.check(true), Err(Block::ReadOnly)));
            for editing in [false, true] {
                assert!(matches!(Host::Busy.check(editing), Err(Block::Busy)));
                assert!(matches!(Host::Saving.check(editing), Err(Block::Saving)));
            }
        }

        struct Root(PathBuf);
        impl Drop for Root {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }

        #[test]
        fn a_reading_store_cannot_upgrade_a_reviewed_row() -> io::Result<()> {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let path = std::env::temp_dir().join(format!(
                "menrva-bridge-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&path)?;
            let root = Root(path);
            let member = root.0.join("saved");
            fs::create_dir(&member)?;
            let marker = member.join("artwork.json");
            let bytes = br#"{"name":"Ink","document":{"width":16,"height":24}}"#;
            fs::write(&marker, bytes)?;
            let path = root.0.to_string_lossy().into_owned();
            let mut view = GalleryView::new(path.clone());
            let listing = view.refresh().read();
            assert!(view.publish(listing));
            let reply = view.next_thumbnail().ok_or_else(|| io::Error::other("review"))?.read();
            assert!(view.publish_thumbnail(reply));
            let token = view.rows().next().ok_or_else(|| io::Error::other("row"))?.token;
            assert!(view.select(&token));
            let request = view.take_open(&token).map_err(|_| io::Error::other("Open"))?;
            assert!(view.take_open(&token).is_err());
            let review = Review {
                request,
                origin: Origin(Arc::new(AtomicBool::new(false))),
                store: ArtworkStore::for_reading(path),
            };
            let result = std::thread::spawn(move || review.run()).join().map_err(|_| io::Error::other("worker"))?;
            assert!(matches!(result.start, Err(Block::Owner(Error::LocationChanged))));
            assert!(result.request.reviewed_path().is_some());
            assert_eq!(fs::read(marker)?, bytes);
            assert_eq!(fs::read_dir(&root.0)?.count(), 1);
            assert_eq!(fs::read_dir(&member)?.count(), 1);
            Ok(())
        }
    }
}
