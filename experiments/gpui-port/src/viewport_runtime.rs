//! Worker half of the reference viewport. Studio keeps its existing Gate,
//! NativeViewport and scene acknowledgement. No extra queue or render thread.

use std::time::Instant;

/// One per live connection. Retain just the latest absolute draw deadline
/// and at most one retry after actual queue progress. A timer callback only
/// checks this slot. It never captures a task, image or session.
pub struct FrameWake<G> {
    generation: G,
    due: Option<Instant>,
    congested: bool,
}

impl<G: Copy + Eq> FrameWake<G> {
    pub fn new(generation: G) -> Self {
        Self { generation, due: None, congested: false }
    }

    /// Called by Host::wake. None also disarms the slot on resize or close.
    pub fn replace(&mut self, generation: G, due: Option<Instant>) -> bool {
        if generation != self.generation {
            return false;
        }
        self.due = due;
        self.congested = false;
        true
    }

    pub fn deadline(&self) -> Option<Instant> {
        self.due
    }

    /// Call after Full or Busy. An already elapsed deadline must not turn
    /// backpressure into an immediate retry loop.
    pub fn defer(&mut self, generation: G) {
        if generation == self.generation {
            self.due = None;
            self.congested = true;
        }
    }

    /// Return true once for Studio::request_frame. Misordered or duplicate
    /// callbacks cannot consume another connection's deadline.
    pub fn take(&mut self, generation: G, now: Instant, worker_progress: bool) -> bool {
        if generation != self.generation
            || !(self.due.is_some_and(|at| now >= at) || (worker_progress && self.congested))
        {
            return false;
        }
        self.replace(generation, None)
    }
}

// A detached UI keeps no artwork, device or image alive. The pool counts
// payload leases only. It cannot witness a compositor or GPU fence.
#[cfg(any(test, feature = "native-viewport"))]
struct Retirement<G, S> {
    token: G,
    session: std::sync::Weak<S>,
    pool: crate::staging::StagingPool,
}

#[cfg(any(test, feature = "native-viewport"))]
impl<G: Copy + Eq, S> Retirement<G, S> {
    fn settled(&self, current: Option<G>, pending: usize) -> bool {
        current == Some(self.token) && pending == 0 && self.empty()
    }

    fn empty(&self) -> bool {
        self.pool.in_use() == (crate::staging::InUse { frames: 0, bytes: 0 })
    }

    fn resumes(&self, next: G, session: &std::sync::Weak<S>) -> bool {
        next != self.token && session.ptr_eq(&self.session) && self.empty()
    }
}

#[cfg(feature = "native-viewport")]
pub mod native {
    use std::{
        marker::PhantomData,
        sync::{Arc, Weak},
        time::Instant,
    };

    use menrva_core::{CanvasSession, TouchCommand};
    use menrva_gpu::{Gpu, GpuError};

    use super::FrameWake;
    use crate::{
        app_actions::{AppActionHost, Plan, Support},
        dispatch::{ActionResult, Reject, SessionToken},
        document_session::HostWork,
        document_worker::{Command, DocumentWorker, Refusal, Ticket, WorkerHost},
        frame_publisher::{FrameTask, Reply},
        native_viewport::{Binding, NativeViewport, SessionSource, SourceError, ViewError},
        staging::StagingPool,
        viewport::TargetLimits,
    };

    /// Implement on the binary's existing native::Job by forwarding its two
    /// consuming methods. The library never receives a Window or an Entity.
    pub trait Job: Send + 'static {
        type Delivery: Send + 'static;

        fn run(self, source: &mut SessionSource) -> Self::Delivery;
        fn cancel(self, reason: SourceError) -> Self::Delivery;
    }

    // Also usable directly by a headless qualification host, without Studio.
    impl Job for FrameTask<CanvasSession> {
        type Delivery = Reply<SourceError>;

        fn run(self, source: &mut SessionSource) -> Self::Delivery {
            FrameTask::run(self, source)
        }

        fn cancel(self, reason: SourceError) -> Self::Delivery {
            FrameTask::cancel(self, reason)
        }
    }

    pub type Worker<J> = DocumentWorker<Request<J>, Receipt<<J as Job>::Delivery>>;

    /// After the matching close review, with ingress sealed and every gate
    /// ticket returned. Use the same pool as this connection's renderer.
    /// Detach without querying the device, even if it was lost during review.
    pub fn retire_presentation(
        view: &mut NativeViewport,
        pool: &StagingPool,
        token: SessionToken,
        session: &Weak<CanvasSession>,
    ) -> Result<Retired, ViewError> {
        view.attach(None)?;
        Ok(Retired(super::Retirement { token, session: session.clone(), pool: pool.clone() }))
    }

    /// Drop after Commit succeeds. A refused commit can instead restore the
    /// binding once, after the document owner reports a new active token.
    #[must_use]
    pub struct Retired(super::Retirement<SessionToken, CanvasSession>);

    impl Retired {
        /// Only declares the UI's share of the handoff. The worker also
        /// checks its own host work. Ordinary saves keep their visible front.
        pub fn work<J: Job>(&self, worker: &Worker<J>) -> HostWork {
            if self.0.settled(worker.ticket().generation(), worker.pending()) {
                HostWork::Settled
            } else {
                HostWork::Outstanding
            }
        }

        pub fn restore<J>(self, next: SessionToken) -> Request<J> {
            Request { token: next, operation: Operation::Restore(self) }
        }
    }

    enum Operation<J> {
        Bind,
        Draw(J),
        Restore(Retired),
    }

    #[must_use]
    pub struct Request<J> {
        token: SessionToken,
        operation: Operation<J>,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Refused {
        Queue(Refusal),
        Owner(Reject),
        WrongSession,
        NotBound,
        PreviousBindFailed,
    }

    /// An unstarted job still has to release its exact publisher slot via
    /// Studio::finish. Keep the actual refusal separate from the no-draw reply.
    #[must_use]
    pub enum Receipt<D> {
        Bound {
            token: SessionToken,
            session: Weak<CanvasSession>,
            binding: Box<Binding>,
        },
        BindFailed {
            token: SessionToken,
            error: SourceError,
        },
        /// The producer ran. Publication still validates the result, including loss.
        Finished {
            token: SessionToken,
            delivery: D,
        },
        Unstarted {
            token: SessionToken,
            reason: Refused,
            cancelled: Option<D>,
        },
    }

    impl<J: Job> Request<J> {
        /// Submit once after Opened or a committed replacement. Resumed uses
        /// the original producer and does not bind a second device.
        pub fn bind(token: SessionToken) -> Self {
            Self { token, operation: Operation::Bind }
        }

        pub fn draw(token: SessionToken, job: J) -> Self {
            Self { token, operation: Operation::Draw(job) }
        }

        /// Pass the worker ticket captured at admission. The queue checks
        /// thread, serial and generation, including unread completions.
        pub fn submit(
            self,
            worker: &mut Worker<J>,
            ticket: Ticket,
            wake: &mut FrameWake<SessionToken>,
        ) -> Result<(), (Refusal, Command<Self>)> {
            let token = self.token;
            if ticket.generation() != Some(token) || token != wake.generation {
                return Err((Refusal::Stale, Command::Frame(self)));
            }
            let result = worker.submit(ticket, Command::Frame(self));
            match &result {
                Ok(()) => {
                    wake.replace(token, None);
                }
                Err((Refusal::Full | Refusal::Busy, _)) => wake.defer(token),
                Err(_) => {}
            }
            result
        }

        /// Only for immediate submission refusal, Returned or FrameRefused.
        /// A cancellation attempt by itself does not establish non-execution.
        pub fn refuse(self, reason: Refused) -> Receipt<J::Delivery> {
            Receipt::Unstarted {
                token: self.token,
                reason,
                cancelled: match self.operation {
                    Operation::Draw(job) => Some(job.cancel(SourceError::NoDraw)),
                    Operation::Bind | Operation::Restore(_) => None,
                },
            }
        }
    }

    /// One instance per artwork on DocumentWorker. The inner host remains
    /// responsible for action effects and any work not completed synchronously.
    pub struct Renderer<H, J, F> {
        actions: H,
        device: Option<F>,
        limits: TargetLimits,
        pool: StagingPool,
        source: Option<(Weak<CanvasSession>, SessionToken, SessionSource)>,
        job: PhantomData<fn(J)>,
    }

    impl<H, J, F> Renderer<H, J, F> {
        /// The device factory runs lazily on the serialized owner. Pass a
        /// shared, bounded pool across replacements, including delayed replies.
        pub fn new(actions: H, device: F, limits: TargetLimits, pool: StagingPool) -> Self {
            Self { actions, device: Some(device), limits, pool, source: None, job: PhantomData }
        }
    }

    impl<H: AppActionHost, J, F> AppActionHost for Renderer<H, J, F> {
        fn supports(&self, plan: Plan, action: &TouchCommand) -> Support {
            self.actions.supports(plan, action)
        }

        fn apply(&mut self, session: &CanvasSession, plan: Plan, action: &TouchCommand, last: bool) -> ActionResult {
            self.actions.apply(session, plan, action, last)
        }
    }

    impl<H: WorkerHost, J: Job, F: FnOnce() -> Result<Gpu, GpuError>> WorkerHost for Renderer<H, J, F> {
        type Job = Request<J>;
        type Delivery = Receipt<J::Delivery>;

        fn frame(&mut self, token: SessionToken, session: &Arc<CanvasSession>, request: Request<J>) -> Self::Delivery {
            if request.token != token {
                return request.refuse(Refused::WrongSession);
            }
            let identity = Arc::downgrade(session);
            let job = match request.operation {
                Operation::Draw(job) => job,
                Operation::Restore(retired) => {
                    // The worker only calls frame for its active session.
                    // Refused close keeps the source. Never repeat use_gpu.
                    let Some((bound, last, source)) = &mut self.source else {
                        return Receipt::Unstarted { token, reason: Refused::NotBound, cancelled: None };
                    };
                    if *last == token || !bound.ptr_eq(&identity) || !retired.0.resumes(token, &identity) {
                        return Receipt::Unstarted { token, reason: Refused::WrongSession, cancelled: None };
                    }
                    if self.pool.in_use().frames != 0 {
                        return Receipt::Unstarted { token, reason: Refused::Owner(Reject::Busy), cancelled: None };
                    }
                    *last = token;
                    return Receipt::Bound { token, session: identity, binding: Box::new(source.binding()) };
                }
                Operation::Bind => {
                    // Consume the factory even on failure. use_gpu inserts once
                    // and a failed canvas creation must never be rebound in place.
                    let Some(device) = self.device.take() else {
                        return if self.source.is_some() {
                            Receipt::BindFailed { token, error: SourceError::SessionAlreadyBound }
                        } else {
                            Receipt::Unstarted { token, reason: Refused::PreviousBindFailed, cancelled: None }
                        };
                    };
                    let source = device().map_err(SourceError::Gpu).and_then(|gpu| {
                        SessionSource::bind_unshown(
                            Arc::clone(session),
                            gpu,
                            self.limits,
                            self.pool.clone(),
                            Instant::now(),
                        )
                    });
                    return match source {
                        Ok(source) => {
                            let binding = Box::new(source.binding());
                            self.source = Some((identity.clone(), token, source));
                            Receipt::Bound { token, session: identity, binding }
                        }
                        Err(error) => Receipt::BindFailed { token, error },
                    };
                }
            };
            let Some((bound, last, source)) = &mut self.source else {
                return Request::draw(token, job).refuse(Refused::NotBound);
            };
            if !bound.ptr_eq(&identity) {
                return Request::draw(token, job).refuse(Refused::WrongSession);
            }
            *last = token;
            Receipt::Finished { token, delivery: job.run(source) }
        }

        fn work(&self) -> HostWork {
            // draw/readback completes inline. The UI separately owns the
            // unread reply, presentation lease and consumer retirement gate.
            self.actions.work()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        frame_publisher::{Captured, FramePublisher, PublishError, REFERENCE, Wake},
        staging::{Encoding, InUse, ReadbackLayout, RenderEvidence, RenderReceipt, RowOrder, StageError, StagingPool},
        viewport::{Completion, Extent, FrameProducer, FrameRequest, Geometry, LogicalRect, ReadyFrame, TargetLimits},
    };
    use std::{sync::Arc, time::Duration};

    #[test]
    fn only_the_latest_deadline_or_a_single_progress_retry_can_fire() {
        let now = Instant::now();
        let later = now + Duration::from_millis(1);
        let mut clock = FrameWake::new(1);
        assert!(clock.replace(1, Some(now)));
        assert!(clock.replace(1, Some(later)));
        assert!(!clock.take(1, now, true));
        assert!(!clock.replace(0, None));
        clock.defer(0);
        assert!(!clock.take(0, later, true));
        assert_eq!(clock.deadline(), Some(later));
        assert!(clock.take(1, later, false));
        assert!(!clock.take(1, later, false));
        for _ in 0..4096 {
            clock.defer(1);
            assert!(!clock.take(1, later, false));
        }
        assert!(!clock.take(0, later, true));
        assert!(clock.take(1, later, true));
        assert!(!clock.take(1, later, true));
        clock.defer(1);
        assert!(clock.replace(1, None));
        assert!(!clock.take(1, later, true));
    }

    // Synthetic, deliberately padded CPU input for the real staging path.
    // No GPU work or hardware evidence is represented by this receipt.
    struct Rows {
        pool: StagingPool,
        reads: u64,
        address: usize,
        alpha: u8,
        due: Option<Instant>,
    }

    impl FrameProducer<()> for Rows {
        type Frame = Captured;
        type Error = StageError;

        fn produce(&mut self, request: FrameRequest<()>) -> Result<ReadyFrame<Captured>, StageError> {
            let extent = request.geometry.extent();
            assert_eq!(extent, Extent { width: 1, height: 2 });
            let mut read = self
                .pool
                .begin(
                    &request,
                    ReadbackLayout {
                        extent,
                        stride: 8,
                        encoding: Encoding::SrgbEncoded,
                        format: REFERENCE.format,
                        row_order: RowOrder::TopDown,
                    },
                )?
                .allocate()?;
            self.reads += 1;
            self.address = read.pixels_mut().as_ptr() as usize;
            read.pixels_mut().copy_from_slice(&[255, 37, 0, self.alpha, 99, 98, 97, 96, 0, 12, 201, 255, 0, 1, 2, 3]);
            let frame = read.finish(RenderReceipt {
                ticket: request.ticket(),
                frames_before: self.reads - 1,
                frames_after: self.reads,
                evidence: RenderEvidence::TargetRenderAndCopy,
                device_lost: false,
            })?;
            Ok(ReadyFrame {
                ticket: frame.ticket,
                extent,
                presentation: frame.presentation,
                payload: Captured { pixels: frame.payload, wake: Wake { due: self.due, wants_frame: false } },
            })
        }
    }

    fn detail(error: impl std::fmt::Debug) -> String {
        format!("{error:?}")
    }

    #[test]
    fn retirement_waits_for_the_exact_reply_and_does_not_republish_without_credit() -> Result<(), String> {
        let pool = StagingPool::new(1, 16);
        let mut rows = Rows { pool: pool.clone(), reads: 0, address: 0, alpha: 255, due: None };
        let geometry = Geometry::new(
            LogicalRect { left: 0., top: 0., width: 1., height: 2. },
            1.,
            TargetLimits { max_edge: 2, max_bytes: 8 },
        )
        .map_err(detail)?;
        let owner = Arc::new(());
        let weak = Arc::downgrade(&owner);
        let mut view = FramePublisher::<(), Vec<u8>>::new().map_err(detail)?;
        view.attach(Some(Arc::clone(&owner))).map_err(detail)?;
        view.set_geometry(Some(geometry)).map_err(detail)?;
        let publish = |bytes: Vec<u8>, _: Extent| Ok::<_, ()>(bytes);
        let task = view.begin().map_err(detail)?.ok_or("front")?;
        let front = task.ticket();
        assert_eq!(view.publish(task.run(&mut rows), publish), Ok(Completion::Accepted));
        let check = |bytes: &Vec<u8>| {
            assert_eq!(bytes.as_slice(), &[0, 37, 255, 255, 201, 12, 0, 255]);
            Ok::<_, ()>(())
        };
        assert_eq!(view.paint(check), Ok(Some(front)));
        // With one credit the producer cannot replace the visible front.
        // Neither the image constructor nor a second read should run.
        view.request_redraw();
        let denied = view.begin().map_err(detail)?.ok_or("denied")?.run(&mut rows);
        assert_eq!(
            view.publish(denied, |_, _| Err::<Vec<u8>, _>("image")),
            Err(PublishError::Producer(StageError::BudgetExhausted))
        );
        assert_eq!(view.acknowledged(), Some(front));
        assert_eq!(view.paint(check), Ok(Some(front)));
        assert!(view.begin().map_err(detail)?.is_none());
        assert_eq!(rows.reads, 1);
        let receipt = Retirement { token: 10, session: weak.clone(), pool: pool.clone() };
        assert!(!receipt.settled(Some(10), 0));
        view.request_redraw();
        let late = view.begin().map_err(detail)?.ok_or("cancel")?;
        view.attach(None).map_err(detail)?;
        assert_eq!(pool.in_use().frames, 0);
        assert!(!receipt.settled(Some(10), 1));
        assert!(!receipt.settled(Some(11), 0));
        assert!(!receipt.settled(None, 0));
        assert_eq!(view.publish(late.cancel("unstarted"), publish), Ok(Completion::Stale));
        assert!(receipt.settled(Some(10), 0));
        assert!(!receipt.resumes(10, &weak));
        assert!(!receipt.resumes(11, &Arc::downgrade(&Arc::new(()))));
        assert!(receipt.resumes(11, &weak));
        assert_eq!(view.paint(check), Ok(None));
        view.attach(Some(Arc::clone(&owner))).map_err(detail)?;
        let readback = view.begin().map_err(detail)?.ok_or("restored")?.run(&mut rows);
        view.attach(None).map_err(detail)?;
        assert!(!receipt.settled(Some(10), 0));
        assert!(!receipt.resumes(11, &weak));
        assert_eq!(view.publish(readback, |_, _| Err::<Vec<u8>, _>("stale")), Ok(Completion::Stale));
        assert_eq!(pool.in_use(), InUse { frames: 0, bytes: 0 });
        assert_eq!(rows.reads, 2);
        drop(owner);
        assert!(weak.upgrade().is_none());
        Ok(())
    }

    #[test]
    fn coalesced_wake_retains_front_and_rejects_late_or_failed_replacements() -> Result<(), String> {
        let mut view = FramePublisher::<(), Vec<u8>>::new().map_err(detail)?;
        let geometry = |left| {
            Geometry::new(
                LogicalRect { left, top: 0., width: 1., height: 2. },
                1.,
                TargetLimits { max_edge: 2, max_bytes: 8 },
            )
            .map_err(detail)
        };
        view.attach(Some(Arc::new(()))).map_err(detail)?;
        view.set_geometry(Some(geometry(0.)?)).map_err(detail)?;
        let now = Instant::now();
        let mut wake = FrameWake::new(3);
        let mut rows = Rows { pool: StagingPool::new(2, 32), reads: 0, address: 0, alpha: 255, due: Some(now) };
        let first = view.begin().map_err(detail)?.ok_or("first")?;
        let front = first.ticket();
        let ready = first.run(&mut rows);
        let publish = |bytes: Vec<u8>, _: Extent| Ok::<_, ()>(bytes);
        assert_eq!(view.publish(ready, publish), Ok(Completion::Accepted));
        assert!(wake.replace(3, view.wake().ok_or("wake")?.due));
        assert_eq!(view.acknowledged(), None);
        assert_eq!(view.paint(|_| Err("scene")), Err("scene"));
        assert_eq!(view.acknowledged(), None);
        let address = rows.address;
        let inspect = |bytes: &Vec<u8>| {
            assert_eq!(bytes.as_ptr() as usize, address);
            assert_eq!(bytes.as_slice(), &[0, 37, 255, 255, 201, 12, 0, 255]);
            Ok::<_, ()>(())
        };
        assert_eq!(view.paint(inspect), Ok(Some(front)));
        for _ in 0..4096 {
            assert!(view.begin().map_err(detail)?.is_none());
        }
        assert_eq!(rows.reads, 1);
        assert!(wake.take(3, now, false));
        view.request_redraw();
        let next = view.begin().map_err(detail)?.ok_or("second")?;
        for _ in 0..4096 {
            view.request_redraw();
            assert!(view.begin().map_err(detail)?.is_none());
        }
        rows.alpha = 254;
        let failed = next.run(&mut rows);
        assert_eq!(view.publish(failed, publish), Err(PublishError::Producer(StageError::NonOpaque)));
        assert_eq!(view.paint(inspect), Ok(Some(front)));
        let cancelled = view.begin().map_err(detail)?.ok_or("coalesced")?.cancel("cancelled");
        assert_eq!(view.publish(cancelled, publish), Err(PublishError::Producer("cancelled")));
        assert!(view.begin().map_err(detail)?.is_none());
        assert_eq!(view.paint(inspect), Ok(Some(front)));
        assert_eq!(rows.reads, 2);
        rows.alpha = 255;
        view.request_redraw();
        let late = view.begin().map_err(detail)?.ok_or("late")?.run(&mut rows);
        assert_eq!(rows.pool.in_use(), InUse { frames: 2, bytes: 32 });
        view.set_geometry(Some(geometry(1.)?)).map_err(detail)?;
        assert!(view.begin().map_err(detail)?.is_none());
        assert_eq!(view.paint(inspect), Ok(None));
        assert_eq!(view.publish(late, |_, _| Err::<Vec<u8>, _>("stale image")), Ok(Completion::Stale));
        let pending = view.begin().map_err(detail)?.ok_or("resized")?.run(&mut rows);
        view.attach(None).map_err(detail)?;
        assert_eq!(view.publish(pending, publish), Ok(Completion::Stale));
        assert_eq!(view.acknowledged(), None);
        assert_eq!(rows.pool.in_use(), InUse { frames: 0, bytes: 0 });
        assert_eq!(rows.reads, 4);
        Ok(())
    }
}

#[cfg(all(test, feature = "native-viewport"))]
mod worker_tests {
    use super::{
        FrameWake,
        native::{Receipt, Refused, Renderer, Request, Worker, retire_presentation},
    };
    use crate::{
        app_actions::DirectCoreOnly,
        dispatch::{Progress, SessionToken},
        document_session::{HostWork, Leave, Next, Save, SaveResult, Start},
        document_worker::{Command, Config, Event, Outcome, Refusal, Ticket},
        frame_publisher::{FrameTask, Reply},
        native_viewport::{NativeViewport, SourceError, ViewError},
        staging::{InUse, StagingPool},
        viewport::{Completion, TargetLimits},
    };
    use gpui::{Bounds, point, px, size};
    use menrva_core::{ArtworkStore, CanvasSession};
    use menrva_gpu::Gpu;
    use std::{
        fs,
        path::PathBuf,
        thread,
        time::{Duration, Instant},
    };

    type Task = FrameTask<CanvasSession>;
    type Response = Event<Request<Task>, Receipt<Reply<SourceError>>>;
    type Check<T = ()> = Result<T, String>;
    fn detail(e: impl std::fmt::Debug) -> String {
        format!("{e:?}")
    }

    struct Scratch(PathBuf);
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn outcome(worker: &mut Worker<Task>, ticket: Ticket) -> Check<Result<Response, crate::document_session::Error>> {
        let limit = Instant::now() + Duration::from_secs(60);
        loop {
            if let Some(reply) = worker.poll().map_err(detail)? {
                assert_eq!(reply.ticket, ticket);
                assert_eq!(reply.current, worker.ticket().generation());
                return match reply.outcome {
                    Outcome::Ran(result) => Ok(result),
                    Outcome::Returned(reason, _) => Err(detail(reason)),
                };
            }
            if Instant::now() >= limit {
                return Err("document worker timeout".into());
            }
            thread::park_timeout(Duration::from_millis(1));
        }
    }

    fn wait(worker: &mut Worker<Task>, ticket: Ticket) -> Check<Response> {
        outcome(worker, ticket)?.map_err(detail)
    }

    fn send(worker: &mut Worker<Task>, command: Command<Request<Task>>) -> Check<Response> {
        let ticket = worker.ticket();
        worker.submit(ticket, command).map_err(|(e, _)| detail(e))?;
        wait(worker, ticket)
    }

    fn frame(
        worker: &mut Worker<Task>,
        wake: &mut FrameWake<SessionToken>,
        request: Request<Task>,
    ) -> Check<Receipt<Reply<SourceError>>> {
        let ticket = worker.ticket();
        request.submit(worker, ticket, wake).map_err(|(e, _)| detail(e))?;
        match wait(worker, ticket)? {
            Event::Frame(result) => Ok(result),
            Event::FrameRefused { reason, job } => Ok(job.refuse(Refused::Owner(reason))),
            _ => Err("wrong frame response".into()),
        }
    }

    fn review(worker: &mut Worker<Task>) -> Check<crate::document_session::Stamp> {
        assert!(matches!(send(worker, Command::BeginRetirement)?, Event::Draining));
        assert!(matches!(send(worker, Command::Advance)?, Event::Progress(Progress::Executed)));
        let Event::Reviewing(stamp) = send(worker, Command::FinishRetirement)? else {
            return Err("review unavailable".into());
        };
        Ok(stamp)
    }

    #[test]
    #[ignore = "requires the serial native slot and a working Menrva adapter"]
    fn owner_to_native_viewport() -> Check {
        let root = std::env::temp_dir().join(format!("menrva-render-worker-{}", std::process::id()));
        fs::create_dir(&root).map_err(detail)?;
        let scratch = Scratch(root);
        let locks = scratch.0.join("open");
        fs::create_dir(&locks).map_err(detail)?;
        let gallery = scratch.0.join("gallery").into_os_string().into_string().map_err(|_| "gallery path")?;
        let config =
            Config { store: ArtworkStore::open(gallery), locks, capacity: 1, request_limit: 4, weight_limit: 32 };
        let destination = config.store.capture_new_artwork_destination(None).ok_or("test gallery")?;
        let pool = StagingPool::new(2, 2 * 65 * 37 * 4);
        let limit = TargetLimits { max_edge: 65, max_bytes: 65 * 37 * 4 };
        let worker_pool = pool.clone();
        let mut worker = Worker::<Task>::spawn(config, move || {
            Renderer::<_, Task, _>::new(DirectCoreOnly, Gpu::headless, limit, worker_pool.clone())
        })
        .map_err(detail)?;
        let Event::Opened(token) = send(&mut worker, Command::Open(Start::New { width: 65, height: 37 }))? else {
            return Err("no artwork".into());
        };
        let mut wake = FrameWake::new(token);
        let (identity, binding) = match frame(&mut worker, &mut wake, Request::bind(token))? {
            Receipt::Bound { token: owner, session, binding } if token == owner => (session, binding),
            Receipt::BindFailed { error, .. } => return Err(detail(error)),
            _ => return Err("unexpected bind result".into()),
        };
        assert!(matches!(
            frame(&mut worker, &mut wake, Request::bind(token))?,
            Receipt::BindFailed { error: SourceError::SessionAlreadyBound, .. }
        ));
        let mut view = NativeViewport::new().map_err(detail)?;
        view.attach(Some(*binding)).map_err(detail)?;
        let bounds = |width| Bounds::new(point(px(0.), px(0.)), size(px(width), px(37.)));
        view.resize(bounds(65.), 1.).map_err(detail)?.ok_or("initial layout")?;
        // Even a completed but unread snapshot occupies the only ordinary credit.
        let pending = worker.ticket();
        worker.submit(pending, Command::Snapshot).map_err(|(e, _)| detail(e))?;
        let first = Request::draw(token, view.begin().map_err(detail)?.ok_or("initial job")?);
        let ticket = worker.ticket();
        let Err((reason @ Refusal::Full, Command::Frame(returned))) = first.submit(&mut worker, ticket, &mut wake)
        else {
            return Err("queue admitted excess frame".into());
        };
        let Receipt::Unstarted { cancelled: Some(reply), .. } = returned.refuse(Refused::Queue(reason)) else {
            return Err("lost refusal".into());
        };
        assert!(matches!(view.publish(reply), Err(ViewError::Source(SourceError::NoDraw))));
        assert_eq!(pool.in_use().bytes, 0);
        assert!(matches!(wait(&mut worker, pending)?, Event::Snapshot(_)));
        assert!(wake.take(token, Instant::now(), true));
        view.request_redraw();
        for expected in [Completion::Stale, Completion::Accepted] {
            let task = view.begin().map_err(detail)?.ok_or("draw")?;
            let Receipt::Finished { token: owner, delivery } =
                frame(&mut worker, &mut wake, Request::draw(token, task))?
            else {
                return Err("draw refused".into());
            };
            assert_eq!(owner, token);
            if expected == Completion::Stale {
                view.resize(bounds(63.), 1.).map_err(detail)?.ok_or("resize")?;
                assert!(view.begin().map_err(detail)?.is_none());
            }
            assert_eq!(view.publish(delivery).map_err(detail)?, expected);
            assert_eq!(view.acknowledged(), None);
        }
        assert_eq!(pool.in_use(), InUse { frames: 1, bytes: 63 * 37 * 4 });
        let stamp = review(&mut worker)?;
        let retired = retire_presentation(&mut view, &pool, token, &identity).map_err(detail)?;
        assert_eq!(pool.in_use().frames, 0);
        assert!(matches!(view.begin(), Err(ViewError::Detached)));
        assert_eq!(retired.work(&worker), HostWork::Settled);
        // An unsaved new canvas is dirty. The owner must refuse clean-only
        // close and preserve the source for a reviewed resume.
        let ticket = worker.ticket();
        worker
            .submit(ticket, Command::Commit(stamp, Leave::OnlyIfClean, Next::Close, retired.work(&worker)))
            .map_err(|(e, _)| detail(e))?;
        assert_eq!(retired.work(&worker), HostWork::Outstanding);
        assert!(matches!(outcome(&mut worker, ticket)?, Err(crate::document_session::Error::Dirty)));
        let Event::Resumed { next, source } = send(&mut worker, Command::Resume(stamp))? else {
            return Err("resume unavailable".into());
        };
        assert_ne!(token, next);
        assert!(source.ptr_eq(&identity));
        assert_eq!(retired.work(&worker), HostWork::Outstanding);
        let mut current = FrameWake::new(next);
        let Receipt::Bound { token: owner, session, binding } =
            frame(&mut worker, &mut current, retired.restore(next))?
        else {
            return Err("original renderer unavailable".into());
        };
        assert_eq!(owner, next);
        assert!(session.ptr_eq(&identity));
        view.attach(Some(*binding)).map_err(detail)?;
        let ticket = worker.ticket();
        let Err((Refusal::Stale, Command::Frame(old))) = Request::bind(token).submit(&mut worker, ticket, &mut current)
        else {
            return Err("stale request admitted".into());
        };
        assert!(matches!(old.refuse(Refused::Queue(Refusal::Stale)), Receipt::Unstarted { cancelled: None, .. }));
        assert_eq!(worker.pending(), 0);
        view.resize(bounds(65.), 1.).map_err(detail)?.ok_or("resumed layout")?;
        let task = view.begin().map_err(detail)?.ok_or("resumed frame")?;
        let Receipt::Finished { token: owner, delivery } = frame(&mut worker, &mut current, Request::draw(next, task))?
        else {
            return Err("resumed draw unavailable".into());
        };
        assert_eq!(next, owner);
        assert_eq!(view.publish(delivery).map_err(detail)?, Completion::Accepted);
        let stamp = review(&mut worker)?;
        let retired = retire_presentation(&mut view, &pool, next, &identity).map_err(detail)?;
        assert_eq!(pool.in_use(), InUse { frames: 0, bytes: 0 });
        assert_eq!(retired.work(&worker), HostWork::Settled);
        // Save only this reviewed fixture into its private Gallery. Reopen
        // must replace the source even though the display size is unchanged.
        let save = Command::Save(stamp, Save::As(destination), retired.work(&worker));
        let Event::Saved(SaveResult::Saved { stamp: saved, .. }) = send(&mut worker, save)? else {
            return Err("fixture save unavailable".into());
        };
        let reopen = Command::Commit(saved, Leave::OnlyIfClean, Next::Reopen, retired.work(&worker));
        let Event::Committed { next: Some(reopened), .. } = send(&mut worker, reopen)? else {
            return Err("reopen unavailable".into());
        };
        assert!(identity.upgrade().is_none());
        assert_ne!(next, reopened);
        let mut live = FrameWake::new(reopened);
        let Receipt::Bound { token: owner, session: fresh, binding } =
            frame(&mut worker, &mut live, Request::bind(reopened))?
        else {
            return Err("reopened renderer unavailable".into());
        };
        assert_eq!(owner, reopened);
        assert!(!fresh.ptr_eq(&identity));
        assert!(matches!(
            frame(&mut worker, &mut live, retired.restore(reopened))?,
            Receipt::Unstarted { reason: Refused::WrongSession, cancelled: None, .. }
        ));
        view.attach(Some(*binding)).map_err(detail)?;
        view.resize(bounds(65.), 1.).map_err(detail)?.ok_or("reopened layout")?;
        let task = view.begin().map_err(detail)?.ok_or("reopened frame")?;
        let Receipt::Finished { token: owner, delivery } =
            frame(&mut worker, &mut live, Request::draw(reopened, task))?
        else {
            return Err("reopened draw unavailable".into());
        };
        assert_eq!(owner, reopened);
        assert_eq!(view.publish(delivery).map_err(detail)?, Completion::Accepted);
        let stamp = review(&mut worker)?;
        let final_receipt = retire_presentation(&mut view, &pool, reopened, &fresh).map_err(detail)?;
        assert_eq!(final_receipt.work(&worker), HostWork::Settled);
        let close = Command::Commit(stamp, Leave::OnlyIfClean, Next::Close, final_receipt.work(&worker));
        assert!(matches!(send(&mut worker, close)?, Event::Committed { next: None, .. }));
        assert!(fresh.upgrade().is_none());
        assert_eq!(pool.in_use(), InUse { frames: 0, bytes: 0 });
        assert!(matches!(send(&mut worker, Command::Stop)?, Event::Stopped));
        let limit = Instant::now() + Duration::from_secs(5);
        while !worker.try_join().map_err(detail)? {
            if Instant::now() >= limit {
                return Err("join timeout".into());
            }
            thread::park_timeout(Duration::from_millis(1));
        }
        Ok(())
    }
}
