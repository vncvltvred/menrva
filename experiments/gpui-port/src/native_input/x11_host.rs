// Included as backend_contract::x11::host so Studio and Seat have exactly
// one private NativeInput. The Studio owner retains all scheduling rights.
use crate::{
    dispatch::{Refused, Reject, Request, SessionToken},
    input_bridge::{Command, Epoch, Focus, Hit},
    native_input::backend_contract::Unavailable,
    viewport::Geometry,
};

/// An explicit per-attachment allowlist. Device numbers alone are reusable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tablet {
    pub id: u16,
    pub eraser: bool,
    pub paired_tilt: bool,
}

fn valid_list(expected: &[Tablet]) -> bool {
    !expected.is_empty()
        && expected.len() <= 254
        && expected
            .iter()
            .enumerate()
            .all(|(i, t)| (2..=255).contains(&t.id) && !expected.iter().take(i).any(|earlier| earlier.id == t.id))
}

fn approved(expected: &[Tablet], found: impl Iterator<Item = (u16, bool, bool)>) -> bool {
    // Seat selects every identified physical pen. Refuse extra devices or
    // an eraser not explicitly admitted by the owner for this attachment.
    if !valid_list(expected) {
        return false;
    }
    let mut seen = 0;
    for (id, eraser, paired_tilt) in found {
        if !expected.contains(&Tablet { id, eraser, paired_tilt }) {
            return false;
        }
        seen += 1;
    }
    // Seat::devices iterates a map with unique keys.
    seen == expected.len()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stop {
    Blur,
    Close,
    Resize,
    Replaced,
    DroppedPacket,
    WrongWindow,
    Unqualified,
    OpenFailed,
    Backend(Unavailable),
    DeliveryLost,
    /// A focus cancellation left delayed core work for the original owner.
    PendingDeadline,
}

impl Stop {
    fn barrier(self) -> bool {
        matches!(self, Self::Close | Self::Resize | Self::Replaced | Self::DeliveryLost | Self::PendingDeadline)
    }
}

/// Capture this opaque key when open succeeds. A focus change can
/// replace the input epoch without changing the document token.
#[derive(Clone, Copy, Debug, PartialEq)]
#[must_use]
pub struct Attachment {
    token: SessionToken,
    epoch: Epoch,
    geometry: Geometry,
}

impl Attachment {
    pub fn token(self) -> SessionToken {
        self.token
    }

    fn validate(self, token: SessionToken, geometry: Option<Geometry>, focus: Focus, epoch: Epoch) -> Result<(), Stop> {
        if self.token != token {
            return Err(Stop::Replaced);
        }
        if self.geometry != geometry.ok_or(Stop::Resize)? {
            return Err(Stop::Resize);
        }
        if focus != Focus::Canvas {
            return Err(Stop::Blur);
        }
        if self.epoch != epoch {
            return Err(Stop::DroppedPacket);
        }
        Ok(())
    }
}

/// Match the exact worker *attempt*, even on Busy retries of an identical sample.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Receipt {
    pub token: SessionToken,
    epoch: Epoch,
    attempt: u64,
}

#[derive(Debug)]
#[must_use = "submit once to the serialized document worker and return the matching receipt"]
pub struct Delivery {
    pub receipt: Receipt,
    pub request: Request,
}

#[derive(Debug)]
#[must_use = "drive the worker, retirement or next bounded poll as indicated"]
pub enum Poll {
    /// Waiting on the opening worker, a submitted contact or an empty X queue.
    Idle,
    /// The per-turn read budget was consumed. Schedule a later foreground turn.
    More,
    Submit(Delivery),
    /// No further packet can enter. A barrier belongs to Studio's original
    /// document owner, which must drain accepted work and finish retirement.
    Stopped {
        token: SessionToken,
        reason: Stop,
        barrier: bool,
    },
}

struct Transfer {
    binding: Attachment,
    next_attempt: u64,
    command: Option<Command>,
    sent: Option<Receipt>,
    #[cfg(feature = "core-adapter")]
    worker: Option<crate::document_worker::Ticket>,
    #[cfg(feature = "core-adapter")]
    timing: timing::Timing,
    accepted: usize,
    stopping: Option<Stop>,
}

impl Transfer {
    fn new(binding: Attachment) -> Self {
        Self {
            binding,
            next_attempt: 0,
            command: None,
            sent: None,
            #[cfg(feature = "core-adapter")]
            worker: None,
            #[cfg(feature = "core-adapter")]
            timing: timing::Timing::default(),
            accepted: 0,
            stopping: None,
        }
    }

    // The core has one pen stroke. A second tablet would replace its
    // pen pointer and could supply the first stroke's final sample. Only
    // uncaptured landings ask for a hit. Existing moves and lifts bypass it.
    fn canvas_hit(&self) -> Hit {
        if self.accepted == 0 { Hit::Canvas } else { Hit::Interface }
    }

    fn check(&self, key: Attachment) -> Result<(), Reject> {
        (self.binding == key).then_some(()).ok_or(Reject::Stale)
    }

    fn stop(&mut self, reason: Stop) {
        // Closing/resizing supersedes a queued focus cancellation. Never
        // revoke an already-issued worker request or guess its outcome.
        if self.stopping.is_none() || (reason.barrier() && self.stopping != Some(Stop::DeliveryLost)) {
            self.stopping = Some(reason);
        }
        #[cfg(feature = "core-adapter")]
        if self.worker.is_none() {
            if self.stopping.is_some_and(Stop::barrier) {
                self.timing.reset();
            } else if self.accepted == 0 && self.timing.reading() && self.timing.pending_deadline() {
                self.stopping = Some(Stop::PendingDeadline);
                self.timing.reset();
            }
        }
        if self.sent.is_none() {
            self.command = None;
        }
    }

    fn finished(&self) -> Result<Option<SessionToken>, Reject> {
        let reason = self.stopping.ok_or(Reject::Transition)?;
        #[cfg(feature = "core-adapter")]
        if self.worker.is_some() || !self.timing.reading() {
            return Err(Reject::Busy);
        }
        if self.sent.is_some() || (!reason.barrier() && self.accepted != 0) {
            return Err(Reject::Busy);
        }
        Ok(reason.barrier().then_some(self.binding.token))
    }

    fn offer(&mut self) -> Option<Poll> {
        #[cfg(feature = "core-adapter")]
        if self.worker.is_some() || !self.timing.reading() {
            return Some(Poll::Idle);
        }
        if self.sent.is_some() {
            return Some(Poll::Idle);
        }
        if let Some(reason) = self.stopping {
            if reason.barrier() || self.accepted == 0 {
                return Some(Poll::Stopped { token: self.binding.token, reason, barrier: reason.barrier() });
            }
            // A locally captured down still refused by the dispatcher is not
            // an accepted contact. Only cancel IDs actually admitted there.
            self.command = Some(Command::CancelAll);
        }
        let cmd = self.command?;
        let Some(attempt) = self.next_attempt.checked_add(1) else {
            self.stop(Stop::DeliveryLost);
            return Some(Poll::Stopped { token: self.binding.token, reason: Stop::DeliveryLost, barrier: true });
        };
        self.next_attempt = attempt;
        let receipt = Receipt { token: self.binding.token, epoch: self.binding.epoch, attempt };
        self.sent = Some(receipt);
        Some(Poll::Submit(Delivery { receipt, request: Request::Contact(cmd) }))
    }

    fn settle(&mut self, receipt: Receipt, result: Result<(), Refused>) -> Result<(), Reject> {
        if self.sent != Some(receipt) {
            return Err(Reject::Stale);
        }
        #[cfg(feature = "core-adapter")]
        if self.worker.is_some() {
            return Err(Reject::Busy);
        }
        self.sent = None;
        let Some(command) = self.command.take() else {
            self.stop(Stop::DeliveryLost);
            return Err(Reject::Faulted);
        };
        match result {
            Ok(()) => match command {
                Command::Down { .. } => self.accepted += 1,
                Command::Up { .. } | Command::CancelOne { .. } => self.accepted = self.accepted.saturating_sub(1),
                Command::CancelAll => self.accepted = 0,
                Command::Move { .. } => {}
            },
            Err(Refused { reason: Reject::Busy, request }) if request == Request::Contact(command) => {
                if self.stopping.is_none() {
                    self.command = Some(command);
                }
            }
            Err(refused) => {
                self.stop(Stop::DeliveryLost);
                return Err(if refused.request == Request::Contact(command) {
                    refused.reason
                } else {
                    Reject::Faulted
                });
            }
        }
        Ok(())
    }

    fn lost(&mut self, receipt: Receipt) -> Result<(), Reject> {
        if self.sent != Some(receipt) {
            return Err(Reject::Stale);
        }
        self.sent = None;
        #[cfg(feature = "core-adapter")]
        {
            self.worker = None;
        }
        self.stop(Stop::DeliveryLost);
        Ok(())
    }
}

/// Driver owns the only worker poll loop. Delivery to its queue and
/// acceptance by the dispatcher are separate receipts.
#[cfg(feature = "core-adapter")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[must_use]
pub enum WorkerStep {
    Waiting {
        ticket: crate::document_worker::Ticket,
        receipt: Receipt,
    },
    /// Already enqueued in the dispatcher. Advance and drain before redrawing.
    Accepted,
    /// Wait for capacity, then pump the retained request before another read.
    Retry,
    /// An unaccepted offer was retired. Continue through retiring().
    Retiring,
}

#[cfg(feature = "core-adapter")]
mod worker {
    use super::{Command, Delivery, Receipt, Refused, Reject, Request, Stop, Transfer, WorkerStep};
    use crate::document_worker::{Command as Work, DocumentWorker, Event, Outcome, Refusal, Reply};

    impl Transfer {
        fn admission(&mut self, receipt: Receipt, result: Result<(), Refused>) -> Result<WorkerStep, Reject> {
            let accepted = result.is_ok();
            self.settle(receipt, result)?;
            Ok(if accepted {
                WorkerStep::Accepted
            } else if self.stopping.is_some() && self.command.is_none() {
                WorkerStep::Retiring
            } else {
                WorkerStep::Retry
            })
        }

        pub(super) fn unstarted<J>(
            &mut self,
            receipt: Receipt,
            reason: Refusal,
            work: &Work<J>,
        ) -> Result<WorkerStep, Reject> {
            let Work::Input(request) = work else {
                self.lost(receipt)?;
                return Err(Reject::Faulted);
            };
            let reason = match reason {
                Refusal::Full | Refusal::Busy => Reject::Busy,
                Refusal::Stale => Reject::Stale,
                Refusal::Cancelled => Reject::Transition,
                Refusal::Invalid => Reject::Invalid,
                Refusal::Exhausted => Reject::Exhausted,
                Refusal::Stopped | Refusal::Disconnected | Refusal::Protocol => Reject::Faulted,
            };
            self.admission(receipt, Err(Refused { reason, request: request.clone() }))
        }

        pub(super) fn issue<J: Send + 'static, D: Send + 'static>(
            &mut self,
            delivery: Delivery,
            worker: &mut DocumentWorker<J, D>,
        ) -> Result<WorkerStep, Reject> {
            let Delivery { receipt, request } = delivery;
            if self.sent != Some(receipt) || self.worker.is_some() {
                return Err(Reject::Stale);
            }
            if self.command.map(Request::Contact).as_ref() != Some(&request) {
                self.lost(receipt)?;
                return Err(Reject::Faulted);
            }
            // Close/resize may happen between the foreground offer and the
            // driver waking. Only a FIFO cancellation can outlive focus.
            let ticket = worker.ticket();
            if ticket.generation() != Some(receipt.token) {
                self.stop(Stop::Replaced);
            }
            if self.stopping.is_some_and(|s| s.barrier() || self.command != Some(Command::CancelAll)) {
                self.sent = None;
                self.command = None;
                return Ok(WorkerStep::Retiring);
            }
            if worker.pending() != 0 {
                self.sent = None;
                return Ok(WorkerStep::Retry);
            }
            match worker.submit(ticket, Work::Input(request)) {
                Ok(()) => {
                    self.worker = Some(ticket);
                    Ok(WorkerStep::Waiting { ticket, receipt })
                }
                Err((reason, returned)) => self.unstarted(receipt, reason, &returned),
            }
        }

        pub(super) fn complete<J, D>(&mut self, receipt: Receipt, reply: &Reply<J, D>) -> Result<WorkerStep, Reject> {
            if self.sent != Some(receipt) || self.worker != Some(reply.ticket) {
                // A foreign reply remains with its owner. Never free the
                // outstanding credit on the basis of a generation alone.
                return Err(Reject::Stale);
            }
            self.worker = None;
            if reply.current == Some(receipt.token) {
                match &reply.outcome {
                    Outcome::Ran(Ok(Event::Input(result))) => return self.admission(receipt, result.clone()),
                    Outcome::Returned(reason, work) => return self.unstarted(receipt, *reason, work),
                    _ => {}
                }
            }
            self.lost(receipt)?;
            Err(Reject::Faulted)
        }
    }
}

/// Foreground scheduling for the existing Studio driver. One outstanding
/// ticket, one deferred contact in Transfer, no thread and no private queue.
#[cfg(feature = "core-adapter")]
pub use timing::Turn;

#[cfg(feature = "core-adapter")]
mod timing {
    use super::{Attachment, Command, Poll, Reject, Request, Stop, Transfer, WorkerStep};
    use crate::{
        app_actions::{Blocked, Stop as DrainStop},
        dispatch::Progress,
        document_worker::{Command as Work, DocumentWorker, Event, Outcome, Refusal, Reply, Ticket},
    };
    use std::time::Duration;

    const CHECK: Duration = Duration::from_millis(4);
    const BUDGET: usize = 16;

    #[derive(Debug, PartialEq)]
    #[must_use = "Studio must schedule the wake, retain the ticket or finish retirement"]
    pub enum Turn {
        /// Schedule one later foreground turn, yielding even for zero delay.
        Wake {
            after: Duration,
            redraw: bool,
        },
        Waiting(Ticket),
        /// Report this exact action. Never auto-retry a blocked effect.
        Blocked(Blocked),
        Stopped {
            reason: Stop,
            barrier: bool,
        },
    }

    #[derive(Default, Clone, Copy, Debug, PartialEq)]
    enum Phase {
        #[default]
        Read,
        Advance,
        Drain,
        Deadline,
        Tick(f64),
    }

    #[derive(Default)]
    pub(super) struct Timing {
        phase: Phase,
        due: Option<f64>,
        last: Duration,
        tick_after: Duration,
        redraw: bool,
    }

    impl Timing {
        pub(super) fn reading(&self) -> bool {
            self.phase == Phase::Read
        }

        pub(super) fn pending_deadline(&self) -> bool {
            self.due.is_some()
        }

        pub(super) fn reset(&mut self) {
            self.phase = Phase::Read;
            self.redraw = false;
            self.due = None;
        }

        // Only a later timestamp permits a due tick ahead of a newly read
        // sample. An earlier lift, exact tie or cancellation always wins.
        fn tick(&self, cmd: Option<Command>) -> Option<f64> {
            let due = self.due?;
            let now = crate::native_input::elapsed_ms(self.last);
            if self.last < self.tick_after || now < due {
                return None;
            }
            match cmd {
                None => Some(now),
                Some(
                    Command::Down { sample, .. }
                    | Command::Move { sample, .. }
                    | Command::Up { sample: Some(sample), .. },
                ) if sample.time_ms > due => Some(now.min(sample.time_ms)),
                _ => None,
            }
        }

        fn wait(&self) -> Duration {
            let delay = self
                .due
                .and_then(|ms| Duration::try_from_secs_f64(ms / 1000.).ok())
                .map(|due| due.max(self.tick_after).saturating_sub(self.last).min(CHECK))
                .unwrap_or(CHECK);
            // A positive sub-nanosecond remainder can round down to zero.
            delay.max(Duration::from_nanos(1))
        }
    }

    impl Transfer {
        // Polling a worker reply returns its queue credit even in the middle
        // of a drain. Read can also mean the old owner still owes CancelAll.
        // A later unsubmitted sample is still in Transfer custody. It must
        // not delay the redraw of a fully handled, earlier due tick.
        pub(super) fn draw_allowed(&self) -> bool {
            self.timing.reading()
                && self.worker.is_none()
                && self.sent.is_none()
                && (self.stopping.is_none() || self.finished() == Ok(None))
        }

        fn wake(&mut self, after: Duration) -> Turn {
            Turn::Wake { after, redraw: self.draw_allowed() && std::mem::take(&mut self.timing.redraw) }
        }

        pub(super) fn begin(&mut self, key: Attachment, elapsed: Duration, busy: bool) -> Result<bool, Reject> {
            self.check(key)?;
            if busy || self.worker.is_some() || self.sent.is_some() {
                return Err(Reject::Busy);
            }
            if elapsed < self.timing.last {
                return Err(Reject::Stale);
            }
            self.timing.last = elapsed;
            Ok(self.command.is_some())
        }

        pub(super) fn failed(&mut self, key: Attachment, ticket: Ticket) -> Result<(), Reject> {
            self.check(key)?;
            if self.worker != Some(ticket) {
                return Err(Reject::Stale);
            }
            self.worker = None;
            self.sent = None;
            self.stop(Stop::DeliveryLost);
            Ok(())
        }

        fn fault(&mut self, error: Reject) -> Result<Turn, Reject> {
            self.stop(Stop::DeliveryLost);
            Err(error)
        }

        fn contact(&mut self, step: WorkerStep) -> Turn {
            if let WorkerStep::Waiting { ticket, .. } = step {
                return Turn::Waiting(ticket);
            }
            if !self.stopping.is_some_and(Stop::barrier) && (step != WorkerStep::Retiring || self.accepted != 0) {
                // Busy can also mean that the dispatcher's ordinary queue
                // needs draining. Keep the unchanged offer ahead of any tick.
                self.timing.phase = Phase::Advance;
                self.timing.due = None;
            }
            if step == WorkerStep::Retiring
                && self.accepted == 0
                && self.timing.pending_deadline()
                && !self.stopping.is_some_and(Stop::barrier)
            {
                self.stop(Stop::PendingDeadline);
            }
            self.wake(if matches!(step, WorkerStep::Retry | WorkerStep::Retiring) { CHECK } else { Duration::ZERO })
        }

        pub(super) fn turn<J: Send + 'static, D: Send + 'static>(
            &mut self,
            poll: Poll,
            retained: bool,
            worker: &mut DocumentWorker<J, D>,
        ) -> Result<Turn, Reject> {
            if let Poll::Stopped { reason, barrier, .. } = poll {
                return Ok(Turn::Stopped { reason, barrier });
            }
            if matches!(poll, Poll::More) {
                // Unread earlier events may include a release.
                return Ok(self.wake(CHECK));
            }
            if self.timing.reading() {
                let tick = self.timing.tick(self.command);
                if let Some(at) = tick
                    && !retained
                    && self.stopping.is_none()
                {
                    // Withdraw this unsubmitted offer. Transfer retains the
                    // exact sample and issues a fresh receipt after the tick.
                    self.sent = None;
                    self.timing.phase = Phase::Tick(at);
                } else if let Poll::Submit(item) = poll {
                    let step = self.issue(item, worker)?;
                    return Ok(self.contact(step));
                } else {
                    return Ok(self.wake(self.timing.wait()));
                }
            }
            let ticket = worker.ticket();
            if ticket.generation() != Some(self.binding.token) {
                self.stop(Stop::Replaced);
                return Err(Reject::Stale);
            }
            let work = match self.timing.phase {
                Phase::Read => return self.fault(Reject::Faulted),
                Phase::Advance => Work::Advance,
                Phase::Drain => Work::Drain { budget: BUDGET },
                Phase::Deadline => Work::Deadline,
                Phase::Tick(at) => Work::Input(Request::Tick(at)),
            };
            match worker.submit(ticket, work) {
                Ok(()) => {
                    self.worker = Some(ticket);
                    Ok(Turn::Waiting(ticket))
                }
                Err((Refusal::Full | Refusal::Busy, _)) => {
                    if matches!(self.timing.phase, Phase::Tick(_)) {
                        self.timing.phase = Phase::Read;
                    }
                    Ok(self.wake(CHECK))
                }
                Err(_) => self.fault(Reject::Faulted),
            }
        }

        pub(super) fn receive<J, D>(&mut self, key: Attachment, reply: &Reply<J, D>) -> Result<Turn, Reject> {
            self.check(key)?;
            if self.worker != Some(reply.ticket) {
                return Err(Reject::Stale);
            }
            if let Some(receipt) = self.sent {
                let step = self.complete(receipt, reply)?;
                return Ok(self.contact(step));
            }
            if reply.current != Some(key.token) {
                self.failed(key, reply.ticket)?;
                return Err(Reject::Faulted);
            }
            self.worker = None;
            let Outcome::Ran(Ok(event)) = &reply.outcome else {
                return self.fault(Reject::Faulted);
            };
            let mut delay = Duration::ZERO;
            let phase =
                match (self.timing.phase, event) {
                    (Phase::Advance, Event::Progress(Progress::Executed | Progress::ActionsPending)) => {
                        self.timing.redraw = true;
                        Phase::Drain
                    }
                    (Phase::Advance, Event::Progress(Progress::Idle)) => {
                        if self.stopping.is_some() && self.accepted != 0 { Phase::Read } else { Phase::Deadline }
                    }
                    (Phase::Drain, Event::Drained { blocked: Some(reason), .. }) => {
                        self.stop(Stop::DeliveryLost);
                        return Ok(Turn::Blocked(*reason));
                    }
                    (Phase::Drain, Event::Drained { drain, blocked: None }) => match drain.stop {
                        DrainStop::Budget if drain.applied == BUDGET => Phase::Drain,
                        DrainStop::Empty if drain.applied < BUDGET => Phase::Advance,
                        _ => return self.fault(Reject::Faulted),
                    },
                    (Phase::Deadline, Event::Deadline(due)) => {
                        if due.is_some_and(|v| v < 0. || Duration::try_from_secs_f64(v / 1000.).is_err()) {
                            return self.fault(Reject::Invalid);
                        }
                        self.timing.due = *due;
                        if self.stopping.is_some_and(|reason| !reason.barrier()) && self.accepted == 0 && due.is_some()
                        {
                            self.stop(Stop::PendingDeadline);
                        }
                        Phase::Read
                    }
                    (Phase::Tick(at), Event::Input(result)) => {
                        if let Err(refused) = result {
                            if refused.reason != Reject::Busy || refused.request != Request::Tick(at) {
                                return self.fault(Reject::Faulted);
                            }
                            delay = CHECK;
                        }
                        self.timing.due = None;
                        self.timing.tick_after = self.timing.last.saturating_add(CHECK);
                        Phase::Advance
                    }
                    _ => return self.fault(Reject::Faulted),
                };
            if self.stopping.is_some_and(Stop::barrier) {
                self.timing.reset();
            } else {
                self.timing.phase = phase;
            }
            Ok(self.wake(delay))
        }
    }

    #[cfg(test)]
    mod clock_checks {
        use super::*;
        use crate::input_bridge::{Pressure, Sample};

        #[test]
        fn due_tick_never_passes_an_earlier_or_untimed_release() {
            let timing = Timing { last: Duration::from_millis(300), due: Some(110.), ..Timing::default() };
            let release = |time_ms| {
                Some(Command::Up {
                    id: 7,
                    sample: Some(Sample {
                        x: 0.,
                        y: 0.,
                        time_ms,
                        pressure: Pressure::Measured(0.1),
                        lean: None,
                        roll: None,
                    }),
                })
            };
            assert_eq!(timing.tick(release(109.)), None);
            assert_eq!(timing.tick(release(110.)), None);
            assert_eq!(timing.tick(release(111.)), Some(111.));
            assert_eq!(timing.tick(Some(Command::Up { id: 7, sample: None })), None);
            assert_eq!(timing.tick(Some(Command::CancelAll)), None);
            assert_eq!(timing.tick(None), Some(300.));
        }

        #[test]
        fn wrapped_xi2_lift_on_draw_and_hold_deadline_precedes_tick() {
            use crate::{
                input_bridge::Hit,
                native_input::{
                    Device, Point, Tool,
                    backend_contract::ingress::Session,
                    platform_pen::{Axis, Pen},
                },
                viewport::{Geometry, LogicalRect, TargetLimits},
            };

            let mut seat = Session::new().unwrap();
            let rect = LogicalRect { left: 0., top: 0., width: 128., height: 64. };
            let limits = TargetLimits { max_edge: 512, max_bytes: 1_048_576 };
            seat.arm(Geometry::new(rect, 1., limits).unwrap()).unwrap();
            let force = Axis { value: 512., min: 0., max: 2048. };
            let pen = Pen::xinput(false, Some(force), None).unwrap();
            let device = Device { slot: Session::slot(7), tool: Tool::Pen(pen) };
            let now = Duration::from_millis(1200);
            let time = seat.clock.stamp(u32::MAX - 1049, Duration::from_millis(82)).unwrap();
            let start = Point { x: 1., y: 4., time };
            let down = seat.land(7, true, false, || Ok((pen, start)), |_| Hit::Canvas).unwrap();
            assert!(matches!(down, Some(Command::Down { .. })));
            let owner = seat.capture(7).unwrap();
            let end = Point { x: 101., time: seat.clock.stamp(u32::MAX - 649, now).unwrap(), ..start };
            let Command::Move { sample, .. } = seat.input.moved(owner, device, end).unwrap() else { panic!() };
            // The default 650 ms hold starts at the last qualifying motion.
            let timing = Timing { last: now, due: Some(sample.time_ms + 650.), ..Timing::default() };
            let lifted = Point { time: seat.clock.stamp(0, now).unwrap(), ..end };
            let up = seat.input.up(owner, device, Some(lifted)).unwrap();
            assert_eq!(timing.due, Some(1132.));
            assert_eq!(timing.tick(Some(up)), None);
            assert!(matches!(up, Command::Up { sample: Some(s), .. } if s.time_ms == 1132.));
        }

        #[test]
        fn exact_millisecond_wakes_without_rounding_away_adjacent_nanoseconds() {
            let due = Duration::from_millis(1001);
            let ns = Duration::from_nanos(1);
            let mut timing = Timing { last: due - ns, due: Some(1001.), ..Timing::default() };
            assert_eq!(timing.tick(None), None);
            timing.last = due;
            assert_eq!(timing.tick(None), Some(1001.));
            timing.last += ns;
            assert!(timing.tick(None).is_some_and(|v| v > 1001.));
        }

        #[test]
        fn wait_uses_a_real_deadline_and_bounds_both_idle_and_repeat() {
            let mut timing = Timing { last: Duration::from_millis(200), ..Timing::default() };
            assert_eq!(timing.tick(None), None);
            assert_eq!(timing.wait(), CHECK);
            timing.due = Some(202.5);
            assert_eq!(timing.tick(None), None);
            assert_eq!(timing.wait(), Duration::from_micros(2500));
            timing.last = Duration::from_millis(204);
            assert_eq!(timing.tick(None), Some(204.));
            timing.tick_after = timing.last + CHECK;
            assert_eq!(timing.tick(None), None);
            assert_eq!(timing.wait(), CHECK);
        }
    }
}

fn completion<T>(receiver: &std::sync::mpsc::Receiver<T>) -> Result<Option<T>, Stop> {
    use std::sync::mpsc::TryRecvError;
    match receiver.try_recv() {
        Ok(value) => Ok(Some(value)),
        Err(TryRecvError::Empty) => Ok(None),
        Err(TryRecvError::Disconnected) => Err(Stop::OpenFailed),
    }
}

/// A read cap includes ignored reports. Stop on the very first actionable
/// command. No second read until the document owner acknowledges the first.
const READ_LIMIT: usize = 32;

enum Read {
    Idle,
    Ignored,
    Dispatch(Command),
}

fn drain(transfer: &mut Transfer, mut read: impl FnMut() -> Result<Read, Stop>) -> Poll {
    if let Some(held) = transfer.offer() {
        return held;
    }
    for _ in 0..READ_LIMIT {
        match read() {
            Ok(Read::Idle) => return Poll::Idle,
            Ok(Read::Ignored) => continue,
            Ok(Read::Dispatch(command)) => transfer.command = Some(command),
            Err(reason) => transfer.stop(reason),
        }
        if let Some(held) = transfer.offer() {
            return held;
        }
    }
    Poll::More
}

// Compare the exact snapped rectangle supplied by NativeViewport::resize.
// An unsnapped logical hitbox may differ by half a physical pixel per edge.
fn same_canvas(geometry: Geometry, scale: f32, (x, y, w, h): (f32, f32, f32, f32)) -> bool {
    if scale != geometry.display_scale() || w <= 0. || h <= 0. {
        return false;
    }
    let edge = |v: f32| {
        let p = v * scale;
        f64::from((p.abs() - 0.5).ceil().copysign(p))
    };
    let (left, top, right, bottom) = (edge(x), edge(y), edge(x + w), edge(y + h));
    let s = f64::from(scale);
    let b = geometry.bounds();
    b.left == left / s && b.top == top / s && b.width == (right - left) / s && b.height == (bottom - top) / s
}

#[cfg(feature = "gpui-input")]
pub use window::{Canvas, Current, Host};

#[cfg(feature = "gpui-input")]
mod window {
    use super::{
        Attachment, Focus, Geometry, Poll, Read, Receipt, Refused, Reject, SessionToken, Stop, Tablet, Transfer,
        approved, drain, same_canvas, valid_list,
    };
    use crate::{
        input_bridge::Hit,
        native_input::{
            NativeInput,
            backend_contract::{
                Unavailable, XcbSurface, inspect,
                x11::{Completion, Seat, Step},
            },
        },
    };
    use gpui::{
        AnyWindowHandle, App, Bounds, FocusHandle, Hitbox, HitboxBehavior, HitboxId, Pixels, Window, point, px,
    };
    use std::{
        ffi::OsString,
        sync::mpsc::{self, Receiver},
        thread::{Builder, JoinHandle},
        time::Duration,
    };

    /// Construct only in the canvas prepaint callback. Retain the replacement
    /// in Studio when its corresponding frame has actually been published.
    pub struct Canvas {
        window: AnyWindowHandle,
        token: SessionToken,
        hitbox: Hitbox,
    }

    /// Recompute from Studio's current gate and canvas binding on every call.
    pub struct Current<'a> {
        pub token: SessionToken,
        pub geometry: Option<Geometry>,
        pub focus: Focus,
        pub handle: &'a FocusHandle,
        pub canvas: &'a Canvas,
    }

    struct Opening {
        receiver: Receiver<Completion>,
        expected: Vec<Tablet>,
    }

    /// Retained on the GPUI foreground thread. Never duplicate this owner for
    /// the same window or call a GPUI mouse paint route in parallel.
    pub struct Host {
        window: AnyWindowHandle,
        surface: XcbSurface,
        display: OsString,
        seat: Seat,
        focus: Option<FocusHandle>,
        canvas: Option<HitboxId>,
        worker: Option<JoinHandle<()>>,
        opening: Option<Opening>,
        transfer: Option<Transfer>,
        retired: Option<SessionToken>,
    }

    impl Host {
        pub fn new(window: &Window, cx: &App) -> Result<Self, Stop> {
            let surface = inspect(window).map_err(Stop::Backend)?;
            let display = cx
                .graphical_environment()
                .and_then(|g| g.x11_display)
                .filter(|d| !d.is_empty())
                .ok_or(Stop::Backend(Unavailable::MissingXDisplay))?;
            Ok(Self {
                window: window.window_handle(),
                surface,
                display,
                seat: Seat::new().map_err(Stop::Backend)?,
                focus: None,
                canvas: None,
                worker: None,
                opening: None,
                transfer: None,
                retired: None,
            })
        }

        /// Studio::native::Host::input must borrow this router directly.
        pub fn input(&mut self) -> &mut NativeInput {
            &mut self.seat.session.input
        }

        pub fn prepaint(
            &mut self,
            window: &mut Window,
            token: SessionToken,
            bounds: Bounds<Pixels>,
        ) -> Result<Canvas, Stop> {
            if window.window_handle() != self.window {
                return Err(Stop::WrongWindow);
            }
            if self.transfer.as_ref().is_some_and(|t| t.binding.token != token || t.stopping.is_some()) {
                return Err(Stop::Replaced);
            }
            let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
            self.canvas = Some(hitbox.id);
            Ok(Canvas { window: self.window, token, hitbox })
        }

        fn check(&self, window: &Window, cx: &App, current: &Current<'_>) -> Result<Geometry, Stop> {
            if self.window != window.window_handle()
                || self.window != current.canvas.window
                || self.surface != inspect(window).map_err(Stop::Backend)?
                || cx.graphical_environment().and_then(|g| g.x11_display).as_ref() != Some(&self.display)
            {
                return Err(Stop::WrongWindow);
            }
            if current.canvas.token != current.token || self.canvas != Some(current.canvas.hitbox.id) {
                return Err(Stop::Replaced);
            }
            if !window.is_visible()
                || !window.is_window_active()
                || window.has_active_prompt()
                || current.focus != Focus::Canvas
                || !current.handle.is_focused(window)
                || self.focus.as_ref().is_some_and(|h| h != current.handle)
            {
                return Err(Stop::Blur);
            }
            let geometry = current.geometry.ok_or(Stop::Resize)?;
            let bounds = &current.canvas.hitbox.bounds;
            if !same_canvas(
                geometry,
                window.scale_factor(),
                (bounds.origin.x.into(), bounds.origin.y.into(), bounds.size.width.into(), bounds.size.height.into()),
            ) {
                return Err(Stop::Resize);
            }
            Ok(geometry)
        }

        /// Explicit opt-in for this window and attachment. Only a string,
        /// numeric target and epoch travel to the one blocking opener.
        pub fn open(
            &mut self,
            window: &Window,
            cx: &App,
            current: Current<'_>,
            expected: &[Tablet],
        ) -> Result<Attachment, Stop> {
            if self.retired == Some(current.token) {
                return Err(Stop::Replaced);
            }
            if self.transfer.is_some() || self.worker.as_ref().is_some_and(|worker| !worker.is_finished()) {
                return Err(Stop::Backend(Unavailable::AlreadyActive));
            }
            let geometry = self.check(window, cx, &current)?;
            if !valid_list(expected) {
                return Err(Stop::Unqualified);
            }
            let request = self.seat.prepare(window, Some(self.display.clone()), geometry).map_err(Stop::Backend)?;
            let epoch = self.input().epoch();
            let (sender, receiver) = mpsc::sync_channel(1);
            let worker = Builder::new().name("Menrva XI2 open".into()).spawn(move || {
                let _ = sender.try_send(request.open());
            });
            let Ok(worker) = worker else {
                self.seat.detach().map_err(Stop::Backend)?;
                return Err(Stop::OpenFailed);
            };
            self.worker = Some(worker);
            self.focus = Some(current.handle.clone());
            self.opening = Some(Opening { receiver, expected: expected.to_vec() });
            let key = Attachment { token: current.token, epoch, geometry };
            self.transfer = Some(Transfer::new(key));
            Ok(key)
        }

        fn ready(&mut self, window: &Window) -> Result<bool, Stop> {
            let Some(opening) = &self.opening else {
                return Ok(true);
            };
            let Some(completion) = super::completion(&opening.receiver)? else {
                return Ok(false);
            };
            self.seat.attach(window, Some(self.display.clone()), completion).map_err(Stop::Backend)?;
            if !approved(&opening.expected, self.seat.devices()) {
                return Err(Stop::Unqualified);
            }
            self.opening = None;
            Ok(true)
        }

        /// Call synchronously on blur, invalidation, loss or close, even
        /// when the next frame will never arrive. No join or blocking receive.
        pub fn retire(&mut self, key: Attachment, reason: Stop) -> Result<(), Reject> {
            let transfer = self.transfer.as_mut().ok_or(Reject::Stale)?;
            transfer.check(key)?;
            transfer.stop(reason);
            self.opening = None;
            self.focus = None;
            self.canvas = None;
            // The same router may already have been invalidated by Studio.
            // Transfer accounts for cancellation using dispatch receipts.
            self.seat.detach().map_err(|_| Reject::Exhausted)?;
            Ok(())
        }

        /// Call until Stopped, including after close. No window is needed
        /// once retirement has started.
        pub fn retiring(&mut self, key: Attachment) -> Result<Poll, Reject> {
            let t = self.transfer.as_mut().ok_or(Reject::Stale)?;
            t.check(key)?;
            if t.stopping.is_none() {
                return Err(Reject::Transition);
            }
            t.offer().ok_or(Reject::Faulted)
        }

        pub fn pump(
            &mut self,
            key: Attachment,
            window: &Window,
            cx: &App,
            current: Current<'_>,
            elapsed: Duration,
        ) -> Result<Poll, Reject> {
            let transfer = self.transfer.as_ref().ok_or(Reject::Detached)?;
            transfer.check(key)?;
            // A delayed callback cannot tear down a replacement attachment.
            if current.token != transfer.binding.token
                || current.canvas.token != current.token
                || window.window_handle() != self.window
                || current.canvas.window != self.window
            {
                return Err(Reject::Stale);
            }
            if transfer.stopping.is_some() {
                return self.retiring(key);
            }
            if self.canvas != Some(current.canvas.hitbox.id) {
                return Err(Reject::Stale);
            }
            let binding = transfer.binding;
            let ready = binding
                .validate(current.token, current.geometry, current.focus, self.input().epoch())
                .and_then(|_| self.check(window, cx, &current))
                .and_then(|_| self.ready(window));
            match ready {
                Ok(false) => return Ok(Poll::Idle),
                Err(reason) => {
                    self.retire(key, reason)?;
                    return self.retiring(key);
                }
                Ok(true) => {}
            }
            let t = self.transfer.as_mut().ok_or(Reject::Detached)?;
            let canvas = t.canvas_hit();
            let result = drain(t, || {
                let event = self
                    .seat
                    .poll(elapsed, |at| {
                        if binding.geometry.hit(at.x, at.y).is_some()
                            && current.canvas.hitbox.is_hovered_at(point(px(at.x as f32), px(at.y as f32)), window)
                        {
                            canvas
                        } else {
                            Hit::Interface
                        }
                    })
                    .map_err(Stop::Backend)?;
                match event {
                    Step::Idle => Ok(Read::Idle),
                    Step::Ignored => Ok(Read::Ignored),
                    Step::Dispatch(command) => Ok(Read::Dispatch(command)),
                    Step::Detached { reason, .. } => Err(Stop::Backend(reason)),
                }
            });
            if let Some(reason) = t.stopping {
                self.retire(key, reason)?;
            }
            Ok(result)
        }

        /// Check before taking an ordinary queued draw in the input_turn
        /// path. Keep it queued across partial drains and pending cancellation.
        /// This says nothing about GPU readiness or native frame identity.
        #[cfg(feature = "core-adapter")]
        pub fn can_submit_draw(&self, key: Attachment) -> Result<bool, Reject> {
            let t = self.transfer.as_ref().ok_or(Reject::Detached)?;
            t.check(key)?;
            Ok(t.draw_allowed())
        }

        /// Opt-in connected path. This replaces manual pump / issue_input /
        /// complete_input calls. Call at most once per foreground turn, with
        /// Driver's monotonic elapsed clock. After retire pass None for live.
        #[cfg(feature = "core-adapter")]
        pub fn input_turn<J: Send + 'static, D: Send + 'static>(
            &mut self,
            key: Attachment,
            elapsed: Duration,
            live: Option<(&Window, &App, Current<'_>)>,
            worker: &mut crate::document_worker::DocumentWorker<J, D>,
        ) -> Result<super::Turn, Reject> {
            let t = self.transfer.as_mut().ok_or(Reject::Detached)?;
            let retained = t.begin(key, elapsed, worker.pending() != 0)?;
            if worker.ticket().generation() != Some(key.token) && !t.stopping.is_some_and(Stop::barrier) {
                self.retire(key, Stop::Replaced)?;
            }
            let poll = if self.transfer.as_ref().is_some_and(|t| t.stopping.is_some()) {
                self.retiring(key)?
            } else {
                let (window, cx, current) = live.ok_or(Reject::Transition)?;
                self.pump(key, window, cx, current, elapsed)?
            };
            self.dispatch_step(|t| t.turn(poll, retained, worker))
        }

        /// The sole Studio driver polls and returns the raw reply before
        /// flattening. A foreign ticket does not release the in-flight credit.
        #[cfg(feature = "core-adapter")]
        pub fn input_reply<J, D>(
            &mut self,
            key: Attachment,
            reply: &crate::document_worker::Reply<J, D>,
        ) -> Result<super::Turn, Reject> {
            self.dispatch_step(|t| t.receive(key, reply))
        }

        /// Unknown outcome. Report the fault and keep the old owner's barrier.
        #[cfg(feature = "core-adapter")]
        pub fn input_lost(&mut self, key: Attachment, ticket: crate::document_worker::Ticket) -> Result<(), Reject> {
            self.dispatch_step(|t| t.failed(key, ticket))
        }

        /// Submit immediately from the existing Studio driver. Do not await
        /// while borrowing the bridge. The driver polls its own worker.
        #[cfg(feature = "core-adapter")]
        pub fn issue_input<J: Send + 'static, D: Send + 'static>(
            &mut self,
            delivery: super::Delivery,
            worker: &mut crate::document_worker::DocumentWorker<J, D>,
        ) -> Result<super::WorkerStep, Reject> {
            let epoch = self.input().epoch();
            let t = self.transfer.as_ref().ok_or(Reject::Detached)?;
            if t.sent != Some(delivery.receipt) {
                return Err(Reject::Stale);
            }
            if t.stopping.is_none() && epoch != t.binding.epoch {
                self.retire(t.binding, Stop::DroppedPacket)?;
            }
            self.dispatch_step(|t| t.issue(delivery, worker))
        }

        /// A receipt without an authoritative reply goes through lost().
        #[cfg(feature = "core-adapter")]
        pub fn complete_input<J, D>(
            &mut self,
            receipt: Receipt,
            reply: &crate::document_worker::Reply<J, D>,
        ) -> Result<super::WorkerStep, Reject> {
            self.dispatch_step(|t| t.complete(receipt, reply))
        }

        #[cfg(feature = "core-adapter")]
        fn dispatch_step<T>(&mut self, f: impl FnOnce(&mut Transfer) -> Result<T, Reject>) -> Result<T, Reject> {
            let t = self.transfer.as_mut().ok_or(Reject::Detached)?;
            let key = t.binding;
            let previous = t.stopping;
            let result = f(t);
            if let Some(reason) = t.stopping
                && previous != Some(reason)
            {
                self.retire(key, reason)?;
            }
            result
        }

        /// Pass the inner dispatcher result, never a successful worker enqueue.
        pub fn settle(&mut self, receipt: Receipt, result: Result<(), Refused>) -> Result<(), Reject> {
            let t = self.transfer.as_mut().ok_or(Reject::Detached)?;
            if t.sent != Some(receipt) {
                return Err(Reject::Stale);
            }
            let key = t.binding;
            let outcome = t.settle(receipt, result);
            if t.stopping == Some(Stop::DeliveryLost) {
                self.retire(key, Stop::DeliveryLost)?;
            }
            outcome
        }

        /// An uncertain worker outcome must never be retried.
        pub fn lost(&mut self, receipt: Receipt) -> Result<(), Reject> {
            let t = self.transfer.as_mut().ok_or(Reject::Detached)?;
            t.lost(receipt)?;
            let key = t.binding;
            self.retire(key, Stop::DeliveryLost)
        }

        /// Release only after Stopped. For a barrier reason, Studio must
        /// first finish the real old-token retirement and quiescence checks.
        pub fn finish(&mut self, key: Attachment) -> Result<(), Reject> {
            let t = self.transfer.as_ref().ok_or(Reject::Stale)?;
            t.check(key)?;
            if let Some(token) = t.finished()? {
                self.retired = Some(token);
            }
            self.transfer = None;
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        dispatch::{AfterCancel, CoreMove, CoreSample, Dispatcher, Progress, SessionPort, Transition},
        input_bridge::{ContactKey, Hit, Kind, Pressure},
        native_input::{
            Device, Mouse, NativeInput, Point, Route, Tool,
            platform_pen::{Axis, Pen},
        },
        viewport::{LogicalRect, TargetLimits},
    };
    use std::{
        sync::{Arc, Mutex},
        time::Duration,
    };

    #[derive(Default)]
    struct Trace(Mutex<Vec<&'static str>>, Mutex<bool>);
    impl SessionPort for Trace {
        type Action = ();
        fn set_pen_tilt_known(&self, known: bool) {
            assert!(known);
        }
        fn touch_down(&self, _: u64, kind: Kind, samples: Vec<CoreSample>) -> Vec<()> {
            assert_eq!(kind, Kind::StylusEraser);
            assert_eq!(samples[0].pressure, 0.5);
            assert!(samples[0].tilt > 0.);
            self.0.lock().unwrap().push("down");
            vec![]
        }
        fn touch_move(&self, _: u64, _: Vec<CoreSample>) -> Vec<()> {
            self.0.lock().unwrap().push("move");
            vec![]
        }
        fn touch_up(&self, _: u64, samples: Vec<CoreSample>) -> Vec<()> {
            assert!(samples.is_empty());
            self.0.lock().unwrap().push("up");
            vec![]
        }
        fn touch_cancel(&self) -> Vec<()> {
            self.0.lock().unwrap().push("cancel");
            vec![]
        }
        fn touch_moves(&self, _: Vec<CoreMove>) -> Vec<()> {
            panic!("unexpected group")
        }
        fn touch_cancel_one(&self, _: u64) -> Vec<()> {
            panic!("unexpected single cancel")
        }
        fn touch_pointers(&self, _: Vec<u64>) -> Vec<()> {
            panic!("unexpected reconciliation")
        }
        fn touch_tick(&self, _: f64) -> Vec<()> {
            panic!("unexpected tick")
        }
        fn touch_deadline(&self) -> Option<f64> {
            None
        }
        fn cancellation_quiescent(&self) -> bool {
            *self.1.lock().unwrap()
        }
    }

    fn setup() -> (Transfer, Dispatcher<Trace>, Arc<Trace>, [Command; 3]) {
        let mut d = Dispatcher::new(1, 1).unwrap();
        let trace = Arc::new(Trace::default());
        let token = d.attach(trace.clone()).unwrap();
        let geometry = Geometry::new(
            LogicalRect { left: 4., top: 2., width: 100., height: 50. },
            2.,
            TargetLimits { max_edge: 1024, max_bytes: 1_048_576 },
        )
        .unwrap();
        let mut input = NativeInput::new(Route::NativeOnly).unwrap();
        input.set_geometry(Some(geometry)).unwrap();
        input.set_focus(Focus::Canvas).unwrap();
        let epoch = input.epoch();
        let p = Point { x: 6., y: 3., time: Duration::from_millis(19) };
        let promoted = Mouse::Down { at: p, first_mouse: false };
        assert!(input.mouse(epoch, promoted, Hit::Canvas).is_err());
        let tilt = Axis { value: 19., min: -64., max: 63. };
        let pen = Pen::xinput(true, Some(Axis { value: 1024., min: 0., max: 2048. }), Some((tilt, tilt))).unwrap();
        let dev = Device { slot: ContactKey { device: 20, contact: 1 }, tool: Tool::Pen(pen) };
        let (cap, down) = input.down(epoch, dev, Hit::Canvas, p).unwrap();
        let moved = input.moved(cap, dev, Point { x: 8., ..p }).unwrap();
        let up = input.up(cap, dev, None).unwrap();
        assert!(input.mouse(epoch, promoted, Hit::Canvas).is_err());
        let Command::Down { sample, .. } = down else { panic!() };
        assert_eq!((sample.x, sample.y, sample.pressure), (4., 2., Pressure::Measured(0.5)));
        (Transfer::new(Attachment { token, epoch, geometry }), d, trace, [down, moved, up])
    }

    fn submit(poll: Poll) -> Delivery {
        let Poll::Submit(d) = poll else { panic!("expected delivery") };
        d
    }

    fn event(t: &mut Transfer, cmd: Command) -> Delivery {
        submit(drain(t, || Ok(Read::Dispatch(cmd))))
    }

    #[test]
    fn bounded_open_returns_immediately_and_a_late_worker_cannot_reconnect() {
        use std::sync::mpsc::{TrySendError, sync_channel};
        let (sender, receiver) = sync_channel(1);
        assert_eq!(completion(&receiver), Ok(None));
        sender.try_send(4).unwrap();
        assert_eq!(sender.try_send(5), Err(TrySendError::Full(5)));
        assert_eq!(completion(&receiver), Ok(Some(4)));
        drop(sender);
        assert_eq!(completion(&receiver), Err(Stop::OpenFailed));
        let (old, retired) = sync_channel(1);
        drop(retired);
        assert_eq!(old.try_send(6), Err(TrySendError::Disconnected(6)));
    }

    #[test]
    fn late_close_and_resize_cannot_retire_a_refocused_canvas_on_the_same_document() {
        let (t, _, _, [down, ..]) = setup();
        let mut input = NativeInput::new(Route::NativeOnly).unwrap();
        input.set_geometry(Some(t.binding.geometry)).unwrap();
        input.set_focus(Focus::Canvas).unwrap();
        let old = Attachment { epoch: input.epoch(), ..t.binding };
        input.set_focus(Focus::Interface).unwrap();
        input.set_focus(Focus::Canvas).unwrap();
        let new = Attachment { epoch: input.epoch(), ..old };
        assert_eq!(old.token(), new.token());
        assert_ne!(old, new);
        let mut live = Transfer::new(new);
        let first = event(&mut live, down);
        for cause in [Stop::Close, Stop::Resize, Stop::Blur] {
            assert_eq!(live.check(old).map(|()| live.stop(cause)), Err(Reject::Stale));
            assert_eq!(live.sent, Some(first.receipt));
            assert_eq!(live.stopping, None);
        }
        assert_eq!(live.check(new), Ok(()));
        live.settle(first.receipt, Ok(())).unwrap();
        live.stop(Stop::Blur);
        let cancel = submit(live.offer().unwrap());
        assert_eq!(cancel.request, Request::Contact(Command::CancelAll));
        assert_eq!(live.check(old), Err(Reject::Stale));
        assert_eq!(live.finished(), Err(Reject::Busy));
    }

    #[cfg(feature = "core-adapter")]
    #[test]
    fn only_a_returned_matching_busy_contact_can_be_retried() {
        use crate::document_worker::{Command as Work, Refusal};
        let (mut t, _, _, [down, ..]) = setup();
        let mut item = event(&mut t, down);
        for refusal in [Refusal::Full, Refusal::Busy] {
            let receipt = item.receipt;
            let work = Work::<()>::Input(item.request);
            assert_eq!(t.unstarted(receipt, refusal, &work), Ok(WorkerStep::Retry));
            item = submit(t.offer().unwrap());
            assert_eq!(item.request, Request::Contact(down));
            assert_ne!(receipt, item.receipt);
            assert_eq!(t.unstarted(receipt, refusal, &work), Err(Reject::Stale));
        }
        let wrong = Work::<()>::Input(Request::Tick(1.));
        assert_eq!(t.unstarted(item.receipt, Refusal::Full, &wrong), Err(Reject::Faulted));
        assert_eq!(t.stopping, Some(Stop::DeliveryLost));
        assert_eq!(t.finished(), Ok(Some(t.binding.token)));
    }

    #[cfg(feature = "core-adapter")]
    #[test]
    fn offered_contacts_and_pending_cancellation_hold_the_draw_slot() {
        let (mut t, _, _, [down, ..]) = setup();
        assert!(t.draw_allowed());
        let first = event(&mut t, down);
        assert!(!t.draw_allowed());
        t.stop(Stop::Blur);
        t.settle(first.receipt, Ok(())).unwrap();
        assert!(!t.draw_allowed());
        let cancel = submit(t.offer().unwrap());
        assert_eq!(cancel.request, Request::Contact(Command::CancelAll));
        assert!(!t.draw_allowed());
        t.settle(cancel.receipt, Ok(())).unwrap();
        assert!(t.draw_allowed());
        t.stop(Stop::Close);
        assert!(!t.draw_allowed());
    }

    #[test]
    fn exact_device_set_and_paired_tilt_are_rechecked() {
        let p = Tablet { id: 20, eraser: true, paired_tilt: true };
        let good = [(20, true, true)];
        assert!(approved(&[p], good.into_iter()));
        for list in [vec![], vec![p, p], vec![Tablet { id: 1, ..p }], vec![Tablet { id: 276, ..p }]] {
            assert!(!approved(&list, good.into_iter()));
        }
        for wrong in
            [vec![], vec![(20, true, false)], vec![(20, false, true)], vec![(20, true, true), (9, false, true)]]
        {
            assert!(!approved(&[p], wrong.into_iter()));
        }
    }

    #[test]
    fn swapping_stylus_and_eraser_ids_requires_new_approval() {
        let tip = Tablet { id: 20, eraser: false, paired_tilt: true };
        let eraser = Tablet { id: 21, eraser: true, paired_tilt: true };
        // Seat::devices reports in ID order. Approval order is immaterial.
        let original = [eraser, tip];
        let replacement = [Tablet { id: 20, ..eraser }, Tablet { id: 21, ..tip }];
        let before = [(20, false, true), (21, true, true)];
        let after = [(20, true, true), (21, false, true)];
        assert!(approved(&original, before.into_iter()));
        assert!(!approved(&original, after.into_iter()));
        assert!(approved(&replacement, after.into_iter()));
        assert!(!approved(&replacement, before.into_iter()));
    }

    #[test]
    fn stale_epoch_geometry_focus_and_dpi_fail_closed() {
        let (t, _, _, _) = setup();
        let (other, _, _, _) = setup();
        let b = t.binding;
        let g = Some(b.geometry);
        assert_eq!(b.validate(b.token, g, Focus::Canvas, b.epoch), Ok(()));
        assert_eq!(b.validate(b.token, None, Focus::Canvas, b.epoch), Err(Stop::Resize));
        assert_eq!(b.validate(other.binding.token, g, Focus::Canvas, b.epoch), Err(Stop::Replaced));
        assert_eq!(b.validate(b.token, g, Focus::Interface, b.epoch), Err(Stop::Blur));
        assert_eq!(b.validate(b.token, g, Focus::Canvas, other.binding.epoch), Err(Stop::DroppedPacket));
        assert!(same_canvas(b.geometry, 2., (4.25, 2., 100., 50.)));
        assert!(!same_canvas(b.geometry, 2., (4.26, 2., 100., 50.)));
        assert!(!same_canvas(b.geometry, 1., (4., 2., 100., 50.)));
    }

    #[test]
    fn ignored_budget_and_idle_never_spin_or_skip_actionable_input() {
        let (mut t, _, _, [down, ..]) = setup();
        let mut reads = 0;
        assert!(matches!(
            drain(&mut t, || {
                reads += 1;
                Ok(Read::Ignored)
            }),
            Poll::More
        ));
        assert_eq!(reads, READ_LIMIT);
        assert!(matches!(drain(&mut t, || Ok(Read::Idle)), Poll::Idle));
        let initial = event(&mut t, down);
        assert!(matches!(drain(&mut t, || panic!("read ahead")), Poll::Idle));
        assert_eq!(initial.request, Request::Contact(down));
    }

    #[test]
    fn overlapping_tablet_cannot_supply_the_active_erasers_lift() {
        use crate::native_input::backend_contract::ingress::Session;

        let (mut t, mut d, trace, _) = setup();
        let token = t.binding.token;
        let mut s = Session::new().unwrap();
        t.binding.epoch = s.arm(t.binding.geometry).unwrap();
        let at = Point { x: 6., y: 3., time: Duration::from_millis(19) };
        let tilt = |value| Axis { value, min: -64., max: 63. };
        let force = |value| Some(Axis { value, min: 0., max: 2048. });
        let tip = |v| Pen::xinput(false, force(v), None).unwrap();
        let eraser = Pen::xinput(true, force(1024.), Some((tilt(19.), tilt(-9.)))).unwrap();
        let land = |s: &mut Session, t: &Transfer, id, press: bool, pen| {
            s.land(id, press, !press, || Ok((pen, at)), |_| t.canvas_hit()).unwrap()
        };
        let first = land(&mut s, &t, 20, true, eraser).unwrap();
        let down = event(&mut t, first);
        t.settle(down.receipt, d.submit(token, down.request)).unwrap();
        d.advance(token).unwrap();

        // A second pressed tip and a separate pressureless button must
        // neither acquire a contact nor leave a pending drag after lift.
        assert_eq!(land(&mut s, &t, 21, true, tip(512.)), None);
        assert_eq!(land(&mut s, &t, 22, true, tip(0.)), None);
        assert_eq!(s.input.count(), 1);
        let cap = s.capture(20).unwrap();
        let dev = Device { slot: Session::slot(20), tool: Tool::Pen(eraser) };
        let motion = s.input.moved(cap, dev, Point { x: 8., ..at }).unwrap();
        let released = Device { tool: Tool::Pen(Pen::xinput(true, None, None).unwrap()), ..dev };
        let lift = s.input.up(cap, released, Some(at)).unwrap();
        for cmd in [motion, lift] {
            let item = event(&mut t, cmd);
            t.settle(item.receipt, d.submit(token, item.request)).unwrap();
            d.advance(token).unwrap();
        }
        assert_eq!(*trace.0.lock().unwrap(), ["down", "move", "up"]);
        assert_eq!(land(&mut s, &t, 22, false, tip(512.)), None);
        assert!(matches!(land(&mut s, &t, 21, true, tip(512.)), Some(Command::Down { kind: Kind::Stylus, .. })));
    }

    #[test]
    fn real_dispatcher_retries_only_busy_and_keeps_equal_time_order() {
        let (mut t, mut d, trace, commands) = setup();
        let token = t.binding.token;
        for (i, cmd) in commands.into_iter().enumerate() {
            let mut item = event(&mut t, cmd);
            if i != 0 {
                let prev = item.receipt;
                let result = d.submit(token, item.request);
                assert!(matches!(result, Err(Refused { reason: Reject::Busy, .. })));
                t.settle(prev, result).unwrap();
                assert_eq!(d.advance(token), Ok(Progress::Executed));
                item = submit(drain(&mut t, || panic!("must retry before reading")));
                assert_eq!(item.request, Request::Contact(cmd));
                assert_eq!(t.settle(prev, Ok(())), Err(Reject::Stale));
            }
            t.settle(item.receipt, d.submit(token, item.request)).unwrap();
        }
        assert_eq!(d.advance(token), Ok(Progress::Executed));
        t.stop(Stop::Blur);
        assert!(matches!(t.offer(), Some(Poll::Stopped { barrier: false, .. })));
        assert_eq!(*trace.0.lock().unwrap(), ["down", "move", "up"]);
    }

    #[test]
    fn disconnect_dropped_packet_or_blur_cancel_once_even_under_pressure() {
        for loss in [Stop::Backend(Unavailable::Disconnected), Stop::DroppedPacket, Stop::Blur] {
            let (mut t, mut d, trace, [down, ..]) = setup();
            let token = t.binding.token;
            let first = event(&mut t, down);
            t.settle(first.receipt, d.submit(token, first.request)).unwrap();
            let cancel = submit(drain(&mut t, || Err(loss)));
            assert_eq!(cancel.request, Request::Contact(Command::CancelAll));
            t.stop(Stop::Blur);
            t.settle(cancel.receipt, d.submit(token, cancel.request)).unwrap();
            d.advance(token).unwrap();
            assert_eq!(t.finished(), Err(Reject::Busy));
            let retry = submit(t.offer().unwrap());
            t.settle(retry.receipt, d.submit(token, retry.request)).unwrap();
            d.advance(token).unwrap();
            assert!(matches!(t.offer(),Some(Poll::Stopped{reason,barrier:false,..}) if reason==loss));
            assert_eq!(*trace.0.lock().unwrap(), ["down", "cancel"]);
        }
    }

    #[test]
    fn close_and_resize_defer_to_the_original_worker_barrier() {
        for reason in [Stop::Close, Stop::Resize, Stop::Replaced] {
            let (mut t, mut d, trace, [down, ..]) = setup();
            let token = t.binding.token;
            let first = event(&mut t, down);
            let accepted = d.submit(token, first.request);
            t.stop(reason);
            assert_eq!(t.finished(), Err(Reject::Busy));
            assert!(matches!(t.offer(), Some(Poll::Idle)));
            t.settle(first.receipt, accepted).unwrap();
            assert!(matches!(t.offer(), Some(Poll::Stopped { barrier: true, .. })));
            assert_eq!(t.finished(), Ok(Some(token)));
            d.begin_cancel(token, AfterCancel::ResumeSameSession).unwrap();
            assert!(matches!(d.finish_cancel(token), Err(Reject::Transition)));
            d.advance(token).unwrap();
            d.advance(token).unwrap();
            assert!(matches!(d.finish_cancel(token), Err(Reject::Busy)));
            *trace.1.lock().unwrap() = true;
            assert!(matches!(d.finish_cancel(token),Ok(Transition::Resumed(new)) if new!=token));
            assert_eq!(*trace.0.lock().unwrap(), ["down", "cancel"]);
        }
    }

    #[test]
    fn refused_landing_has_no_orphan_cancel_and_unknown_outcome_never_retries() {
        let (mut t, _, _, [down, ..]) = setup();
        let first = event(&mut t, down);
        t.stop(Stop::Blur);
        t.settle(first.receipt, Err(Refused { reason: Reject::Busy, request: first.request })).unwrap();
        assert!(matches!(t.offer(), Some(Poll::Stopped { barrier: false, .. })));
        let (mut other, _, _, [next, ..]) = setup();
        let newer = event(&mut other, next);
        assert_eq!(other.lost(first.receipt), Err(Reject::Stale));
        other.lost(newer.receipt).unwrap();
        other.stop(Stop::Close);
        assert!(matches!(other.offer(), Some(Poll::Stopped { reason: Stop::DeliveryLost, barrier: true, .. })));
    }
}
