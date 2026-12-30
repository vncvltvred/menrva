//! Ordered dispatch and lifecycle for admitted input. Native CanvasSession and
//! GPUI UI implementations are intentionally supplied by a later host adapter.

use std::{
    collections::VecDeque,
    num::NonZeroU64,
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

/// The native owner supplies its actual non-reused frame number, not a
/// scheduler pass, an arbitrary input batch, or a synthesized timestamp.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameStamp {
    token: SessionToken,
    number: NonZeroU64,
    input_count: usize,
}
impl FrameStamp {
    pub fn token(self) -> SessionToken {
        self.token
    }
    pub fn number(self) -> NonZeroU64 {
        self.number
    }
    /// Exact original core input count (one for a real cancel or due tick).
    /// The document owner may precheck sequence advancement before execution.
    pub fn input_count(self) -> usize {
        self.input_count
    }
}

/// Identifies one actual cancellation or due tick on the retiring attachment.
/// This sequence belongs to retirement alone. It cannot authorize a live
/// preview, stand in for a native input frame or advance the source clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RetirementStamp {
    token: SessionToken,
    tick: Option<NonZeroU64>,
}

impl RetirementStamp {
    pub fn token(self) -> SessionToken {
        self.token
    }

    /// None for the mandatory cancel, Some for each subsequent terminal tick.
    pub fn tick(self) -> Option<NonZeroU64> {
        self.tick
    }
}

/// Atomic refusal: every original request remains in caller custody.
#[derive(Clone, Debug, PartialEq)]
pub struct FrameRefused {
    pub reason: Reject,
    pub number: NonZeroU64,
    pub requests: Vec<Request>,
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
    /// Legacy batch boundary is one core call, not necessarily one host
    /// frame. A real frame-level coalescing policy uses FrameSink; it must
    /// not infer the host frame boundary from this per-action flag.
    fn handle(&mut self, session: &Arc<S>, action: &S::Action, last_in_batch: bool) -> ActionResult;
}

/// Synchronous receipt for a whole action slice, including all host effects.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BatchResult {
    Complete { handled: usize },
    Refused { at: usize },
    Uncertain { processed_prefix: usize, at: usize },
}

pub use BatchResult as FrameResult;
pub use BatchStep as FrameStep;

pub trait FrameSink<S: SessionPort> {
    /// The one original action batch is borrowed without cloning. Completion
    /// includes the actual host frame's final coalesced feedback. Refusal
    /// means no action effect. Uncertain retains original custody and faults.
    /// Return the stamp carried by the actual receipt. A matching action
    /// count alone cannot settle a different frame or attachment.
    fn handle_frame(&mut self, session: &Arc<S>, stamp: FrameStamp, actions: &[S::Action])
    -> (FrameStamp, FrameResult);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BatchStep {
    Complete { handled: usize },
    Refused { at: usize },
    Faulted { processed_prefix: Option<usize>, at: Option<usize> },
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
/// Legacy input runs one core call at a time. An explicitly sealed native
/// frame is the only opt-in exception: all of its input calls produce one
/// original frame action batch, matching the desktop's frame aggregation.
/// Core-owned action batches may vary in size; the core is responsible for
/// those allocations, and this bridge retains one queue, never duplicates
/// an action or silently drops a suffix.
pub struct Dispatcher<S: SessionPort> {
    owner: u64,
    generation: u64,
    active: Option<Attachment<S>>,
    requests: VecDeque<(Request, usize, Option<FrameStamp>)>,
    request_limit: usize,
    weight: usize,
    weight_limit: usize,
    actions: VecDeque<S::Action>,
    framed: bool,
    last_frame: Option<NonZeroU64>,
    pending_frame: Option<FrameStamp>,
    // Set only in AwaitingQuiescence. Any remaining actions then belong
    // exclusively to this terminal batch, even across a no-effect refusal.
    retirement: Option<RetirementStamp>,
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
            framed: false,
            last_frame: None,
            pending_frame: None,
            retirement: None,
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
            if self.framed {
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
        self.requests.push_back((request, weight, None));
        Ok(())
    }

    /// Opt into explicit native frames only at a settled queue boundary.
    /// The caller supplies the original complete native frame inputs. A
    /// refusal returns every request, never admits a partial frame or splits
    /// it at an arbitrary scheduler limit. No second request queue exists.
    pub fn submit_frame(
        &mut self,
        token: SessionToken,
        number: NonZeroU64,
        requests: Vec<Request>,
    ) -> Result<FrameStamp, FrameRefused> {
        let result = (|| {
            if self.active(token)?.phase != Phase::Open {
                return Err(Reject::Transition);
            }
            if !self.framed && (!self.requests.is_empty() || !self.actions.is_empty()) {
                return Err(Reject::Busy);
            }
            if self.last_frame.is_some_and(|last| number <= last) {
                return Err(Reject::Stale);
            }
            if requests.is_empty() {
                return Err(Reject::Invalid);
            }
            let count = self.requests.len().checked_add(requests.len()).ok_or(Reject::Busy)?;
            if count > self.request_limit {
                return Err(Reject::Busy);
            }
            let mut total = self.weight;
            let mut weights = Vec::with_capacity(requests.len());
            for request in &requests {
                let weight = request.weight().ok_or(Reject::Invalid)?;
                total = total.checked_add(weight).ok_or(Reject::Busy)?;
                if total > self.weight_limit {
                    return Err(Reject::Busy);
                }
                weights.push(weight);
            }
            Ok((total, weights))
        })();
        let (total, weights) = match result {
            Ok(total) => total,
            Err(reason) => return Err(FrameRefused { reason, number, requests }),
        };
        let stamp = FrameStamp { token, number, input_count: requests.len() };
        // Transfer original requests with their prevalidated weights.
        // Only bounded scalar metadata was allocated for preflight.
        for (request, weight) in requests.into_iter().zip(weights) {
            self.requests.push_back((request, weight, Some(stamp)));
        }
        self.weight = total;
        self.framed = true;
        self.last_frame = Some(number);
        Ok(stamp)
    }

    /// Exact sealed frame at the input head, not a frame already in action
    /// custody. The worker must route that head through advance_frame.
    pub fn next_frame(&self, token: SessionToken) -> Result<Option<FrameStamp>, Reject> {
        self.active(token)?;
        Ok(self.requests.front().and_then(|(_, _, stamp)| *stamp))
    }

    /// Exact returned frame still in action custody, if any.
    pub fn pending_frame(&self, token: SessionToken) -> Result<Option<FrameStamp>, Reject> {
        self.active(token)?;
        Ok(self.pending_frame)
    }

    pub fn framed(&self, token: SessionToken) -> Result<bool, Reject> {
        self.active(token)?;
        Ok(self.framed)
    }

    /// Execute the complete, explicitly tagged native frame in order. No
    /// next frame/core input is allowed until its original action slice is
    /// terminal. Empty returned actions need no host action receipt.
    pub fn advance_frame(&mut self, stamp: FrameStamp) -> Result<Progress, Reject> {
        let active = self.active(stamp.token)?;
        if !self.framed || matches!(active.phase, Phase::AwaitingQuiescence(_)) {
            return Err(Reject::Transition);
        }
        if !self.actions.is_empty() {
            return if self.pending_frame == Some(stamp)
                || self.requests.front().and_then(|(_, _, tag)| *tag) == Some(stamp)
            {
                Ok(Progress::ActionsPending)
            } else {
                Err(Reject::Stale)
            };
        }
        if self.requests.front().and_then(|(_, _, tag)| *tag) != Some(stamp) {
            return Err(Reject::Stale);
        }
        let session = Arc::clone(&active.session);
        // If a core call unwinds, no caller may replay the partially
        // executed frame. Keep already returned original actions.
        self.faulted = true;
        self.pending_frame = Some(stamp);
        let mut executed = 0;
        while self.requests.front().and_then(|(_, _, tag)| *tag) == Some(stamp) {
            let Some((request, weight, _)) = self.requests.pop_front() else {
                return Err(Reject::Faulted);
            };
            self.weight = self.weight.saturating_sub(weight);
            self.actions.extend(request.execute(session.as_ref()));
            executed += 1;
        }
        if executed != stamp.input_count {
            return Err(Reject::Faulted);
        }
        self.pending_frame = (!self.actions.is_empty()).then_some(stamp);
        self.faulted = false;
        Ok(Progress::Executed)
    }

    /// The existing host receives the whole original frame once. No
    /// per-action Applied can retire a staged preview from this queue.
    /// Invalid/uncertain receipts retain the complete original batch and
    /// permanently fault the bridge; a refusal is explicitly no effect.
    pub fn handle_frame(&mut self, stamp: FrameStamp, sink: &mut impl FrameSink<S>) -> Result<FrameStep, Reject> {
        let active = self.active(stamp.token)?;
        if self.pending_frame != Some(stamp) {
            return Err(Reject::Stale);
        }
        let session = Arc::clone(&active.session);
        self.faulted = true;
        let receipt = sink.handle_frame(&session, stamp, self.actions.make_contiguous());
        Ok(self.settle_batch(stamp, receipt))
    }

    fn settle_batch<T: Eq>(&mut self, expected: T, (stamp, result): (T, BatchResult)) -> BatchStep {
        if stamp != expected {
            return BatchStep::Faulted { processed_prefix: None, at: None };
        }
        let count = self.actions.len();
        match result {
            BatchResult::Complete { handled } if handled == count => {
                self.actions.clear();
                self.pending_frame = None;
                self.faulted = false;
                BatchStep::Complete { handled }
            }
            BatchResult::Refused { at } if at <= count => {
                self.faulted = false;
                BatchStep::Refused { at }
            }
            BatchResult::Uncertain { processed_prefix, at } if processed_prefix <= at && at <= count => {
                BatchStep::Faulted { processed_prefix: Some(processed_prefix), at: Some(at) }
            }
            _ => BatchStep::Faulted { processed_prefix: None, at: None },
        }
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
        if self.framed {
            return Err(Reject::Transition);
        }
        if !self.actions.is_empty() {
            return Ok(Progress::ActionsPending);
        }
        if let Some((request, weight, _)) = self.requests.pop_front() {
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
        if self.pending_frame.is_some() || self.retirement.is_some() {
            return Err(Reject::Transition);
        }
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

    /// The real host seals a native cancellation frame after accepted input
    /// frames have drained. This is not an invented cancellation or timer.
    pub fn advance_cancel_frame(&mut self, token: SessionToken, number: NonZeroU64) -> Result<Progress, Reject> {
        let active = self.active(token)?;
        let Phase::CancelPending(after) = active.phase else {
            return Err(Reject::Transition);
        };
        if !self.actions.is_empty() {
            return Ok(Progress::ActionsPending);
        }
        if !self.requests.is_empty() {
            return Err(Reject::Busy);
        }
        if self.last_frame.is_some_and(|last| number <= last) {
            return Err(Reject::Stale);
        }
        let session = Arc::clone(&active.session);
        let stamp = FrameStamp { token, number, input_count: 1 };
        self.framed = true;
        self.last_frame = Some(number);
        self.faulted = true;
        self.pending_frame = Some(stamp);
        self.actions = session.touch_cancel().into();
        self.pending_frame = (!self.actions.is_empty()).then_some(stamp);
        let active = self.active.as_mut().ok_or(Reject::Detached)?;
        active.phase = Phase::AwaitingQuiescence(after);
        self.faulted = false;
        Ok(Progress::Executed)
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
        if self.framed || !matches!(active.phase, Phase::AwaitingQuiescence(_)) {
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

    /// A real deferred cancellation tick belongs to the native scheduler's
    /// exact next frame. A not-yet-due tick creates no frame or receipt.
    pub fn poll_cancel_frame(
        &mut self,
        token: SessionToken,
        now_ms: f64,
        number: NonZeroU64,
    ) -> Result<Progress, Reject> {
        let active = self.active(token)?;
        if !self.framed || self.retirement.is_some() || !matches!(active.phase, Phase::AwaitingQuiescence(_)) {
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
                if self.last_frame.is_some_and(|last| number <= last) {
                    return Err(Reject::Stale);
                }
                let session = Arc::clone(&active.session);
                let stamp = FrameStamp { token, number, input_count: 1 };
                self.last_frame = Some(number);
                self.faulted = true;
                self.pending_frame = Some(stamp);
                self.actions = session.touch_tick(now_ms).into();
                self.pending_frame = (!self.actions.is_empty()).then_some(stamp);
                self.faulted = false;
                Ok(Progress::Executed)
            }
            _ => Ok(Progress::AwaitingQuiescence),
        }
    }

    /// Retire framed input when no more source frames are available. After
    /// begin_cancel, finish all admitted frames first. Each call runs at most
    /// one real cancel or due tick using the original input clock. Once this
    /// path runs, cancellation cannot switch back to native frames.
    pub fn advance_retirement(&mut self, token: SessionToken, now_ms: f64) -> Result<Progress, Reject> {
        let active = self.active(token)?;
        if !self.framed || active.phase == Phase::Open {
            return Err(Reject::Transition);
        }
        if !now_ms.is_finite() || now_ms < 0.0 {
            return Err(Reject::Invalid);
        }
        if !self.actions.is_empty() {
            return Ok(Progress::ActionsPending);
        }
        if !self.requests.is_empty() {
            return Err(Reject::Busy);
        }
        let (after, tick) = match active.phase {
            Phase::Open => return Err(Reject::Transition),
            Phase::CancelPending(after) => (after, None),
            Phase::AwaitingQuiescence(after) => {
                match active.session.touch_deadline() {
                    Some(due) if !due.is_finite() || due < 0.0 => return Err(Reject::Invalid),
                    Some(due) if due <= now_ms => {}
                    _ => return Ok(Progress::AwaitingQuiescence),
                }
                let next = match self.retirement.and_then(RetirementStamp::tick) {
                    None => NonZeroU64::MIN,
                    Some(last) => last.checked_add(1).ok_or(Reject::Exhausted)?,
                };
                (after, Some(next))
            }
        };
        let session = Arc::clone(&active.session);
        self.faulted = true;
        self.retirement = Some(RetirementStamp { token, tick });
        self.actions = if tick.is_some() { session.touch_tick(now_ms) } else { session.touch_cancel() }.into();
        self.active.as_mut().ok_or(Reject::Detached)?.phase = Phase::AwaitingQuiescence(after);
        self.faulted = false;
        Ok(Progress::Executed)
    }

    pub fn pending_retirement(&self, token: SessionToken) -> Result<Option<RetirementStamp>, Reject> {
        self.active(token)?;
        Ok(self.retirement.filter(|_| !self.actions.is_empty()))
    }

    /// Borrow all originals from one terminal operation. Only retry a
    /// no-effect refusal. A mismatched receipt preserves custody and faults.
    pub fn handle_retirement(
        &mut self,
        stamp: RetirementStamp,
        sink: impl FnOnce(&Arc<S>, RetirementStamp, &[S::Action]) -> (RetirementStamp, BatchResult),
    ) -> Result<BatchStep, Reject> {
        let active = self.active(stamp.token)?;
        if self.retirement != Some(stamp) || self.actions.is_empty() {
            return Err(Reject::Stale);
        }
        let session = Arc::clone(&active.session);
        self.faulted = true;
        let receipt = sink(&session, stamp, self.actions.make_contiguous());
        Ok(self.settle_batch(stamp, receipt))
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
                self.framed = false;
                self.retirement = None;
                let active = self.active.as_mut().ok_or(Reject::Detached)?;
                active.token = token;
                active.phase = Phase::Open;
                Ok(Transition::Resumed(token))
            }
            AfterCancel::Detach => {
                let active = self.active.take().ok_or(Reject::Detached)?;
                self.framed = false;
                self.retirement = None;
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

    struct FrameHarness {
        seen: Vec<(FrameStamp, Vec<&'static str>)>,
        result: FrameResult,
    }
    impl FrameSink<Harness> for FrameHarness {
        fn handle_frame(
            &mut self,
            _: &Arc<Harness>,
            stamp: FrameStamp,
            actions: &[&'static str],
        ) -> (FrameStamp, FrameResult) {
            self.seen.push((stamp, actions.to_vec()));
            (stamp, self.result)
        }
    }
    fn number(n: u64) -> Check<NonZeroU64> {
        NonZeroU64::new(n).ok_or_else(|| "invalid fixture frame".into())
    }

    #[test]
    fn sealed_frame_preserves_original_multiple_core_call_action_order_and_atomic_retry() -> Check {
        let (mut d, session, token) = bridge()?;
        let up = Request::Contact(Command::Up { id: 1, sample: None });
        let frame = d.submit_frame(token, number(10)?, vec![down(1), up]).map_err(detail)?;
        assert_eq!(d.queued(), (2, 2));
        assert_eq!(frame.input_count(), 2);
        assert_eq!(d.next_frame(token), Ok(Some(frame)));
        assert!(d.framed(token).map_err(detail)?);
        assert!(locked(&session.log).is_empty());
        let refused = d.submit(token, down(2)).err().ok_or_else(|| "expected refusal".to_owned())?;
        assert_eq!(refused.reason, Reject::Transition);
        assert_eq!(d.advance(token), Err(Reject::Transition));
        assert_eq!(d.advance_frame(frame), Ok(Progress::Executed));
        assert_eq!(locked(&session.log).as_slice(), [("tilt", 1), ("down", 1), ("up", 1)]);
        assert_eq!(d.pending_actions(), 3);
        assert_eq!(d.pending_frame(token), Ok(Some(frame)));
        let stale = FrameStamp { token, number: number(9)?, input_count: 2 };
        assert_eq!(d.advance_frame(stale), Err(Reject::Stale));
        let mut single = Sink(vec![], ActionResult::Applied, vec![]);
        assert_eq!(d.handle_one(token, &mut single), Err(Reject::Transition));
        let mut sink = FrameHarness { seen: vec![], result: FrameResult::Refused { at: 1 } };
        assert_eq!(d.handle_frame(frame, &mut sink), Ok(FrameStep::Refused { at: 1 }));
        assert_eq!(d.pending_actions(), 3);
        assert_eq!(d.advance_frame(frame), Ok(Progress::ActionsPending));
        sink.result = FrameResult::Complete { handled: 3 };
        assert_eq!(d.handle_frame(frame, &mut sink), Ok(FrameStep::Complete { handled: 3 }));
        assert_eq!(
            sink.seen,
            [(frame, vec!["first", "second", "up-action"]), (frame, vec!["first", "second", "up-action"])]
        );
        assert_eq!(d.pending_actions(), 0);
        assert_eq!(d.pending_frame(token), Ok(None));
        assert_eq!(d.handle_frame(frame, &mut sink), Err(Reject::Stale));
        assert_eq!(d.advance_frame(frame), Err(Reject::Stale));
        Ok(())
    }

    #[test]
    fn frame_admission_is_all_or_original_custody_and_never_mixes_legacy_input() -> Check {
        let (mut d, session, token) = bridge()?;
        d.submit(token, down(1)).map_err(detail)?;
        let attempt = vec![down(2)];
        assert_eq!(
            d.submit_frame(token, number(1)?, attempt.clone()).err().ok_or_else(|| "expected refusal".to_owned())?,
            FrameRefused { reason: Reject::Busy, number: number(1)?, requests: attempt }
        );
        assert_eq!(d.queued(), (1, 1));
        d.advance(token).map_err(detail)?;
        let mut one = Sink(vec![], ActionResult::Applied, vec![]);
        d.handle_one(token, &mut one).map_err(detail)?;
        d.handle_one(token, &mut one).map_err(detail)?;
        let bad = vec![down(2), Request::Reconcile(vec![3, 3])];
        assert_eq!(
            d.submit_frame(token, number(1)?, bad.clone()).err().ok_or_else(|| "expected refusal".to_owned())?,
            FrameRefused { reason: Reject::Invalid, number: number(1)?, requests: bad }
        );
        let huge =
            vec![down(2), Request::Simultaneous(vec![(1, sample()), (2, sample()), (3, sample()), (4, sample())])];
        assert_eq!(
            d.submit_frame(token, number(1)?, huge.clone()).err().ok_or_else(|| "expected refusal".to_owned())?,
            FrameRefused { reason: Reject::Busy, number: number(1)?, requests: huge }
        );
        assert!(!d.framed(token).map_err(detail)?);
        assert_eq!(d.queued(), (0, 0));
        let empty = d
            .submit_frame(token, number(1)?, vec![Request::Contact(Command::Move { id: 1, sample: sample() })])
            .map_err(detail)?;
        assert_eq!(d.advance_frame(empty), Ok(Progress::Executed));
        assert_eq!(d.pending_frame(token), Ok(None));
        assert_eq!(d.pending_actions(), 0);
        let duplicate = vec![down(2)];
        assert_eq!(
            d.submit_frame(token, number(1)?, duplicate.clone()).err().ok_or_else(|| "expected refusal".to_owned())?,
            FrameRefused { reason: Reject::Stale, number: number(1)?, requests: duplicate }
        );
        assert_eq!(locked(&session.log).as_slice(), [("tilt", 1), ("down", 1), ("move", 1)]);
        Ok(())
    }

    #[test]
    fn malformed_or_uncertain_frame_receipt_retains_original_and_faults() -> Check {
        for (result, expected) in [
            (FrameResult::Complete { handled: 1 }, FrameStep::Faulted { processed_prefix: None, at: None }),
            (
                FrameResult::Uncertain { processed_prefix: 1, at: 1 },
                FrameStep::Faulted { processed_prefix: Some(1), at: Some(1) },
            ),
        ] {
            let (mut d, _, token) = bridge()?;
            let frame = d.submit_frame(token, number(1)?, vec![down(1)]).map_err(detail)?;
            d.advance_frame(frame).map_err(detail)?;
            let mut sink = FrameHarness { seen: vec![], result };
            assert_eq!(d.handle_frame(frame, &mut sink), Ok(expected));
            assert_eq!(d.pending_actions(), 2);
            assert_eq!(sink.seen, [(frame, vec!["first", "second"])]);
            assert_eq!(d.handle_frame(frame, &mut sink), Err(Reject::Faulted));
            assert_eq!(d.advance_frame(frame), Err(Reject::Faulted));
        }
        Ok(())
    }

    #[test]
    fn real_cancel_and_due_tick_have_explicit_frames_and_no_fake_tick_boundary() -> Check {
        let (mut d, session, token) = bridge()?;
        let input = d.submit_frame(token, number(1)?, vec![down(1)]).map_err(detail)?;
        d.begin_cancel(token, AfterCancel::ResumeSameSession).map_err(detail)?;
        assert_eq!(d.advance_cancel_frame(token, number(2)?), Err(Reject::Busy));
        assert_eq!(d.advance_frame(input), Ok(Progress::Executed));
        let mut sink = FrameHarness { seen: vec![], result: FrameResult::Complete { handled: 2 } };
        d.handle_frame(input, &mut sink).map_err(detail)?;
        assert_eq!(d.advance(token), Err(Reject::Transition));
        assert_eq!(d.advance_cancel_frame(token, number(2)?), Ok(Progress::Executed));
        let cancel = d.pending_frame(token).map_err(detail)?.ok_or_else(|| "expected pending frame".to_owned())?;
        assert_eq!(cancel.number(), number(2)?);
        assert_eq!(d.poll_cancel_frame(token, 10.0, number(3)?), Ok(Progress::ActionsPending));
        assert!(matches!(d.finish_cancel(token), Err(Reject::Busy)));
        sink.result = FrameResult::Complete { handled: 1 };
        d.handle_frame(cancel, &mut sink).map_err(detail)?;
        assert_eq!(d.poll_cancel(token, 10.0), Err(Reject::Transition));
        assert_eq!(d.poll_cancel_frame(token, 9.0, number(3)?), Ok(Progress::AwaitingQuiescence));
        assert_eq!(d.poll_cancel_frame(token, 10.0, number(3)?), Ok(Progress::Executed));
        let tick = d.pending_frame(token).map_err(detail)?.ok_or_else(|| "expected pending frame".to_owned())?;
        assert_eq!(tick.number(), number(3)?);
        d.handle_frame(tick, &mut sink).map_err(detail)?;
        assert!(matches!(d.finish_cancel(token), Err(Reject::Busy)));
        *locked(&session.verified) = true;
        let Transition::Resumed(next) = d.finish_cancel(token).map_err(detail)? else {
            return Err("expected resume".into());
        };
        assert!(!d.framed(next).map_err(detail)?);
        assert!(matches!(
            d.submit_frame(next, number(3)?, vec![down(1)]),
            Err(FrameRefused { reason: Reject::Stale, .. })
        ));
        assert_eq!(
            sink.seen,
            [(input, vec!["first", "second"]), (cancel, vec!["cancel-action"]), (tick, vec!["deferred"]),]
        );
        Ok(())
    }

    #[test]
    fn out_of_band_abort_preserves_returned_frame_and_retires_only_unrun_inputs() -> Check {
        let (mut d, _, token) = bridge()?;
        let first = d.submit_frame(token, number(1)?, vec![down(1)]).map_err(detail)?;
        d.advance_frame(first).map_err(detail)?;
        let _later = d.submit_frame(token, number(2)?, vec![down(2), down(3)]).map_err(detail)?;
        assert_eq!(d.abort_queue(token, AfterCancel::Detach), Ok((2, 2)));
        assert_eq!(d.pending_actions(), 2);
        assert_eq!(d.pending_frame(token), Ok(Some(first)));
        assert_eq!(d.advance_cancel_frame(token, number(3)?), Ok(Progress::ActionsPending));
        let mut sink = FrameHarness { seen: vec![], result: FrameResult::Complete { handled: 2 } };
        d.handle_frame(first, &mut sink).map_err(detail)?;
        assert_eq!(d.advance_cancel_frame(token, number(2)?), Err(Reject::Stale));
        assert_eq!(d.advance_cancel_frame(token, number(3)?), Ok(Progress::Executed));
        Ok(())
    }

    #[test]
    fn same_count_feedback_from_another_dispatcher_does_not_settle_this_frame() -> Check {
        struct Previous(FrameStamp);
        impl FrameSink<Harness> for Previous {
            fn handle_frame(
                &mut self,
                _: &Arc<Harness>,
                _: FrameStamp,
                _: &[&'static str],
            ) -> (FrameStamp, FrameResult) {
                (self.0, FrameResult::Complete { handled: 2 })
            }
        }
        let (mut other, _, foreign) = bridge()?;
        let old = other.submit_frame(foreign, number(5)?, vec![down(1)]).map_err(detail)?;
        let (mut d, _, token) = bridge()?;
        let actual = d.submit_frame(token, number(5)?, vec![down(1)]).map_err(detail)?;
        assert_eq!(d.advance_frame(actual), Ok(Progress::Executed));
        assert_eq!(
            d.handle_frame(actual, &mut Previous(old)),
            Ok(FrameStep::Faulted { processed_prefix: None, at: None })
        );
        assert_eq!(d.pending_actions(), 2);
        assert_eq!(d.handle_frame(actual, &mut Previous(actual)), Err(Reject::Faulted));
        Ok(())
    }

    #[test]
    fn framed_retirement_needs_no_later_input_number_and_keeps_each_action_batch() -> Check {
        let (mut d, session, token) = bridge()?;
        assert_eq!(d.advance_retirement(token, 0.), Err(Reject::Transition));
        let frame = d.submit_frame(token, NonZeroU64::MAX, vec![down(1)]).map_err(detail)?;
        assert_eq!(d.advance_retirement(token, 0.), Err(Reject::Transition));
        d.begin_cancel(token, AfterCancel::ResumeSameSession).map_err(detail)?;
        assert_eq!(d.advance_retirement(token, 0.), Err(Reject::Busy));
        assert_eq!(d.advance_frame(frame), Ok(Progress::Executed));
        assert_eq!(d.advance_retirement(token, 0.), Ok(Progress::ActionsPending));
        assert_eq!(d.pending_retirement(token), Ok(None));
        let mut sink = FrameHarness { seen: vec![], result: FrameResult::Complete { handled: 2 } };
        assert_eq!(d.handle_frame(frame, &mut sink), Ok(FrameStep::Complete { handled: 2 }));
        assert_eq!(d.advance_cancel_frame(token, NonZeroU64::MAX), Err(Reject::Stale));
        assert_eq!(d.advance_retirement(token, 1.), Ok(Progress::Executed));
        let cancel = d.pending_retirement(token).map_err(detail)?.ok_or("missing cancel")?;
        assert_eq!((cancel.token(), cancel.tick()), (token, None));
        assert_eq!(d.pending_frame(token), Ok(None));
        assert_eq!(d.handle_frame(frame, &mut sink), Err(Reject::Stale));
        let mut one = Sink(vec![], ActionResult::Applied, vec![]);
        assert_eq!(d.handle_one(token, &mut one), Err(Reject::Transition));
        assert_eq!(
            d.handle_retirement(cancel, |s, stamp, actions| {
                assert!(Arc::ptr_eq(s, &session));
                assert_eq!(actions, ["cancel-action"]);
                (stamp, BatchResult::Refused { at: 0 })
            }),
            Ok(BatchStep::Refused { at: 0 })
        );
        assert_eq!(d.advance_retirement(token, 10.), Ok(Progress::ActionsPending));
        assert_eq!(d.pending_retirement(token), Ok(Some(cancel)));
        assert!(matches!(d.finish_cancel(token), Err(Reject::Busy)));
        assert_eq!(
            d.handle_retirement(cancel, |_, stamp, actions| {
                assert_eq!(actions, ["cancel-action"]);
                (stamp, BatchResult::Complete { handled: 1 })
            }),
            Ok(BatchStep::Complete { handled: 1 })
        );
        assert_eq!(d.poll_cancel_frame(token, 10., NonZeroU64::MAX), Err(Reject::Transition));
        assert_eq!(d.advance_retirement(token, f64::NAN), Err(Reject::Invalid));
        assert_eq!(d.advance_retirement(token, 9.), Ok(Progress::AwaitingQuiescence));
        assert_eq!(d.pending_retirement(token), Ok(None));
        assert_eq!(d.advance_retirement(token, 10.), Ok(Progress::Executed));
        let tick = d.pending_retirement(token).map_err(detail)?.ok_or("missing tick")?;
        assert_eq!((tick.token(), tick.tick()), (token, Some(NonZeroU64::MIN)));
        assert_eq!(d.handle_retirement(cancel, |_, _, _| panic!("stale cancel")), Err(Reject::Stale));
        assert_eq!(
            d.handle_retirement(tick, |_, stamp, actions| {
                assert_eq!(actions, ["deferred"]);
                (stamp, BatchResult::Complete { handled: 1 })
            }),
            Ok(BatchStep::Complete { handled: 1 })
        );
        assert_eq!(d.advance_retirement(token, 11.), Ok(Progress::AwaitingQuiescence));
        assert!(matches!(d.finish_cancel(token), Err(Reject::Busy)));
        *locked(&session.verified) = true;
        let Transition::Resumed(next) = d.finish_cancel(token).map_err(detail)? else {
            return Err("expected resume".into());
        };
        assert_eq!(d.pending_retirement(token), Err(Reject::Stale));
        assert_eq!(d.pending_retirement(next), Ok(None));
        assert_eq!(d.handle_one(next, &mut one), Ok(ActionStep::Idle));
        assert_eq!(locked(&session.log).as_slice(), [("tilt", 1), ("down", 1), ("cancel-all", 0), ("tick", 0)]);
        Ok(())
    }

    #[test]
    fn loss_of_frames_after_a_real_cancel_only_runs_due_ticks() -> Check {
        let (mut d, session, token) = bridge()?;
        d.begin_cancel(token, AfterCancel::Detach).map_err(detail)?;
        assert_eq!(d.advance_retirement(token, 1.), Err(Reject::Transition));
        assert_eq!(d.advance_cancel_frame(token, number(8)?), Ok(Progress::Executed));
        let cancel = d.pending_frame(token).map_err(detail)?.ok_or("missing cancel frame")?;
        let mut sink = FrameHarness { seen: vec![], result: FrameResult::Complete { handled: 1 } };
        assert_eq!(d.handle_frame(cancel, &mut sink), Ok(FrameStep::Complete { handled: 1 }));
        *locked(&session.due) = Some(f64::INFINITY);
        assert_eq!(d.advance_retirement(token, 99.), Err(Reject::Invalid));
        for n in [1, 2] {
            *locked(&session.due) = Some(100.);
            assert_eq!(d.advance_retirement(token, 99.), Ok(Progress::AwaitingQuiescence));
            assert_eq!(d.advance_retirement(token, 100.), Ok(Progress::Executed));
            let tick = d.pending_retirement(token).map_err(detail)?.ok_or("missing retirement tick")?;
            assert_eq!(tick.tick(), Some(number(n)?));
            assert_eq!(
                d.handle_retirement(tick, |_, stamp, _| (stamp, BatchResult::Complete { handled: 1 })),
                Ok(BatchStep::Complete { handled: 1 })
            );
        }
        assert_eq!(locked(&session.log).as_slice(), [("cancel-all", 0), ("tick", 0), ("tick", 0)]);
        *locked(&session.verified) = true;
        assert!(matches!(d.finish_cancel(token), Ok(Transition::Detached(old)) if Arc::ptr_eq(&old, &session)));
        let next = d.attach(session).map_err(detail)?;
        assert_eq!(d.pending_retirement(next), Ok(None));
        assert_eq!(d.last_frame, Some(number(8)?));
        Ok(())
    }

    #[test]
    fn terminal_receipt_from_a_different_batch_faults_without_replay() -> Check {
        let (mut d, _, token) = bridge()?;
        let _unrun = d.submit_frame(token, number(7)?, vec![down(1)]).map_err(detail)?;
        assert_eq!(d.abort_queue(token, AfterCancel::Detach), Ok((1, 1)));
        assert_eq!(d.advance_retirement(token, 1.), Ok(Progress::Executed));
        let cancel = d.pending_retirement(token).map_err(detail)?.ok_or("missing cancel")?;
        d.handle_retirement(cancel, |_, stamp, _| (stamp, BatchResult::Complete { handled: 1 })).map_err(detail)?;
        assert_eq!(d.advance_retirement(token, 10.), Ok(Progress::Executed));
        let tick = d.pending_retirement(token).map_err(detail)?.ok_or("missing tick")?;
        assert_eq!(
            d.handle_retirement(tick, |_, _, _| (cancel, BatchResult::Complete { handled: 1 })),
            Ok(BatchStep::Faulted { processed_prefix: None, at: None })
        );
        assert_eq!(d.pending_actions(), 1);
        assert_eq!(d.handle_retirement(tick, |_, _, _| panic!("replay")), Err(Reject::Faulted));
        assert!(matches!(d.finish_cancel(token), Err(Reject::Faulted)));
        Ok(())
    }

    #[test]
    fn frame_sink_unwind_leaves_original_action_custody_faulted() -> Check {
        struct Panics;
        impl FrameSink<Harness> for Panics {
            fn handle_frame(
                &mut self,
                _: &Arc<Harness>,
                _: FrameStamp,
                _: &[&'static str],
            ) -> (FrameStamp, FrameResult) {
                std::panic::resume_unwind(Box::new("test sink unwind after potential effect"));
            }
        }
        let (mut d, _, token) = bridge()?;
        let frame = d.submit_frame(token, number(1)?, vec![down(1)]).map_err(detail)?;
        d.advance_frame(frame).map_err(detail)?;
        let failure = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _ = d.handle_frame(frame, &mut Panics);
        }));
        assert!(failure.is_err());
        assert_eq!(d.pending_actions(), 2);
        let mut sink = FrameHarness { seen: vec![], result: FrameResult::Complete { handled: 2 } };
        assert_eq!(d.handle_frame(frame, &mut sink), Err(Reject::Faulted));
        assert!(sink.seen.is_empty());
        Ok(())
    }
}
