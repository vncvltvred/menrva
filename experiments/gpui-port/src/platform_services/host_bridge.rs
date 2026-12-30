//! One Studio pump, one DocumentWorker, one Services admission through the actual reply.
//!
//! Capture the ticket after polling the authoritative snapshot, before any prompt.
//! Keep the bridge in the persistent pump, outside disposable window futures. Drive
//! poll even behind hidden windows. Other commands use idle_worker() between operations.
//! The close route replaces the existing request_exit call. Never issue a second
//! clearance or a parallel Commit. Stop and join the empty worker, release the view,
//! then pass the returned permission to the existing Services::finish_exit barrier.
use super::{
    Document, Error, Pending, Services,
    exit::Exit,
    lifecycle::Clearance,
    paths::Destination,
    storage::StagedPackage,
    transfer::{CopySource, Incoming},
};
use crate::{
    dispatch::SessionToken,
    document_session::{self as session, HostWork, Leave, Next, Phase, Save, SaveResult, Snapshot, Stamp},
    document_worker::{Command, DocumentWorker, Event, Outcome, Refusal, Ticket},
};
use gpui::{App, Window};
use std::future::Future;

#[cfg(unix)]
use crate::{document_session::Start, gallery_model::OpenRequest};

// Keep these checks independent of the window toolkit and document implementation.
mod custody {
    use crate::platform_services::admission::{Gate, Held, Revision, Stale};

    pub(super) struct Claim<K, T, A> {
        pub ticket: T,
        pub current: Revision<K>,
        pub lease: Held<K, A>,
    }

    impl<K: Eq, T: Eq, A> Claim<K, T, A> {
        pub fn verify(&self, gate: &Gate<K>, current: &Revision<K>, ticket: T) -> Result<(), Stale> {
            if self.ticket != ticket || self.current != *current || !gate.owns(&self.lease) {
                return Err(Stale);
            }
            self.lease.check(current)
        }

        pub fn revoked(&self) -> bool {
            self.lease.check(&self.current).is_err()
        }

        /// Worker execution is irrevocable. A revoked UI lease never suppresses
        /// a real result, including an error that may follow a completed write.
        pub fn report<R, V>(self, value: V, apply: impl FnOnce(V, bool) -> R) -> R {
            let result = apply(value, self.revoked());
            drop(self);
            result
        }
    }
}

use custody::Claim;

enum Authority {
    Save,
    Close(Clearance),
    #[cfg(unix)]
    Open {
        _selection: OpenRequest,
    },
    #[cfg(unix)]
    Import,
}

type Reservation = Claim<SessionToken, Ticket, Authority>;

enum Intent {
    Save(Stamp, Save),
    Close(Stamp),
    #[cfg(unix)]
    Open(Start, Option<std::sync::Arc<PackageSource>>),
}

/// Only the window service constructors can create an admitted operation.
#[must_use]
pub struct Admission {
    intent: Intent,
    claim: Reservation,
}

/// No command in this worker can adopt a decoded candidate, run clipboard
/// operations, or own a fresh-only publication. Preserve every rejected payload.
/// In particular never convert a picker path to Save::As or direct SavePackage.
pub enum Request {
    Admitted(Admission),
    Incoming(Incoming),
    Copy(Pending<CopySource>),
    Replacement(Pending<super::artwork::Opened>),
    Export(Pending<Destination>),
    Staged(Pending<StagedPackage>),
}

impl Request {
    fn admission(self) -> Result<Admission, Denied> {
        match self {
            Self::Admitted(value) => Ok(value),
            other => Err(Denied::Unsupported(Box::new(other))),
        }
    }
}

pub enum Denied {
    Unsupported(Box<Request>),
    Platform(Error),
    Queue(Refusal),
}

/// Canonical Services revision for this snapshot. Use the same projection at
/// admission and submission. A dirty binding cannot prove its last saved edit.
pub fn worker_revision(ticket: Ticket, snapshot: &Snapshot) -> Result<Document, Error> {
    let stamp = snapshot.stamp;
    if ticket.generation() != Some(stamp.token()) {
        return Err(Error::Stale);
    }
    // A stale Gallery binding is dirty even if its old edit count matches.
    Ok(Document::Canvas {
        session: stamp.token(),
        edits: stamp.edits(),
        saved: (!snapshot.dirty).then_some(stamp.edits()),
    })
}

impl Services {
    /// Call only for a user-requested Gallery save. Save::As carries an
    /// already reviewed Gallery destination. Refresh the snapshot after every attempt.
    pub fn worker_save(
        &mut self,
        window: &Window,
        ticket: Ticket,
        snapshot: &Snapshot,
        target: Save,
    ) -> Result<Request, Error> {
        let current = worker_revision(ticket, snapshot)?;
        if snapshot.phase == Phase::Draining {
            return Err(Error::Busy);
        }
        if matches!(target, Save::Cancel) {
            return Err(Error::Cancelled);
        }
        let lease = self.reserve(window, current)?.with(Authority::Save);
        Ok(Request::Admitted(Admission {
            intent: Intent::Save(snapshot.stamp, target),
            claim: Claim { ticket, current, lease },
        }))
    }

    /// Call after FinishRetirement and a matching reviewing snapshot. Keep
    /// editing on prompt refusal. No caller-supplied discard flag is accepted.
    pub fn request_worker_close(
        &mut self,
        window: &mut Window,
        app: &mut App,
        ticket: Ticket,
        snapshot: &Snapshot,
    ) -> Result<impl Future<Output = Result<Request, Error>> + use<>, Error> {
        if snapshot.phase != Phase::Reviewing {
            return Err(Error::Busy);
        }
        let current = worker_revision(ticket, snapshot)?;
        let stamp = snapshot.stamp;
        let prompt = self.request_exit(window, app, current, Exit::CloseWindow)?;
        Ok(async move {
            let permission = prompt.await?;
            let lease = permission.process(&current, |proof| Ok::<_, Error>(Authority::Close(proof)))?;
            Ok(Request::Admitted(Admission { intent: Intent::Close(stamp), claim: Claim { ticket, current, lease } }))
        })
    }

    /// An empty slot can open the selected Gallery member. A live document
    /// would need a separately reviewed replacement transaction.
    #[cfg(unix)]
    pub fn worker_open(
        &mut self,
        window: &Window,
        ticket: Ticket,
        current: Document,
        selection: OpenRequest,
    ) -> Result<GalleryChoice, Error> {
        if !matches!(current, Document::Gallery(_)) || ticket.generation().is_some() {
            return Err(Error::Stale);
        }
        let lease = self.reserve(window, current)?.with(selection);
        Ok(GalleryChoice(Claim { ticket, current, lease }))
    }
}

#[cfg(unix)]
#[must_use]
pub struct GalleryChoice(Claim<SessionToken, Ticket, OpenRequest>);

#[cfg(unix)]
impl GalleryChoice {
    /// Off the UI thread, against the same store as the worker. Retain the
    /// pinned Gallery row in addition to the worker's mobile open receipt.
    pub fn prepare(self, store: &menrva_core::ArtworkStore) -> Result<Request, session::Error> {
        struct ReviewError(session::Error);
        impl From<super::admission::Stale> for ReviewError {
            fn from(_: super::admission::Stale) -> Self {
                Self(session::Error::StaleReview)
            }
        }
        let Claim { ticket, current, lease } = self.0;
        let mut reviewed = None;
        let lease = lease
            .process(&current, |selection| {
                let start = Start::reviewed(store, || selection.reviewed_path()).map_err(ReviewError)?;
                reviewed = Some(start);
                Ok::<_, ReviewError>(Authority::Open { _selection: selection })
            })
            .map_err(|e| e.0)?;
        let start = reviewed.ok_or(session::Error::StaleReview)?;
        Ok(Request::Admitted(Admission { intent: Intent::Open(start, None), claim: Claim { ticket, current, lease } }))
    }
}

// The current worker accepts a path, not an open file or decoded session.
// Freeze the exact selected bytes in the user's freshly created private session.
#[cfg(unix)]
mod package {
    use crate::platform_services::{
        Error,
        paths::{Asset, Destination, Format},
        storage::StagedPackage,
    };
    use std::{
        fs::{File, Metadata},
        io::{self, Read},
        os::unix::fs::{MetadataExt, OpenOptionsExt},
        path::Path,
    };

    const MAX_BYTES: u64 = 512 * 1024 * 1024;

    /// Hold through time-lapse adoption. The selected path is display provenance
    /// only. Subsequent reads must use the retained private source.
    #[must_use]
    pub struct PackageSource(StagedPackage);

    impl PackageSource {
        pub fn selected(&self) -> &Path {
            self.0.destination()
        }

        pub fn private_file(&self) -> &Path {
            self.0.file()
        }
    }

    fn io_error(e: io::Error) -> Error {
        Error::Storage(e.to_string())
    }

    fn exact(path: &Path) -> Result<(), Error> {
        if !path.is_absolute() || path.canonicalize().map_err(io_error)?.as_os_str() != path.as_os_str() {
            return Err(Error::Unsupported);
        }
        Ok(())
    }

    fn same(a: &Metadata, b: &Metadata) -> bool {
        a.dev() == b.dev()
            && a.ino() == b.ino()
            && a.len() == b.len()
            && a.ctime() == b.ctime()
            && a.ctime_nsec() == b.ctime_nsec()
            && a.mtime() == b.mtime()
            && a.mtime_nsec() == b.mtime_nsec()
            && b.is_file()
            && b.nlink() == 1
    }

    pub(super) struct Selection {
        original: Destination,
        before: Metadata,
        input: File,
    }

    impl Selection {
        pub fn pin(asset: Asset) -> Result<Self, Error> {
            let selected = asset.path();
            if asset.format() != Format::Package {
                return Err(Error::Unsupported);
            }
            let original = Destination::new(selected.to_owned())?;
            exact(selected)?;
            let before = selected.symlink_metadata().map_err(io_error)?;
            if !before.is_file() || before.nlink() != 1 || !(1..=MAX_BYTES).contains(&before.len()) {
                return Err(Error::Unsupported);
            }
            let input = File::open(selected).map_err(io_error)?;
            let selection = Self { original, before, input };
            selection.check()?;
            Ok(selection)
        }

        pub fn selected(&self) -> &Path {
            self.original.path()
        }

        pub(super) fn check(&self) -> Result<(), Error> {
            exact(self.selected())?;
            if !same(&self.before, &self.input.metadata().map_err(io_error)?)
                || !same(&self.before, &self.selected().symlink_metadata().map_err(io_error)?)
            {
                return Err(Error::Stale);
            }
            Ok(())
        }

        pub fn capture(self, private: &Path, gallery: &Path) -> Result<PackageSource, Error> {
            exact(private)?;
            exact(gallery)?;
            let scratch = private.symlink_metadata().map_err(io_error)?;
            if !scratch.is_dir()
                || scratch.mode() & 0o077 != 0
                || !gallery.is_dir()
                || gallery.parent() != Some(private)
                || self.selected().starts_with(private)
            {
                return Err(Error::Unsupported);
            }
            self.check()?;
            let target = Destination::new(self.selected().to_owned())?;
            let stage = StagedPackage::prepare(target, private)?;
            let mut out =
                File::options().create_new(true).write(true).mode(0o600).open(stage.file()).map_err(io_error)?;
            let n = io::copy(&mut (&self.input).take(self.before.len() + 1), &mut out).map_err(io_error)?;
            out.sync_all().map_err(io_error)?;
            self.check()?;
            if n != self.before.len() || out.metadata().map_err(io_error)?.len() != n {
                return Err(Error::Stale);
            }
            Ok(PackageSource(stage))
        }
    }
}

#[cfg(unix)]
pub use package::PackageSource;

#[cfg(unix)]
#[must_use]
pub struct PackageChoice {
    current: Document,
    lease: Pending<super::paths::Asset>,
}

#[cfg(unix)]
impl Services {
    /// Accept a Services::open receipt on the original window. A file-list
    /// paste or drop needs an explicit Open decision before calling this method.
    pub fn worker_package(
        &self,
        window: &Window,
        current: Document,
        choice: Pending<super::paths::Asset>,
    ) -> Result<PackageChoice, Error> {
        self.check_window(window)?;
        if self.closing || window.has_active_prompt() {
            return Err(Error::Busy);
        }
        if !matches!(current, Document::Gallery(_)) || !self.gate.owns(&choice) {
            return Err(Error::Stale);
        }
        choice.check(&current)?;
        Ok(PackageChoice { current, lease: choice })
    }
}

#[cfg(unix)]
#[must_use]
pub struct PinnedPackage {
    selection: package::Selection,
    current: Document,
    lease: Pending<Authority>,
}

#[cfg(unix)]
impl PackageChoice {
    /// Run off the UI thread immediately after the file picker, before the
    /// separate prompt for a private session folder.
    pub fn pin(self) -> Result<PinnedPackage, Error> {
        let mut pinned = None;
        let current = self.current;
        let lease = self.lease.process(&current, |asset| {
            pinned = Some(package::Selection::pin(asset)?);
            Ok::<_, Error>(Authority::Import)
        })?;
        lease.check(&current)?;
        Ok(PinnedPackage { selection: pinned.ok_or(Error::Stale)?, current, lease })
    }
}

#[cfg(unix)]
impl PinnedPackage {
    pub fn selected(&self) -> &std::path::Path {
        self.selection.selected()
    }

    /// Recheck the original file and chooser lease on the background task
    /// before creating anything in the selected folder. Preparation still
    /// verifies the source again when copying into the private session.
    pub fn reserve_session(
        &self,
        current: Document,
        folder: crate::studio_shell::launch::PendingFolder,
    ) -> Result<(std::path::PathBuf, crate::studio_shell::developer::Paths), &'static str> {
        const EXPIRED: &str = "Package selection expired";
        self.lease.check(&current).map_err(|_| EXPIRED)?;
        self.selection.check().map_err(|_| "Selected package changed or could not be verified")?;
        self.lease.check(&current).map_err(|_| EXPIRED)?;
        folder.reserve()
    }

    /// Use only the fresh private session created in the chosen folder and
    /// that worker's store. Capture its initial ticket before starting this
    /// background copy. The worker itself decodes the frozen package.
    pub fn prepare(
        self,
        ticket: Ticket,
        private: &std::path::Path,
        store: &menrva_core::ArtworkStore,
    ) -> Result<Request, Error> {
        let Self { selection, current, lease } = self;
        if ticket.generation().is_some() {
            return Err(Error::Stale);
        }
        lease.check(&current)?;
        let snapshot = selection.capture(private, std::path::Path::new(&store.root()))?;
        let path = snapshot.private_file().to_str().ok_or(Error::Unsupported)?;
        if !matches!(menrva_core::zip_file_kind(path.to_owned()), menrva_core::ZipKind::Other) {
            return Err(Error::Unsupported);
        }
        lease.check(&current)?;
        let start = Start::ImportPackage(snapshot.private_file().to_owned());
        Ok(Request::Admitted(Admission {
            intent: Intent::Open(start, Some(std::sync::Arc::new(snapshot))),
            claim: Claim { ticket, current, lease },
        }))
    }
}

#[derive(Clone)]
enum Expected {
    Save(Stamp),
    Close(Stamp),
    #[cfg(unix)]
    Open(Option<std::sync::Arc<PackageSource>>),
}

impl Intent {
    fn command<J>(self, current: Document, work: HostWork) -> (Expected, Command<J>) {
        match self {
            Self::Save(stamp, target) => (Expected::Save(stamp), Command::Save(stamp, target, work)),
            Self::Close(stamp) => {
                let leave = if current.dirty() { Leave::DiscardReviewedChanges } else { Leave::OnlyIfClean };
                (Expected::Close(stamp), Command::Commit(stamp, leave, Next::Close, work))
            }
            #[cfg(unix)]
            Self::Open(start, source) => (Expected::Open(source), Command::Open(start)),
        }
    }
}

/// The reply remains authoritative even if the window was revoked. Only Closed
/// can carry an OS permission. A revoked permission does not undo a real close.
#[must_use]
pub enum Effect {
    #[cfg(unix)]
    Opened {
        token: SessionToken,
        source: Option<std::sync::Arc<PackageSource>>,
    },
    Saved {
        before: Stamp,
        result: SaveResult,
    },
    Closed {
        stamp: Stamp,
        permission: Result<Pending<Clearance>, Error>,
    },
    Returned(Refusal),
    Failed(session::Error),
}

struct InFlight {
    expected: Expected,
    claim: Reservation,
}

/// This is the owner of the existing worker, not an additional queue or thread.
/// Store it for the whole worker lifetime, never in a cancellable prompt task.
#[must_use]
pub struct HostBridge<J, D> {
    worker: DocumentWorker<J, D>,
    flight: Option<InFlight>,
    fault: Option<Refusal>,
}

impl<J: Send + 'static, D: Send + 'static> HostBridge<J, D> {
    pub fn new(worker: DocumentWorker<J, D>) -> Self {
        Self { worker, flight: None, fault: None }
    }

    /// Borrow for the pump's original non-service protocol. It must drain
    /// outstanding jobs before capturing a platform ticket.
    pub fn idle_worker(&mut self) -> Result<&mut DocumentWorker<J, D>, Refusal> {
        if let Some(reason) = self.fault {
            return Err(reason);
        }
        if self.flight.is_some() {
            return Err(Refusal::Busy);
        }
        Ok(&mut self.worker)
    }

    pub fn ticket(&self) -> Result<Ticket, Refusal> {
        if let Some(reason) = self.fault {
            return Err(reason);
        }
        if self.flight.is_some() || self.worker.pending() != 0 {
            return Err(Refusal::Busy);
        }
        Ok(self.worker.ticket())
    }

    /// Submit once on the original window with the retained ingress ticket.
    /// Success only means queue admission. Denial never runs an effect.
    pub fn submit(
        &mut self,
        services: &Services,
        window: &Window,
        current: Document,
        work: HostWork,
        request: Request,
    ) -> Result<(), Denied> {
        let admission = request.admission()?;
        services.check_window(window).map_err(Denied::Platform)?;
        if services.closing || window.has_active_prompt() || work != HostWork::Settled {
            return Err(Denied::Platform(Error::Busy));
        }
        self.enqueue(&services.gate, current, work, admission)
    }

    fn enqueue(
        &mut self,
        gate: &super::admission::Gate<SessionToken>,
        current: Document,
        work: HostWork,
        Admission { intent, claim }: Admission,
    ) -> Result<(), Denied> {
        let ticket = self.ticket().map_err(Denied::Queue)?;
        claim.verify(gate, &current, ticket).map_err(|_| Denied::Platform(Error::Stale))?;
        let (expected, command) = intent.command(current, work);
        self.worker.submit(ticket, command).map_err(|(reason, _)| Denied::Queue(reason))?;
        self.flight = Some(InFlight { expected, claim });
        Ok(())
    }

    /// A winning cancellation still needs its Returned receipt. A losing one
    /// may already have changed the document. Never infer success from either.
    pub fn cancel(&self, ticket: Ticket) -> bool {
        self.flight.as_ref().is_some_and(|f| f.claim.ticket == ticket) && self.worker.cancel(ticket)
    }

    fn fault<R>(&mut self, reason: Refusal) -> Result<R, Refusal> {
        // The command may have run. Seal this pump and keep the reservation.
        self.fault = Some(reason);
        Err(reason)
    }

    /// Poll one matching receipt. Call report even after cancellation, outside
    /// any weak-window update. The bool signals a revoked UI lease. A protocol
    /// error or disconnection is uncertain and must never trigger a retry.
    pub fn poll<R>(&mut self, report: impl FnOnce(Ticket, Document, Effect, bool) -> R) -> Result<Option<R>, Refusal> {
        if let Some(reason) = self.fault {
            return Err(reason);
        }
        let Some(flight) = &self.flight else { return Ok(None) };
        if flight.claim.revoked() {
            self.worker.cancel(flight.claim.ticket);
        }
        let reply = match self.worker.poll() {
            Ok(None) => return Ok(None),
            Err(reason) => return self.fault(reason),
            Ok(Some(reply)) => reply,
        };
        let ticket = flight.claim.ticket;
        let current = flight.claim.current;
        if reply.ticket != ticket || reply.current != self.worker.ticket().generation() || self.worker.pending() != 0 {
            return self.fault(Refusal::Protocol);
        }
        let unchanged = reply.current == ticket.generation();
        let effect = match (flight.expected.clone(), reply.outcome) {
            (_, Outcome::Returned(reason, _)) if unchanged => Effect::Returned(reason),
            (_, Outcome::Ran(Err(error))) if unchanged => Effect::Failed(error),
            #[cfg(unix)]
            (Expected::Open(source), Outcome::Ran(Ok(Event::Opened(next)))) if reply.current == Some(next) => {
                Effect::Opened { token: next, source }
            }
            (Expected::Save(before), Outcome::Ran(Ok(Event::Saved(result)))) if unchanged => {
                match &result {
                    SaveResult::Saved { stamp, .. }
                        if stamp.token() == before.token()
                            && stamp.edits() == before.edits()
                            && stamp.recovery() == before.recovery()
                            && *stamp != before => {}
                    _ => return self.fault(Refusal::Protocol),
                }
                Effect::Saved { before, result }
            }
            (Expected::Close(review), Outcome::Ran(Ok(Event::Committed { stamp, next: None })))
                if stamp == review && reply.current.is_none() =>
            {
                let claim = self.flight.take().ok_or(Refusal::Protocol)?.claim;
                if claim.revoked() {
                    let effect = Effect::Closed { stamp, permission: Err(Error::Stale) };
                    return Ok(Some(claim.report(effect, |value, revoked| report(ticket, current, value, revoked))));
                }
                let permission = claim.lease.process(&current, |authority| {
                    let Authority::Close(proof) = authority else { return Err(Error::Stale) };
                    Ok(proof)
                });
                let revoked = permission.is_err();
                return Ok(Some(report(ticket, current, Effect::Closed { stamp, permission }, revoked)));
            }
            _ => return self.fault(Refusal::Protocol),
        };
        let claim = self.flight.take().ok_or(Refusal::Protocol)?.claim;
        Ok(Some(claim.report(effect, |value, revoked| report(ticket, current, value, revoked))))
    }
}

#[cfg(test)]
mod custody_tests {
    use super::custody::Claim;
    use crate::platform_services::admission::{Gate, Revision, Stale};
    use std::cell::Cell;

    #[test]
    fn wrong_window_revision_or_same_session_spent_ticket_never_rebinds() -> Result<(), Stale> {
        let mut gate = Gate::default();
        let current = Revision::Canvas { session: 8, edits: 3, saved: None };
        let claim = Claim { ticket: 12, current, lease: gate.begin(current).ok_or(Stale)? };
        claim.verify(&gate, &current, 12)?;
        assert_eq!(claim.verify(&Gate::default(), &current, 12), Err(Stale));
        assert_eq!(claim.verify(&gate, &current, 13), Err(Stale));
        for stale in [
            Revision::Canvas { session: 9, edits: 3, saved: None },
            Revision::Canvas { session: 8, edits: 4, saved: None },
            Revision::Canvas { session: 8, edits: 3, saved: Some(3) },
            Revision::Gallery(8),
        ] {
            assert_eq!(claim.verify(&gate, &stale, 12), Err(Stale));
        }
        gate.cancel();
        assert_eq!(claim.verify(&gate, &current, 12), Err(Stale));
        assert!(gate.begin(current).is_none());
        drop(claim);
        assert!(gate.begin(current).is_some());
        Ok(())
    }

    #[test]
    fn late_revocation_preserves_the_result_and_blocks_reentry_through_disposal() -> Result<(), Stale> {
        struct Payload<'a>(&'a Gate<u32>, &'a Cell<bool>);
        impl Drop for Payload<'_> {
            fn drop(&mut self) {
                self.1.set(self.0.busy());
            }
        }
        for cancelled in [false, true] {
            let mut gate = Gate::default();
            let current = Revision::Gallery(8);
            let lease = gate.begin(current).ok_or(Stale)?;
            let disposed = Cell::new(false);
            let lease = lease.process(&current, |()| Ok::<_, Stale>(Payload(&gate, &disposed)))?;
            let claim = Claim { ticket: 22, current, lease };
            if cancelled {
                gate.cancel();
            }
            let result = claim.report(Err::<(), _>("unconfirmed"), |effect, revoked| {
                assert_eq!(revoked, cancelled);
                assert!(gate.busy());
                assert!(!disposed.get());
                effect
            });
            assert_eq!(result, Err("unconfirmed"));
            assert!(disposed.get());
            assert!(gate.begin(current).is_some());
        }
        Ok(())
    }
}

#[cfg(test)]
mod owner_tests {
    use super::*;
    use crate::{
        app_actions::DirectCoreOnly, document_session::Start, document_worker::Config,
        platform_services::admission::Gate,
    };
    use std::{
        convert::Infallible,
        fs,
        path::PathBuf,
        time::{Duration, Instant},
    };

    type Worker = DocumentWorker<Infallible, Infallible>;

    struct Scratch(PathBuf);
    impl Scratch {
        fn new(name: &str) -> Result<Self, String> {
            let root = std::env::temp_dir().join(format!("menrva-bridge-{name}-{}", std::process::id()));
            fs::create_dir(&root).map_err(|e| e.to_string())?;
            Ok(Self(root))
        }
    }
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn wait<T>(mut f: impl FnMut() -> Result<Option<T>, Refusal>) -> Result<T, String> {
        let end = Instant::now() + Duration::from_secs(10);
        while Instant::now() < end {
            if let Some(value) = f().map_err(|e| format!("{e:?}"))? {
                return Ok(value);
            }
            std::thread::yield_now();
        }
        Err("worker timeout".to_owned())
    }

    fn issue(worker: &mut Worker, command: Command<Infallible>) -> Result<Event<Infallible, Infallible>, String> {
        let ticket = worker.ticket();
        worker.submit(ticket, command).map_err(|(e, _)| format!("{e:?}"))?;
        let reply = wait(|| worker.poll())?;
        assert_eq!(reply.ticket, ticket);
        match reply.outcome {
            Outcome::Ran(Ok(event)) => Ok(event),
            _ => Err("unexpected owner receipt".to_owned()),
        }
    }

    #[test]
    fn active_save_returns_owner_refusal_and_cannot_spend_the_snapshot_ticket_twice() -> Result<(), String> {
        let scratch = Scratch::new("save")?;
        let locks = scratch.0.join("locks");
        fs::create_dir(&locks).map_err(|e| e.to_string())?;
        let gallery = scratch.0.join("gallery").into_os_string().into_string().map_err(|_| "non-UTF8 gallery")?;
        let store = menrva_core::ArtworkStore::open(gallery);
        let config = Config { store, locks, capacity: 2, request_limit: 2, weight_limit: 2 };
        let mut worker = Worker::spawn(config, || DirectCoreOnly).map_err(|e| e.to_string())?;
        let Event::Opened(token) = issue(&mut worker, Command::Open(Start::New { width: 32, height: 32 }))? else {
            return Err("missing token".into());
        };
        let Event::Snapshot(snapshot) = issue(&mut worker, Command::Snapshot)? else {
            return Err("missing snapshot".into());
        };
        let ticket = worker.ticket();
        let current = worker_revision(ticket, &snapshot).map_err(|e| format!("{e:?}"))?;
        assert!(current.dirty());
        let mut bridge = HostBridge::new(worker);
        let mut gate = Gate::default();
        let admit = |gate: &mut Gate<SessionToken>| -> Result<Admission, String> {
            let lease = gate.begin(current).ok_or("busy")?.with(Authority::Save);
            Ok(Admission {
                intent: Intent::Save(snapshot.stamp, Save::Current),
                claim: Claim { ticket, current, lease },
            })
        };
        let admission = admit(&mut gate)?;
        bridge.enqueue(&gate, current, HostWork::Settled, admission).map_err(|_| "not admitted")?;
        assert!(matches!(bridge.idle_worker(), Err(Refusal::Busy)));
        let observed = wait(|| {
            bridge.poll(|id, origin, effect, revoked| {
                assert!(gate.begin(current).is_none());
                assert_eq!(id, ticket);
                assert_eq!(origin, current);
                assert!(!revoked);
                effect
            })
        })?;
        assert!(matches!(observed, Effect::Failed(session::Error::DestinationRequired)));
        assert!(!gate.busy());
        let stale = admit(&mut gate)?;
        assert!(matches!(
            bridge.enqueue(&gate, current, HostWork::Settled, stale),
            Err(Denied::Platform(Error::Stale))
        ));
        assert_eq!(bridge.ticket().map_err(|e| format!("{e:?}"))?.generation(), Some(token));
        let worker = bridge.idle_worker().map_err(|e| format!("{e:?}"))?;
        assert!(matches!(issue(worker, Command::BeginRetirement)?, Event::Draining));
        assert!(matches!(issue(worker, Command::Advance)?, Event::Progress(_)));
        let Event::Reviewing(stamp) = issue(worker, Command::FinishRetirement)? else {
            return Err("did not retire".into());
        };
        assert!(matches!(
            issue(worker, Command::Commit(stamp, Leave::DiscardReviewedChanges, Next::Close, HostWork::Settled))?,
            Event::Committed { next: None, .. }
        ));
        assert!(matches!(issue(worker, Command::Stop)?, Event::Stopped));
        wait(|| worker.try_join().map(|done| done.then_some(())))
    }

    #[test]
    fn unsupported_stage_returns_exact_lease_and_never_writes_selected_name() -> Result<(), String> {
        let f = Scratch::new("stage")?;
        let private = f.0.join("private");
        fs::create_dir(&private).map_err(|e| e.to_string())?;
        let path = f.0.join("selected.procraft");
        fs::write(&path, b"existing").map_err(|e| e.to_string())?;
        let target = Destination::new(path.clone()).map_err(|e| format!("{e:?}"))?;
        let stage = StagedPackage::prepare(target, &private).map_err(|e| format!("{e:?}"))?;
        let payload = stage.file().to_owned();
        fs::write(&payload, b"staged").map_err(|e| e.to_string())?;
        let mut gate = Gate::default();
        let current = Document::Gallery(3);
        let lease = gate.begin(current).ok_or("busy")?.with(stage);
        let Err(Denied::Unsupported(request)) = Request::Staged(lease).admission() else {
            return Err("unexpected effect".into());
        };
        let Request::Staged(original) = *request else { return Err("stage lost".into()) };
        assert!(gate.owns(&original));
        assert_eq!(fs::read(&payload).map_err(|e| e.to_string())?, b"staged");
        drop(original);
        assert!(!payload.try_exists().map_err(|e| e.to_string())?);
        assert_eq!(fs::read(path).map_err(|e| e.to_string())?, b"existing");
        assert!(!gate.busy());
        Ok(())
    }
}

#[cfg(all(test, unix))]
mod package_tests {
    use super::package::Selection;
    use crate::platform_services::{Error, paths::Asset};
    use std::{
        fs,
        os::unix::fs::{DirBuilderExt, symlink},
        path::PathBuf,
        sync::atomic::{AtomicU64, Ordering},
    };

    struct Fixture {
        root: PathBuf,
        input: PathBuf,
        private: PathBuf,
        gallery: PathBuf,
    }

    impl Fixture {
        fn new() -> Result<Self, String> {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            let root = std::env::temp_dir()
                .canonicalize()
                .map_err(detail)?
                .join(format!("menrva-import-{}-{id}", std::process::id()));
            fs::DirBuilder::new().mode(0o700).create(&root).map_err(detail)?;
            let private = root.join("session");
            let gallery = private.join("gallery");
            let input = root.join("chosen.procraft");
            let fixture = Self { root, private, gallery, input };
            for dir in [&fixture.private, &fixture.gallery] {
                fs::DirBuilder::new().mode(0o700).create(dir).map_err(detail)?;
            }
            fs::write(&fixture.input, b"boundary bytes only").map_err(detail)?;
            Ok(fixture)
        }

        fn pin(&self) -> Result<Selection, Error> {
            Selection::pin(Asset::single(std::slice::from_ref(&self.input))?)
        }
    }
    fn detail(e: impl std::fmt::Debug) -> String {
        format!("{e:?}")
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    #[test]
    fn private_import_survives_external_changes_until_its_last_owner_releases_it() -> Result<(), String> {
        let f = Fixture::new()?;
        let source = f.pin().map_err(detail)?.capture(&f.private, &f.gallery).map_err(detail)?;
        let payload = source.private_file().to_owned();
        assert_eq!(source.selected(), f.input);
        assert!(payload.starts_with(&f.private));
        assert!(!payload.starts_with(&f.gallery));
        fs::write(&f.input, b"changed after capture").map_err(detail)?;
        assert_eq!(fs::read(&payload).map_err(detail)?, b"boundary bytes only");
        drop(source);
        assert!(!payload.try_exists().map_err(detail)?);
        assert_eq!(fs::read_dir(&f.private).map_err(detail)?.count(), 1);
        assert_eq!(fs::read(&f.input).map_err(detail)?, b"changed after capture");
        Ok(())
    }

    #[test]
    fn a_stale_import_cannot_create_a_private_session_after_the_folder_prompt() -> Result<(), String> {
        use super::{Document, PackageChoice};
        use crate::{
            platform_services::admission::Gate,
            studio_shell::launch::{self, Action, PendingFolder},
        };

        #[derive(Debug)]
        enum Case {
            Replaced,
            Cancelled,
            WindowDropped,
            DifferentEpoch,
            Live,
        }
        for case in [Case::Replaced, Case::Cancelled, Case::WindowDropped, Case::DifferentEpoch, Case::Live] {
            let f = Fixture::new()?;
            let current = Document::Gallery(7);
            let mut gate = Gate::default();
            let asset = Asset::single(std::slice::from_ref(&f.input)).map_err(detail)?;
            let lease = gate.begin(current).ok_or("busy")?.with(asset);
            let pin = PackageChoice { current, lease }.pin().map_err(detail)?;
            assert!(gate.owns(&pin.lease));
            assert_eq!(pin.current, current);
            if matches!(case, Case::Replaced) {
                let original = f.root.join("original");
                fs::rename(&f.input, &original).map_err(detail)?;
                fs::copy(original, &f.input).map_err(detail)?;
            }
            let choice = launch::selected(Action::Open, vec![f.root.clone()], Some(pin.selected().to_owned()))?;
            let launch::Selection::Document { fresh, .. } = choice else { return Err("missing folder".into()) };
            let folder = PendingFolder::inspect(fresh.clone())?;
            let observed = match case {
                Case::DifferentEpoch => Document::Gallery(8),
                _ => current,
            };
            match case {
                Case::Cancelled => gate.cancel(),
                Case::WindowDropped => drop(gate),
                _ => {}
            }
            let result = pin.reserve_session(observed, folder);
            if matches!(case, Case::Live) {
                let (root, paths) = result?;
                assert_eq!(root, fresh);
                assert!(root.join("gallery").is_dir() && paths.locks.is_dir());
            } else {
                assert!(!fresh.try_exists().map_err(detail)?, "{case:?} created a session");
                assert!(result.is_err(), "{case:?} was accepted");
            }
            assert_eq!(fs::read(&f.input).map_err(detail)?, b"boundary bytes only");
        }
        Ok(())
    }

    #[test]
    fn same_byte_replacement_during_second_prompt_never_becomes_the_open_source() -> Result<(), String> {
        let f = Fixture::new()?;
        let selected = f.pin().map_err(detail)?;
        let original = f.root.join("first");
        fs::rename(&f.input, &original).map_err(detail)?;
        fs::copy(&original, &f.input).map_err(detail)?;
        assert!(matches!(selected.capture(&f.private, &f.gallery), Err(Error::Stale)));
        assert_eq!(fs::read_dir(&f.private).map_err(detail)?.count(), 1);
        assert_eq!(fs::read(&original).map_err(detail)?, fs::read(&f.input).map_err(detail)?);
        Ok(())
    }

    #[test]
    fn alias_wrong_store_and_invalid_package_size_do_not_stage() -> Result<(), String> {
        let f = Fixture::new()?;
        let selected = f.pin().map_err(detail)?;
        assert!(matches!(selected.capture(&f.private, &f.root), Err(Error::Unsupported)));
        let alias = f.root.join("alias");
        fs::hard_link(&f.input, &alias).map_err(detail)?;
        assert!(matches!(f.pin(), Err(Error::Unsupported)));
        fs::remove_file(&f.input).map_err(detail)?;
        symlink(&alias, &f.input).map_err(detail)?;
        assert!(matches!(f.pin(), Err(Error::Unsupported)));
        fs::remove_file(&f.input).map_err(detail)?;
        let empty = fs::File::create_new(&f.input).map_err(detail)?;
        assert!(matches!(f.pin(), Err(Error::Unsupported)));
        empty.set_len(512 * 1024 * 1024 + 1).map_err(detail)?;
        assert!(matches!(f.pin(), Err(Error::Unsupported)));
        assert_eq!(fs::read_dir(&f.private).map_err(detail)?.count(), 1);
        Ok(())
    }
}
