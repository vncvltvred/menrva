//! Ordered dispatch and lifecycle for admitted input. Native CanvasSession and
//! GPUI UI implementations are intentionally supplied by a later host adapter.

use std::{
    collections::VecDeque,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

use crate::input_bridge::{Command, Kind, Sample};

/// Shape of menrva_core::PenSample. Missing axes are converted to the
/// existing desktop's neutral interface conventions, not sensor readings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CoreSample {
    pub x: f32,
    pub y: f32,
    pub pressure: f32,
    pub tilt: f32,
    pub orientation: f32,
    pub time_ms: f64,
    pub roll: f32,
}

impl From<Sample> for CoreSample {
    fn from(sample: Sample) -> Self {
        let (tilt, orientation) = sample.lean.map_or((0.0, std::f32::consts::FRAC_PI_2), |l| (l.tilt, l.orientation));
        Self {
            x: sample.x,
            y: sample.y,
            pressure: sample.pressure.core_value(),
            tilt,
            orientation,
            time_ms: sample.time_ms,
            roll: sample.roll.unwrap_or(0.0),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct CoreMove {
    pub id: u64,
    pub samples: Vec<CoreSample>,
}

/// A later host implements this against the actual shared CanvasSession,
/// with Action = menrva_core::TouchCommand. Do not mirror/filter that enum.
pub trait SessionPort {
    type Action;

    fn set_pen_tilt_known(&self, known: bool);
    fn touch_down(&self, id: u64, kind: Kind, samples: Vec<CoreSample>) -> Vec<Self::Action>;
    fn touch_move(&self, id: u64, samples: Vec<CoreSample>) -> Vec<Self::Action>;
    fn touch_moves(&self, moves: Vec<CoreMove>) -> Vec<Self::Action>;
    fn touch_up(&self, id: u64, samples: Vec<CoreSample>) -> Vec<Self::Action>;
    fn touch_cancel_one(&self, id: u64) -> Vec<Self::Action>;
    fn touch_cancel(&self) -> Vec<Self::Action>;
    fn touch_pointers(&self, ids: Vec<u64>) -> Vec<Self::Action>;
    fn touch_tick(&self, now_ms: f64) -> Vec<Self::Action>;
    fn touch_deadline(&self) -> Option<f64>;

    /// Explicit backend verification after cancel/drain. An empty returned
    /// command batch is not proof: core touch mail and deferred stroke lifts
    /// can still be pending. Implementations must fail closed until verified.
    fn cancellation_quiescent(&self) -> bool;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SessionToken {
    owner: u64,
    generation: u64,
}

/// Already-admitted input only, not raw GPUI input. Batches are bounded and
/// preserving order is more important than discarding intermediate samples.
#[derive(Clone, Debug, PartialEq)]
pub enum Request {
    Contact(Command),
    Simultaneous(Vec<(u64, Sample)>),
    Reconcile(Vec<u64>),
    Tick(f64),
}

impl Request {
    fn weight(&self) -> Option<usize> {
        match self {
            Self::Contact(_) => Some(1),
            Self::Simultaneous(moves) => {
                let count = moves.len();
                if count == 0
                    || count > 32
                    || moves
                        .iter()
                        .enumerate()
                        .any(|(i, (id, _))| moves.iter().take(i).any(|(earlier, _)| earlier == id))
                {
                    None
                } else {
                    Some(count)
                }
            }
            Self::Reconcile(ids) => {
                let count = ids.len();
                if count > 32 || ids.iter().enumerate().any(|(i, id)| ids.iter().take(i).any(|prior| prior == id)) {
                    None
                } else {
                    Some(count.max(1))
                }
            }
            Self::Tick(ms) if ms.is_finite() && *ms >= 0.0 => Some(1),
            Self::Tick(_) => None,
        }
    }

    fn execute<S: SessionPort>(self, session: &S) -> Vec<S::Action> {
        match self {
            Self::Contact(Command::Down { id, kind, sample, tilt_known }) => {
                if matches!(kind, Kind::Stylus | Kind::StylusEraser) {
                    session.set_pen_tilt_known(tilt_known);
                }
                session.touch_down(id, kind, vec![sample.into()])
            }
            Self::Contact(Command::Move { id, sample }) => session.touch_move(id, vec![sample.into()]),
            Self::Contact(Command::Up { id, sample }) => {
                session.touch_up(id, sample.into_iter().map(CoreSample::from).collect())
            }
            Self::Contact(Command::CancelOne { id }) => session.touch_cancel_one(id),
            Self::Contact(Command::CancelAll) => session.touch_cancel(),
            Self::Simultaneous(moves) => session.touch_moves(
                moves.into_iter().map(|(id, sample)| CoreMove { id, samples: vec![sample.into()] }).collect(),
            ),
            Self::Reconcile(ids) => session.touch_pointers(ids),
            Self::Tick(ms) => session.touch_tick(ms),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reject {
    Stale,
    Detached,
    Transition,
    Busy,
    Invalid,
    Exhausted,
    Faulted,
}

/// On submission refusal ownership returns to the caller: retry after space
/// frees or explicitly abort queued work, never silently drop an up/cancel.
#[derive(Clone, Debug, PartialEq)]
pub struct Refused {
    pub reason: Reject,
    pub request: Request,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AfterCancel {
    ResumeSameSession,
    Detach,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Open,
    CancelPending(AfterCancel),
    AwaitingQuiescence(AfterCancel),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Progress {
    Idle,
    Executed,
    ActionsPending,
    AwaitingQuiescence,
}

/// Returned by UI action handling. Refused means demonstrably no side effects
/// and permits an explicit retry; Uncertain may have applied and permanently
/// faults the bridge until the host resolves it through a separate recovery.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActionResult {
    Applied,
    Refused,
    Uncertain,
}

pub trait ActionSink<S: SessionPort> {
    /// A batch boundary is one core call, not necessarily one visual frame.
    /// The real UI sink must preserve its additional frame-level coalescing
    /// policy (e.g. fill thresholds) and flush at the matching terminal action.
    fn handle(&mut self, session: &Arc<S>, action: &S::Action, last_in_batch: bool) -> ActionResult;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActionStep {
    Idle,
    Applied,
    Refused,
    Faulted,
}

pub enum Transition<S> {
    Resumed(SessionToken),
    Detached(Arc<S>),
}

struct Attachment<S> {
    session: Arc<S>,
    token: SessionToken,
    phase: Phase,
}

/// A single serialized session and one opaque action batch from the core.
/// Request count and total sample/identity weight are bounded separately.
/// No next core call is made until its preceding action batch is handled.
/// Core-owned action batches may vary in size; the actual core is responsible
/// for those allocations, and this bridge never multiplies or drops them.
pub struct Dispatcher<S: SessionPort> {
    owner: u64,
    generation: u64,
    active: Option<Attachment<S>>,
    requests: VecDeque<(Request, usize)>,
    request_limit: usize,
    weight: usize,
    weight_limit: usize,
    actions: VecDeque<S::Action>,
    faulted: bool,
}

impl<S: SessionPort> Dispatcher<S> {
    pub fn new(request_limit: usize, weight_limit: usize) -> Result<Self, Reject> {
        if request_limit == 0 || weight_limit == 0 {
            return Err(Reject::Invalid);
        }
        static NEXT_OWNER: AtomicU64 = AtomicU64::new(1);
        let mut owner = NEXT_OWNER.load(Ordering::Relaxed);
        loop {
            let next = owner.checked_add(1).ok_or(Reject::Exhausted)?;
            match NEXT_OWNER.compare_exchange_weak(owner, next, Ordering::Relaxed, Ordering::Relaxed) {
                Ok(_) => break,
                Err(current) => owner = current,
            }
        }
        Ok(Self {
            owner,
            generation: 0,
            active: None,
            requests: VecDeque::new(),
            request_limit,
            weight: 0,
            weight_limit,
            actions: VecDeque::new(),
            faulted: false,
        })
    }

    fn next_token(&mut self) -> Result<SessionToken, Reject> {
        self.generation = self.generation.checked_add(1).ok_or(Reject::Exhausted)?;
        Ok(SessionToken { owner: self.owner, generation: self.generation })
    }

    pub fn attach(&mut self, session: Arc<S>) -> Result<SessionToken, Reject> {
        if self.faulted {
            return Err(Reject::Faulted);
        }
        if self.active.is_some() {
            return Err(Reject::Busy);
        }
        let token = self.next_token()?;
        self.active = Some(Attachment { session, token, phase: Phase::Open });
        Ok(token)
    }

    fn active(&self, token: SessionToken) -> Result<&Attachment<S>, Reject> {
        if self.faulted {
            return Err(Reject::Faulted);
        }
        let active = self.active.as_ref().ok_or(Reject::Detached)?;
        if active.token != token {
            return Err(Reject::Stale);
        }
        Ok(active)
    }

    pub fn queued(&self) -> (usize, usize) {
        (self.requests.len(), self.weight)
    }

    pub fn pending_actions(&self) -> usize {
        self.actions.len()
    }

    pub fn submit(&mut self, token: SessionToken, request: Request) -> Result<(), Refused> {
        let result = (|| {
            if self.active(token)?.phase != Phase::Open {
                return Err(Reject::Transition);
            }
            let weight = request.weight().ok_or(Reject::Invalid)?;
            let total = self.weight.checked_add(weight).ok_or(Reject::Busy)?;
            if self.requests.len() >= self.request_limit || total > self.weight_limit {
                return Err(Reject::Busy);
            }
            Ok((weight, total))
        })();
        let (weight, total) = match result {
            Ok(admitted) => admitted,
            Err(reason) => return Err(Refused { reason, request }),
        };
        self.weight = total;
        self.requests.push_back((request, weight));
        Ok(())
    }

    /// Normal lifecycle transition: drain what was accepted first and then
    /// cancel contacts. The out-of-band barrier cannot be refused by a full
    /// ordinary queue. New submissions stop immediately.
    pub fn begin_cancel(&mut self, token: SessionToken, after: AfterCancel) -> Result<(), Reject> {
        if self.active(token)?.phase != Phase::Open {
            return Err(Reject::Transition);
        }
        let active = self.active.as_mut().ok_or(Reject::Detached)?;
        active.phase = Phase::CancelPending(after);
        Ok(())
    }

    /// Emergency backpressure policy: explicitly discard only not-yet-run
    /// requests and report the loss. Previously returned actions still drain
    /// before the mandatory cancellation goes to the old session.
    pub fn abort_queue(&mut self, token: SessionToken, after: AfterCancel) -> Result<(usize, usize), Reject> {
        self.begin_cancel(token, after)?;
        let dropped = self.queued();
        self.requests.clear();
        self.weight = 0;
        Ok(dropped)
    }

    /// Run at most one core request, or one cancellation barrier. Never hold a
    /// UI handle during this call; the real host chooses its serialized owner.
    pub fn advance(&mut self, token: SessionToken) -> Result<Progress, Reject> {
        let phase = self.active(token)?.phase;
        if !self.actions.is_empty() {
            return Ok(Progress::ActionsPending);
        }
        if let Some((request, weight)) = self.requests.pop_front() {
            self.weight = self.weight.saturating_sub(weight);
            let active = self.active(token)?;
            self.actions = request.execute(active.session.as_ref()).into();
            return Ok(Progress::Executed);
        }
        match phase {
            Phase::Open => Ok(Progress::Idle),
            Phase::CancelPending(after) => {
                let active = self.active.as_mut().ok_or(Reject::Detached)?;
                self.actions = active.session.touch_cancel().into();
                active.phase = Phase::AwaitingQuiescence(after);
                Ok(Progress::Executed)
            }
            Phase::AwaitingQuiescence(_) => Ok(Progress::AwaitingQuiescence),
        }
    }

    /// Route a single old/current action under its exact attachment token.
    /// The host must not dispatch blocked actions to a different session.
    pub fn handle_one(&mut self, token: SessionToken, sink: &mut impl ActionSink<S>) -> Result<ActionStep, Reject> {
        let active = self.active(token)?;
        let Some(action) = self.actions.front() else { return Ok(ActionStep::Idle) };
        match sink.handle(&active.session, action, self.actions.len() == 1) {
            ActionResult::Applied => {
                self.actions.pop_front();
                Ok(ActionStep::Applied)
            }
            ActionResult::Refused => Ok(ActionStep::Refused),
            ActionResult::Uncertain => {
                self.faulted = true;
                Ok(ActionStep::Faulted)
            }
        }
    }

    /// Same event clock as admitted contact samples. Only call when due, and
    /// never invent a deadline or a fake completion for held touch input.
    pub fn deadline(&self, token: SessionToken) -> Result<Option<f64>, Reject> {
        let active = self.active(token)?;
        Ok(active.session.touch_deadline())
    }

    /// During the cancellation barrier, allow actual deferred core ticks on
    /// the old session. New ordinary input remains blocked.
    pub fn poll_cancel(&mut self, token: SessionToken, now_ms: f64) -> Result<Progress, Reject> {
        let active = self.active(token)?;
        if !matches!(active.phase, Phase::AwaitingQuiescence(_)) {
            return Err(Reject::Transition);
        }
        if !now_ms.is_finite() || now_ms < 0.0 {
            return Err(Reject::Invalid);
        }
        if !self.actions.is_empty() {
            return Ok(Progress::ActionsPending);
        }
        match active.session.touch_deadline() {
            Some(due) if !due.is_finite() || due < 0.0 => Err(Reject::Invalid),
            Some(due) if due <= now_ms => {
                self.actions = active.session.touch_tick(now_ms).into();
                Ok(Progress::Executed)
            }
            _ => Ok(Progress::AwaitingQuiescence),
        }
    }

    /// Finish only when the native host independently verifies cancellation
    /// quiescence, all old actions are handled, and no core deadline remains.
    /// An unavailable proof blocks the switch; this is intentionally stricter
    /// than interpreting an empty immediate result as completion.
    pub fn finish_cancel(&mut self, token: SessionToken) -> Result<Transition<S>, Reject> {
        let active = self.active(token)?;
        let Phase::AwaitingQuiescence(after) = active.phase else { return Err(Reject::Transition) };
        if !self.actions.is_empty()
            || !self.requests.is_empty()
            || active.session.touch_deadline().is_some()
            || !active.session.cancellation_quiescent()
        {
            return Err(Reject::Busy);
        }
        match after {
            AfterCancel::ResumeSameSession => {
                let token = self.next_token()?;
                let active = self.active.as_mut().ok_or(Reject::Detached)?;
                active.token = token;
                active.phase = Phase::Open;
                Ok(Transition::Resumed(token))
            }
            AfterCancel::Detach => {
                let active = self.active.take().ok_or(Reject::Detached)?;
                Ok(Transition::Detached(active.session))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input_bridge::{Lean, Pressure};
    use std::sync::{Mutex, MutexGuard};

    type Check<T = ()> = Result<T, String>;

    fn detail(error: impl std::fmt::Debug) -> String {
        format!("{error:?}")
    }

    #[track_caller]
    #[allow(clippy::expect_used, reason = "SessionPort callbacks cannot propagate poisoning and must fail the test")]
    fn locked<T>(fixture: &Mutex<T>) -> MutexGuard<'_, T> {
        fixture.lock().expect("dispatch fixture mutex poisoned")
    }

    // Harness commands are opaque values, not a substitute for Menrva's enum.
    #[derive(Default)]
    struct Harness {
        log: Mutex<Vec<(&'static str, u64)>>,
        verified: Mutex<bool>,
        due: Mutex<Option<f64>>,
        sample: Mutex<Option<CoreSample>>,
    }

    impl SessionPort for Harness {
        type Action = &'static str;
        fn set_pen_tilt_known(&self, known: bool) {
            locked(&self.log).push(("tilt", u64::from(known)));
        }
        fn touch_down(&self, id: u64, _: Kind, samples: Vec<CoreSample>) -> Vec<Self::Action> {
            locked(&self.log).push(("down", id));
            *locked(&self.sample) = samples.first().copied();
            vec!["first", "second"]
        }
        fn touch_move(&self, id: u64, _: Vec<CoreSample>) -> Vec<Self::Action> {
            locked(&self.log).push(("move", id));
            vec![]
        }
        fn touch_moves(&self, moves: Vec<CoreMove>) -> Vec<Self::Action> {
            locked(&self.log).push(("simultaneous", moves.len() as u64));
            vec![]
        }
        fn touch_up(&self, id: u64, samples: Vec<CoreSample>) -> Vec<Self::Action> {
            locked(&self.log).push(("up", id));
            *locked(&self.sample) = samples.first().copied();
            vec!["up-action"]
        }
        fn touch_cancel_one(&self, id: u64) -> Vec<Self::Action> {
            locked(&self.log).push(("cancel-one", id));
            vec![]
        }
        fn touch_cancel(&self) -> Vec<Self::Action> {
            locked(&self.log).push(("cancel-all", 0));
            *locked(&self.due) = Some(10.0);
            vec!["cancel-action"]
        }
        fn touch_pointers(&self, ids: Vec<u64>) -> Vec<Self::Action> {
            locked(&self.log).push(("reconcile", ids.len() as u64));
            vec![]
        }
        fn touch_tick(&self, _now_ms: f64) -> Vec<Self::Action> {
            locked(&self.log).push(("tick", 0));
            *locked(&self.due) = None;
            vec!["deferred"]
        }
        fn touch_deadline(&self) -> Option<f64> {
            *locked(&self.due)
        }
        fn cancellation_quiescent(&self) -> bool {
            *locked(&self.verified)
        }
    }

    struct Sink(Vec<&'static str>, ActionResult, Vec<bool>);
    impl ActionSink<Harness> for Sink {
        fn handle(&mut self, _session: &Arc<Harness>, action: &&'static str, last_in_batch: bool) -> ActionResult {
            if self.1 == ActionResult::Applied {
                self.0.push(*action);
                self.2.push(last_in_batch);
            }
            self.1
        }
    }

    fn sample() -> Sample {
        Sample {
            x: 12.0,
            y: 31.0,
            pressure: Pressure::Measured(0.3),
            lean: Some(Lean { tilt: 0.4, orientation: 0.7 }),
            roll: Some(0.1),
            time_ms: 7.0,
        }
    }

    fn down(id: u64) -> Request {
        Request::Contact(Command::Down { id, kind: Kind::Stylus, sample: sample(), tilt_known: true })
    }

    fn bridge() -> Check<(Dispatcher<Harness>, Arc<Harness>, SessionToken)> {
        let mut dispatcher = Dispatcher::new(4, 4).map_err(detail)?;
        let session = Arc::new(Harness::default());
        let token = dispatcher.attach(Arc::clone(&session)).map_err(detail)?;
        Ok((dispatcher, session, token))
    }

    #[test]
    fn exact_pen_sample_and_opaque_action_order() -> Check {
        let (mut d, session, token) = bridge()?;
        assert_eq!(d.submit(token, down(1)), Ok(()));
        assert_eq!(d.submit(token, Request::Contact(Command::Up { id: 1, sample: None })), Ok(()));
        assert_eq!(d.advance(token), Ok(Progress::Executed));
        assert_eq!(locked(&session.log).as_slice(), [("tilt", 1), ("down", 1)]);
        assert_eq!(*locked(&session.sample), Some(sample().into()));
        assert_eq!(d.advance(token), Ok(Progress::ActionsPending));
        let mut sink = Sink(vec![], ActionResult::Applied, vec![]);
        assert_eq!(d.handle_one(token, &mut sink), Ok(ActionStep::Applied));
        assert_eq!(d.advance(token), Ok(Progress::ActionsPending));
        assert_eq!(d.handle_one(token, &mut sink), Ok(ActionStep::Applied));
        assert_eq!(d.advance(token), Ok(Progress::Executed));
        assert_eq!(*locked(&session.sample), None);
        assert_eq!(d.handle_one(token, &mut sink), Ok(ActionStep::Applied));
        assert_eq!(sink.0, ["first", "second", "up-action"]);
        assert_eq!(sink.2, [false, true, true]);
        Ok(())
    }

    #[test]
    fn bounded_request_weight_preserves_refused_terminal_event() -> Check {
        let (mut d, _, token) = bridge()?;
        assert_eq!(
            d.submit(token, Request::Simultaneous(vec![(1, sample()), (2, sample()), (3, sample()), (4, sample())])),
            Ok(())
        );
        let up = Request::Contact(Command::Up { id: 1, sample: None });
        let Err(refused) = d.submit(token, up.clone()) else {
            return Err("full queue admitted a terminal event".into());
        };
        assert_eq!(refused, Refused { reason: Reject::Busy, request: up });
        assert_eq!(d.queued(), (1, 4));
        assert_eq!(d.advance(token), Ok(Progress::Executed));
        assert_eq!(d.submit(token, refused.request), Ok(()));
        assert_eq!(d.queued(), (1, 1));
        Ok(())
    }

    #[test]
    fn cancellation_barrier_waits_for_actions_and_actual_quiescence() -> Check {
        let (mut d, session, token) = bridge()?;
        assert_eq!(d.submit(token, down(1)), Ok(()));
        assert_eq!(d.begin_cancel(token, AfterCancel::Detach), Ok(()));
        assert!(matches!(d.submit(token, down(2)), Err(Refused { reason: Reject::Transition, .. })));
        assert_eq!(d.advance(token), Ok(Progress::Executed));
        let mut sink = Sink(vec![], ActionResult::Applied, vec![]);
        assert_eq!(d.handle_one(token, &mut sink), Ok(ActionStep::Applied));
        assert_eq!(d.handle_one(token, &mut sink), Ok(ActionStep::Applied));
        assert_eq!(d.advance(token), Ok(Progress::Executed));
        assert_eq!(locked(&session.log).last(), Some(&("cancel-all", 0)));
        assert_eq!(d.poll_cancel(token, 10.0), Ok(Progress::ActionsPending));
        assert!(matches!(d.finish_cancel(token), Err(Reject::Busy)));
        assert_eq!(d.handle_one(token, &mut sink), Ok(ActionStep::Applied));
        assert_eq!(d.poll_cancel(token, 9.0), Ok(Progress::AwaitingQuiescence));
        assert_eq!(d.poll_cancel(token, 10.0), Ok(Progress::Executed));
        assert!(matches!(d.finish_cancel(token), Err(Reject::Busy)));
        assert_eq!(d.handle_one(token, &mut sink), Ok(ActionStep::Applied));
        assert!(matches!(d.finish_cancel(token), Err(Reject::Busy)));
        *locked(&session.verified) = true;
        let Transition::Detached(old) = d.finish_cancel(token).map_err(detail)? else {
            return Err("expected detach".into());
        };
        assert!(Arc::ptr_eq(&old, &session));
        assert_eq!(sink.0, ["first", "second", "cancel-action", "deferred"]);
        let next = d.attach(Arc::new(Harness::default())).map_err(detail)?;
        assert_ne!(token, next);
        assert_eq!(d.advance(token), Err(Reject::Stale));
        Ok(())
    }

    #[test]
    fn full_queue_cannot_block_out_of_band_cancellation() -> Check {
        let (mut d, session, token) = bridge()?;
        for id in 1..=4 {
            assert_eq!(d.submit(token, down(id)), Ok(()));
        }
        assert_eq!(d.abort_queue(token, AfterCancel::ResumeSameSession), Ok((4, 4)));
        assert_eq!(d.advance(token), Ok(Progress::Executed));
        assert_eq!(locked(&session.log).as_slice(), [("cancel-all", 0)]);
        let mut sink = Sink(vec![], ActionResult::Applied, vec![]);
        assert_eq!(d.handle_one(token, &mut sink), Ok(ActionStep::Applied));
        assert_eq!(d.poll_cancel(token, 10.0), Ok(Progress::Executed));
        assert_eq!(d.handle_one(token, &mut sink), Ok(ActionStep::Applied));
        *locked(&session.verified) = true;
        let Transition::Resumed(next) = d.finish_cancel(token).map_err(detail)? else {
            return Err("expected resume".into());
        };
        assert_ne!(next, token);
        assert_eq!(d.advance(token), Err(Reject::Stale));
        assert_eq!(d.advance(next), Ok(Progress::Idle));
        Ok(())
    }

    #[test]
    fn refused_actions_stay_queued_and_uncertain_never_auto_retry() -> Check {
        let (mut d, _, token) = bridge()?;
        assert_eq!(d.submit(token, down(1)), Ok(()));
        assert_eq!(d.advance(token), Ok(Progress::Executed));
        let mut sink = Sink(vec![], ActionResult::Refused, vec![]);
        assert_eq!(d.handle_one(token, &mut sink), Ok(ActionStep::Refused));
        assert_eq!(d.pending_actions(), 2);
        sink.1 = ActionResult::Applied;
        assert_eq!(d.handle_one(token, &mut sink), Ok(ActionStep::Applied));
        assert_eq!(sink.0, ["first"]);
        sink.1 = ActionResult::Uncertain;
        assert_eq!(d.handle_one(token, &mut sink), Ok(ActionStep::Faulted));
        assert_eq!(d.pending_actions(), 1);
        assert_eq!(d.handle_one(token, &mut sink), Err(Reject::Faulted));
        assert_eq!(d.advance(token), Err(Reject::Faulted));
        Ok(())
    }

    #[test]
    fn foreign_tokens_and_invalid_group_requests_do_not_touch_session() -> Check {
        let (mut a, session, token) = bridge()?;
        let (_, _, foreign) = bridge()?;
        assert!(matches!(a.submit(foreign, down(1)), Err(Refused { reason: Reject::Stale, .. })));
        for bad in [
            Request::Simultaneous(vec![(1, sample()), (1, sample())]),
            Request::Reconcile(vec![1, 1]),
            Request::Tick(f64::NAN),
        ] {
            assert!(matches!(a.submit(token, bad), Err(Refused { reason: Reject::Invalid, .. })));
        }
        assert_eq!(a.advance(token), Ok(Progress::Idle));
        assert!(locked(&session.log).is_empty());
        Ok(())
    }
}
