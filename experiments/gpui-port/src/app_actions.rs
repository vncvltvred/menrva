//! Exhaustive routing of actual core touch commands to explicitly qualified hosts.

use std::sync::{Arc, Weak};

use menrva_core::{CanvasSession, TouchCommand};

use crate::{
    canvas_adapter::CanvasInputOwner,
    dispatch::{ActionResult, ActionSink, ActionStep, Reject, SessionToken},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    /// The current desktop handler calls just this core method.
    DirectCore,
    History,
    Document,
    QuickMenu,
    Plugin,
    Panels,
    Eyedropper,
    Shape,
    StrokeNotice,
    Cursor,
    Text,
    Tool,
    Fill,
    Transform,
    Selection,
    Adjustment,
    Guide,
    /// Published core/UI state must actually be reread or repainted.
    FrameRead,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Plan {
    pub name: &'static str,
    pub route: Route,
}

/// Exhaustive, intentionally without a catch-all. A new core command must
/// acquire a route before this feature compiles against the new core.
pub fn plan(action: &TouchCommand) -> Plan {
    use Route::{
        Adjustment, DirectCore, Document, Eyedropper, Fill, FrameRead, Guide, History, Panels, Plugin, Selection,
        Shape, StrokeNotice, Text, Tool, Transform,
    };
    use TouchCommand::*;
    let (name, route) = match action {
        Undo => ("Undo", History),
        Redo => ("Redo", History),
        Run { .. } => ("Run", Route::QuickMenu),
        RunPlugin { .. } => ("RunPlugin", Plugin),
        ClearLayer => ("ClearLayer", Document),
        ToggleBars => ("ToggleBars", Panels),
        Fit => ("Fit", DirectCore),
        CopyPaste => ("CopyPaste", Panels),
        QuickMenu { .. } => ("QuickMenu", Route::QuickMenu),
        QuickMenuAim { .. } => ("QuickMenuAim", Route::QuickMenu),
        QuickMenuLetGo { .. } => ("QuickMenuLetGo", Route::QuickMenu),
        LayerSelect { .. } => ("LayerSelect", Document),
        QuickShapeLast => ("QuickShapeLast", Shape),
        Pick { .. } => ("Pick", Eyedropper),
        PickDone => ("PickDone", Eyedropper),
        PickCancel => ("PickCancel", Eyedropper),
        ShapeSnapped => ("ShapeSnapped", Shape),
        ShapeChanged => ("ShapeChanged", Shape),
        ShapeEnded => ("ShapeEnded", Shape),
        StrokeEnded => ("StrokeEnded", StrokeNotice),
        ViewMoved => ("ViewMoved", FrameRead),
        ViewSettles => ("ViewSettles", FrameRead),
        Cursor { .. } => ("Cursor", Route::Cursor),
        CursorGone => ("CursorGone", Route::Cursor),
        PenHovers { .. } => ("PenHovers", Route::Cursor),
        TextLayer => ("TextLayer", Text),
        TextTouched { .. } => ("TextTouched", Text),
        BrushChanged => ("BrushChanged", FrameRead),
        ToolChanged => ("ToolChanged", Tool),
        StrokeTool { .. } => ("StrokeTool", FrameRead),
        StrokeTurned { .. } => ("StrokeTurned", StrokeNotice),
        RecolorMoved { .. } => ("RecolorMoved", DirectCore),
        RecolorTapped { .. } => ("RecolorTapped", DirectCore),
        PourAt { .. } => ("PourAt", Fill),
        FillThreshold { .. } => ("FillThreshold", Fill),
        PourEnd { .. } => ("PourEnd", Fill),
        Filled => ("Filled", Fill),
        TransformTouched => ("TransformTouched", Transform),
        TransformMoved { .. } => ("TransformMoved", Transform),
        TransformHeld { .. } => ("TransformHeld", Transform),
        TransformLetGo { .. } => ("TransformLetGo", Transform),
        TransformNumeric { .. } => ("TransformNumeric", Transform),
        SelectionDrag { .. } => ("SelectionDrag", Selection),
        SelectionThreshold { .. } => ("SelectionThreshold", Selection),
        FreehandChanged => ("FreehandChanged", FrameRead),
        SelectionChanged => ("SelectionChanged", Selection),
        AdjustChanged => ("AdjustChanged", Adjustment),
        AdjustMenu { .. } => ("AdjustMenu", Adjustment),
        ShowColours => ("ShowColours", Panels),
        ShowBrushes => ("ShowBrushes", Panels),
        PanelFades => ("PanelFades", Panels),
        PanelTapped => ("PanelTapped", Panels),
        GuideTouched => ("GuideTouched", Guide),
        GuideChanged => ("GuideChanged", FrameRead),
        GuideNodeTapped { .. } => ("GuideNodeTapped", Guide),
        CropChanged => ("CropChanged", FrameRead),
        PicturesArranged => ("PicturesArranged", FrameRead),
    };
    Plan { name, route }
}

/// Application qualification beyond routing. The direct-core routes have a
/// real shared-core call implementation below; all other routes need a host
/// that implements the desktop semantics, not just a redraw placeholder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Support {
    Ready,
    Unavailable,
}

/// Receives the exact action, including its full payload. The host must not
/// use the plan name as an action ID or claim support based only on a group.
/// Support is a side-effect-free check per action. It does not mean that a
/// native GPUI host already exists.
pub trait AppActionHost {
    fn supports(&self, plan: Plan, action: &TouchCommand) -> Support;

    /// Synchronous receipt on the serialized input owner. Applied means the
    /// complete relevant effect is performed (or its intentional, documented
    /// no-effect condition was resolved by the real handler). A queued task,
    /// redraw request alone, or unknown outcome is not Applied. Refused means
    /// no effect whatsoever. Uncertain means do not replay.
    fn apply(
        &mut self,
        session: &CanvasSession,
        plan: Plan,
        action: &TouchCommand,
        last_in_batch: bool,
    ) -> ActionResult;
}

/// Shared-core subset of the shipping desktop's command handler. No implicit
/// support for UI, fill or history. Call only on a qualified actual viewport
/// with the appropriate active edit state and serialized ownership. Core void
/// calls have the same conditional no-effect semantics as the egui handler.
pub struct DirectCoreOnly;

impl AppActionHost for DirectCoreOnly {
    fn supports(&self, plan: Plan, _action: &TouchCommand) -> Support {
        if plan.route == Route::DirectCore { Support::Ready } else { Support::Unavailable }
    }

    fn apply(
        &mut self,
        session: &CanvasSession,
        _plan: Plan,
        action: &TouchCommand,
        _last_in_batch: bool,
    ) -> ActionResult {
        match *action {
            TouchCommand::Fit => session.settle_to_fit(),
            TouchCommand::RecolorMoved { x, y } => session.recolor_move_to(x, y),
            TouchCommand::RecolorTapped { x, y } => session.recolor_tap(x, y),
            _ => return ActionResult::Refused,
        }
        ActionResult::Applied
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockReason {
    ForeignSession,
    Unavailable,
    Refused,
    Uncertain,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Blocked {
    pub plan: Plan,
    pub reason: BlockReason,
}

/// Session-bound sink. A Weak identity does not extend the artwork's lifetime.
/// The dispatcher's generation token separately rejects stale input. Never use
/// this sink to consume a different session's commands after a switch.
pub struct AppActionSink<H> {
    session: Weak<CanvasSession>,
    host: H,
    blocked: Option<Blocked>,
    faulted: bool,
}

impl<H: AppActionHost> AppActionSink<H> {
    pub fn new(session: &Arc<CanvasSession>, host: H) -> Self {
        Self { session: Arc::downgrade(session), host, blocked: None, faulted: false }
    }

    /// Diagnostic only. The command and all subsequent commands remain in the
    /// dispatcher, not in a second queue or a truncated log.
    pub fn blocked(&self) -> Option<Blocked> {
        self.blocked
    }

    /// For an explicit no-effect refusal, a host may make missing support
    /// ready and retry the same command; the uncertain latch is not reset.
    pub fn host_mut(&mut self) -> &mut H {
        &mut self.host
    }
}

impl<H: AppActionHost> ActionSink<CanvasSession> for AppActionSink<H> {
    fn handle(&mut self, session: &Arc<CanvasSession>, action: &TouchCommand, last_in_batch: bool) -> ActionResult {
        if self.faulted {
            return ActionResult::Uncertain;
        }
        let plan = plan(action);
        let (result, reason) = if !self.session.ptr_eq(&Arc::downgrade(session)) {
            (ActionResult::Refused, Some(BlockReason::ForeignSession))
        } else if self.host.supports(plan, action) != Support::Ready {
            (ActionResult::Refused, Some(BlockReason::Unavailable))
        } else {
            let result = self.host.apply(session, plan, action, last_in_batch);
            let reason = match result {
                ActionResult::Applied => None,
                ActionResult::Refused => Some(BlockReason::Refused),
                ActionResult::Uncertain => {
                    self.faulted = true;
                    Some(BlockReason::Uncertain)
                }
            };
            (result, reason)
        };
        self.blocked = reason.map(|reason| Blocked { plan, reason });
        result
    }
}

/// Bound one scheduler pass independent of the count of returned commands.
/// The host may choose any smaller budget; no command is discarded at a cap.
pub const MAX_ACTIONS_PER_PASS: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stop {
    Empty,
    Budget,
    Refused,
    Faulted,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Drain {
    pub applied: usize,
    pub stop: Stop,
}

fn bounded_pass(budget: usize, mut step: impl FnMut() -> Result<ActionStep, Reject>) -> Result<Drain, Reject> {
    if budget == 0 {
        return Err(Reject::Invalid);
    }
    let mut applied = 0;
    for _ in 0..budget.min(MAX_ACTIONS_PER_PASS) {
        let stop = match step()? {
            ActionStep::Applied => {
                applied += 1;
                continue;
            }
            ActionStep::Idle => Stop::Empty,
            ActionStep::Refused => Stop::Refused,
            ActionStep::Faulted => Stop::Faulted,
        };
        return Ok(Drain { applied, stop });
    }
    Ok(Drain { applied, stop: Stop::Budget })
}

/// Performs at most a bounded number of returned actions; does not advance the
/// core or enqueue work. Reschedule only after appropriate readiness, never
/// spin on Refused. If the budget is exhausted at the exact end of a batch,
/// the next pass sees Empty. It is not a frame-level coalescing boundary.
pub fn drain_actions<H: AppActionHost>(
    owner: &mut CanvasInputOwner,
    token: SessionToken,
    sink: &mut AppActionSink<H>,
    budget: usize,
) -> Result<Drain, Reject> {
    bounded_pass(budget, || owner.handle_one(token, sink))
}

#[cfg(test)]
mod tests {
    use super::*;
    use menrva_core::{Fill, QuickAction};

    #[derive(Default)]
    struct Host {
        ready: bool,
        refused: bool,
        uncertain: bool,
        seen: Vec<(TouchCommand, bool)>,
    }

    impl AppActionHost for Host {
        fn supports(&self, _plan: Plan, _action: &TouchCommand) -> Support {
            if self.ready { Support::Ready } else { Support::Unavailable }
        }

        fn apply(&mut self, _session: &CanvasSession, _plan: Plan, action: &TouchCommand, last: bool) -> ActionResult {
            if self.refused {
                return ActionResult::Refused;
            }
            self.seen.push((action.clone(), last));
            if self.uncertain { ActionResult::Uncertain } else { ActionResult::Applied }
        }
    }

    #[test]
    fn routing_does_not_treat_complex_or_frame_read_actions_as_core_only() {
        let direct = DirectCoreOnly;
        for (command, route) in [
            (TouchCommand::Fit, Route::DirectCore),
            (TouchCommand::RecolorMoved { x: 1.0, y: 2.0 }, Route::DirectCore),
            (TouchCommand::RecolorTapped { x: 1.0, y: 2.0 }, Route::DirectCore),
            (TouchCommand::Undo, Route::History),
            (TouchCommand::Run { action: QuickAction::Undo, x: 1.0, y: 2.0 }, Route::QuickMenu),
            (TouchCommand::RunPlugin { key: "test".into(), x: 1.0, y: 2.0 }, Route::Plugin),
            (TouchCommand::ViewMoved, Route::FrameRead),
            (TouchCommand::StrokeEnded, Route::StrokeNotice),
            (TouchCommand::CursorGone, Route::Cursor),
            (TouchCommand::FillThreshold { threshold: 0.25 }, Route::Fill),
            (TouchCommand::PourEnd { keep: false }, Route::Fill),
        ] {
            let p = plan(&command);
            assert_eq!(p.route, route);
            assert_eq!(
                direct.supports(p, &command),
                if route == Route::DirectCore { Support::Ready } else { Support::Unavailable }
            );
        }
    }

    #[test]
    fn unsupported_foreign_refused_and_uncertain_actions_never_silently_apply() {
        let session = CanvasSession::new(64, 64);
        let foreign = CanvasSession::new(64, 64);
        let mut sink = AppActionSink::new(&session, Host::default());
        let action = TouchCommand::RunPlugin { key: "exact payload".to_owned(), x: 11.0, y: -9.0 };
        assert_eq!(sink.handle(&session, &action, false), ActionResult::Refused);
        assert_eq!(sink.blocked().map(|b| b.reason), Some(BlockReason::Unavailable));
        sink.host_mut().ready = true;
        assert_eq!(sink.handle(&foreign, &action, false), ActionResult::Refused);
        assert_eq!(sink.blocked().map(|b| b.reason), Some(BlockReason::ForeignSession));
        sink.host_mut().refused = true;
        assert_eq!(sink.handle(&session, &action, false), ActionResult::Refused);
        assert!(sink.host_mut().seen.is_empty());
        sink.host_mut().refused = false;
        assert_eq!(sink.handle(&session, &action, false), ActionResult::Applied);
        assert_eq!(sink.blocked(), None);
        sink.host_mut().uncertain = true;
        let next = TouchCommand::PourEnd { keep: true };
        assert_eq!(sink.handle(&session, &next, true), ActionResult::Uncertain);
        assert_eq!(sink.handle(&session, &next, true), ActionResult::Uncertain);
        assert_eq!(sink.host_mut().seen, [(action, false), (next, true)]);
        assert_eq!(sink.blocked().map(|b| b.reason), Some(BlockReason::Uncertain));
    }

    #[test]
    fn pass_stops_at_first_refusal_fault_or_budget() -> Result<(), Reject> {
        let mut seen = 0;
        let bounded = bounded_pass(usize::MAX, || {
            seen += 1;
            Ok(ActionStep::Applied)
        })?;
        assert_eq!(bounded, Drain { applied: MAX_ACTIONS_PER_PASS, stop: Stop::Budget });
        assert_eq!(seen, MAX_ACTIONS_PER_PASS);
        for (end, expected) in [
            (ActionStep::Idle, Stop::Empty),
            (ActionStep::Refused, Stop::Refused),
            (ActionStep::Faulted, Stop::Faulted),
        ] {
            let mut steps = [ActionStep::Applied, end, ActionStep::Applied].into_iter();
            assert_eq!(bounded_pass(5, || steps.next().ok_or(Reject::Invalid))?, Drain { applied: 1, stop: expected });
            assert_eq!(steps.next(), Some(ActionStep::Applied));
        }
        assert_eq!(bounded_pass(0, || Err(Reject::Faulted)), Err(Reject::Invalid));
        Ok(())
    }

    #[test]
    fn fill_payload_and_terminal_order_remain_distinct() {
        let session = CanvasSession::new(64, 64);
        let mut sink = AppActionSink::new(&session, Host { ready: true, ..Host::default() });
        let commands = [
            (TouchCommand::PourAt { x: 1.0, y: 2.0, fill: Fill { r: 0.3, g: 0.4, b: 0.5, threshold: 0.6 } }, false),
            (TouchCommand::FillThreshold { threshold: 0.7 }, false),
            (TouchCommand::PourEnd { keep: true }, true),
        ];
        for (action, last) in &commands {
            assert_eq!(sink.handle(&session, action, *last), ActionResult::Applied);
        }
        assert_eq!(sink.host_mut().seen, commands);
    }
}
