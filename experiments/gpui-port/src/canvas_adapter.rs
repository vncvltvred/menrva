//! Opt-in binding to Menrva's actual shared core, not a native GPUI input backend.

use std::{marker::PhantomData, rc::Rc, sync::Arc};

use menrva_core::{CanvasSession, PenSample, PointerKind, TouchCommand, TouchMove};

use crate::{
    dispatch::{
        ActionSink, ActionStep, AfterCancel, CoreMove, CoreSample, Dispatcher, Progress, Refused, Reject, Request,
        SessionPort, SessionToken, Transition,
    },
    input_bridge::Kind,
};

fn pointer(kind: Kind) -> PointerKind {
    match kind {
        Kind::Mouse => PointerKind::Mouse,
        Kind::Finger => PointerKind::Finger,
        Kind::Stylus => PointerKind::Stylus,
        Kind::StylusEraser => PointerKind::StylusEraser,
    }
}

fn sample(sample: CoreSample) -> PenSample {
    PenSample {
        x: sample.x,
        y: sample.y,
        pressure: sample.pressure,
        tilt: sample.tilt,
        orientation: sample.orientation,
        time_ms: sample.time_ms,
        roll: sample.roll,
    }
}

fn samples(input: Vec<CoreSample>) -> Vec<PenSample> {
    input.into_iter().map(sample).collect()
}

impl SessionPort for CanvasSession {
    type Action = TouchCommand;

    fn set_pen_tilt_known(&self, known: bool) {
        CanvasSession::set_pen_tilt_known(self, known);
    }

    fn touch_down(&self, id: u64, kind: Kind, input: Vec<CoreSample>) -> Vec<TouchCommand> {
        CanvasSession::touch_down(self, id, pointer(kind), samples(input))
    }

    fn touch_move(&self, id: u64, input: Vec<CoreSample>) -> Vec<TouchCommand> {
        CanvasSession::touch_move(self, id, samples(input))
    }

    fn touch_moves(&self, moves: Vec<CoreMove>) -> Vec<TouchCommand> {
        CanvasSession::touch_moves(
            self,
            moves.into_iter().map(|m| TouchMove { id: m.id, samples: samples(m.samples) }).collect(),
        )
    }

    fn touch_up(&self, id: u64, input: Vec<CoreSample>) -> Vec<TouchCommand> {
        CanvasSession::touch_up(self, id, samples(input))
    }

    fn touch_cancel_one(&self, id: u64) -> Vec<TouchCommand> {
        CanvasSession::touch_cancel_one(self, id)
    }

    fn touch_cancel(&self) -> Vec<TouchCommand> {
        CanvasSession::touch_cancel(self)
    }

    fn touch_pointers(&self, ids: Vec<u64>) -> Vec<TouchCommand> {
        CanvasSession::touch_pointers(self, ids)
    }

    fn touch_tick(&self, now_ms: f64) -> Vec<TouchCommand> {
        CanvasSession::touch_tick(self, now_ms)
    }

    fn touch_deadline(&self) -> Option<f64> {
        CanvasSession::touch_deadline(self)
    }

    fn cancellation_quiescent(&self) -> bool {
        CanvasSession::touch_input_quiescent(self)
    }
}

/// Thread-affine input owner. Construct on the serialized host that is
/// allowed to perform potentially blocking core calls. The GPUI event thread
/// must not use this as a synchronous rendering or input-worker shortcut.
///
/// Arc copies held by the renderer or application must not issue concurrent
/// input, direct strokes, setters affecting input, or returned-command
/// effects. This owner cannot police outside Arc users. A sink may report
/// Applied only after the action's effects actually complete under the same
/// serialized ownership. Do not call input again recursively from a sink.
/// Dropping this object is not cancellation; finish the explicit barrier
/// before relinquishing the old session.
pub struct CanvasInputOwner {
    dispatcher: Dispatcher<CanvasSession>,
    // Deliberately not Send or Sync. Construct on the final host thread.
    _thread_affinity: PhantomData<Rc<()>>,
}

impl CanvasInputOwner {
    pub fn new(
        session: Arc<CanvasSession>,
        request_limit: usize,
        weight_limit: usize,
    ) -> Result<(Self, SessionToken), Reject> {
        let mut dispatcher = Dispatcher::new(request_limit, weight_limit)?;
        let token = dispatcher.attach(session)?;
        Ok((Self { dispatcher, _thread_affinity: PhantomData }, token))
    }

    pub fn queued(&self) -> (usize, usize) {
        self.dispatcher.queued()
    }

    pub fn pending_actions(&self) -> usize {
        self.dispatcher.pending_actions()
    }

    pub fn submit(&mut self, token: SessionToken, request: Request) -> Result<(), Refused> {
        self.dispatcher.submit(token, request)
    }

    pub fn advance(&mut self, token: SessionToken) -> Result<Progress, Reject> {
        self.dispatcher.advance(token)
    }

    pub fn handle_one(
        &mut self,
        token: SessionToken,
        sink: &mut impl ActionSink<CanvasSession>,
    ) -> Result<ActionStep, Reject> {
        self.dispatcher.handle_one(token, sink)
    }

    pub fn deadline(&self, token: SessionToken) -> Result<Option<f64>, Reject> {
        self.dispatcher.deadline(token)
    }

    pub fn begin_cancel(&mut self, token: SessionToken, after: AfterCancel) -> Result<(), Reject> {
        self.dispatcher.begin_cancel(token, after)
    }

    pub fn abort_queue(&mut self, token: SessionToken, after: AfterCancel) -> Result<(usize, usize), Reject> {
        self.dispatcher.abort_queue(token, after)
    }

    pub fn poll_cancel(&mut self, token: SessionToken, now_ms: f64) -> Result<Progress, Reject> {
        self.dispatcher.poll_cancel(token, now_ms)
    }

    pub fn finish_cancel(&mut self, token: SessionToken) -> Result<Transition<CanvasSession>, Reject> {
        self.dispatcher.finish_cancel(token)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_sample_and_pointer_mapping() {
        let input = CoreSample {
            x: 23.125,
            y: -1.5,
            pressure: 0.27,
            tilt: 0.81,
            orientation: -2.3,
            time_ms: 16.125,
            roll: 0.55,
        };
        let actual = sample(input);
        assert_eq!(
            [actual.x, actual.y, actual.pressure, actual.tilt, actual.orientation, actual.roll].map(f32::to_bits),
            [input.x, input.y, input.pressure, input.tilt, input.orientation, input.roll].map(f32::to_bits),
        );
        assert_eq!(actual.time_ms.to_bits(), input.time_ms.to_bits());
        for (kind, expected) in [
            (Kind::Mouse, PointerKind::Mouse),
            (Kind::Finger, PointerKind::Finger),
            (Kind::Stylus, PointerKind::Stylus),
            (Kind::StylusEraser, PointerKind::StylusEraser),
        ] {
            assert_eq!(pointer(kind), expected);
        }
        assert!(samples(Vec::new()).is_empty());
        assert_eq!(samples(vec![input, input]).len(), 2);
    }

    // This is only a source-linked smoke test on a fresh, unshown session.
    // No GPU, native tablet or real command-sink operation is asserted.
    #[test]
    fn idle_cancel_detaches_the_same_session() -> Result<(), Reject> {
        let session = CanvasSession::new(64, 64);
        let (mut owner, token) = CanvasInputOwner::new(Arc::clone(&session), 1, 1)?;
        assert_eq!(owner.queued(), (0, 0));
        owner.begin_cancel(token, AfterCancel::Detach)?;
        assert_eq!(owner.advance(token)?, Progress::Executed);
        assert_eq!(owner.pending_actions(), 0);
        let detached = owner.finish_cancel(token)?;
        assert!(matches!(detached, Transition::Detached(old) if Arc::ptr_eq(&old, &session)));
        assert_eq!(owner.advance(token), Err(Reject::Detached));
        Ok(())
    }
}
