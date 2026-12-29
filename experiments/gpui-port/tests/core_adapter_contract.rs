//! Public API contracts, against the actual optional Menrva shared core.
//! Each session is a fresh in-memory, unshown artwork. Recording action
//! hosts acknowledge delivery for tests only, not real UI effects.
#![cfg(feature = "core-adapter")]

use menrva_core::{
    CanvasSession, GesturePurpose, PenSample, PointerKind, QuickAction, ToolKind, TouchCommand, TouchMove,
    TransformBox, TransformHandle,
};
use menrva_gpui_experiment::{
    app_actions::{
        AppActionHost, AppActionSink, BlockReason, DirectCoreOnly, Drain, Plan, Route, Stop, Support, drain_actions,
        plan,
    },
    canvas_adapter::CanvasInputOwner,
    dispatch::{
        ActionResult, ActionSink, ActionStep, AfterCancel, CoreSample, Progress, Reject, Request, SessionPort,
        SessionToken, Transition,
    },
    input_bridge::{
        CaptureRouter, Command, ContactEvent, ContactKey, EventResult, Focus, Hit, Kind, Lean, NativeSample, Pressure,
        Rejection, Source,
    },
    viewport::{Geometry, LogicalRect, TargetLimits},
};
use std::sync::Arc;
#[test]
fn actual_core_signatures_are_compiler_checked() {
    fn port<S: SessionPort<Action = TouchCommand>>() {}
    port::<CanvasSession>();
    let _: fn(u32, u32) -> Arc<CanvasSession> = CanvasSession::new;
    let _: fn(&CanvasSession, bool) = CanvasSession::set_pen_tilt_known;
    let _: fn(&CanvasSession, u64, PointerKind, Vec<PenSample>) -> Vec<TouchCommand> = CanvasSession::touch_down;
    let _: fn(&CanvasSession, u64, Vec<PenSample>) -> Vec<TouchCommand> = CanvasSession::touch_move;
    let _: fn(&CanvasSession, Vec<TouchMove>) -> Vec<TouchCommand> = CanvasSession::touch_moves;
    let _: fn(&CanvasSession, u64, Vec<PenSample>) -> Vec<TouchCommand> = CanvasSession::touch_up;
    let _: fn(&CanvasSession, u64) -> Vec<TouchCommand> = CanvasSession::touch_cancel_one;
    let _: fn(&CanvasSession) -> Vec<TouchCommand> = CanvasSession::touch_cancel;
    let _: fn(&CanvasSession, Vec<u64>) -> Vec<TouchCommand> = CanvasSession::touch_pointers;
    let _: fn(&CanvasSession, f64) -> Vec<TouchCommand> = CanvasSession::touch_tick;
    let _: fn(&CanvasSession) -> Option<f64> = CanvasSession::touch_deadline;
    let _: fn(&CanvasSession) -> bool = CanvasSession::touch_input_quiescent;
    let _: fn(&CanvasSession) = CanvasSession::settle_to_fit;
    let _: fn(&CanvasSession, f32, f32) = CanvasSession::recolor_move_to;
    let _: fn(&CanvasSession, f32, f32) = CanvasSession::recolor_tap;
}
#[derive(Default)]
struct Host {
    support: bool,
    refuse: bool,
    uncertain: bool,
    seen: Vec<(TouchCommand, bool)>,
}
impl AppActionHost for Host {
    fn supports(&self, _: Plan, _: &TouchCommand) -> Support {
        if self.support { Support::Ready } else { Support::Unavailable }
    }
    fn apply(&mut self, _: &CanvasSession, _: Plan, a: &TouchCommand, last: bool) -> ActionResult {
        if self.refuse {
            return ActionResult::Refused;
        }
        self.seen.push((a.clone(), last));
        if self.uncertain { ActionResult::Uncertain } else { ActionResult::Applied }
    }
}
#[test]
fn every_actual_touch_command_is_routed_and_delivered_unchanged_to_a_ready_test_host() {
    use TouchCommand::*;
    let transform = TransformBox {
        corners: vec![1.0, 2.0, 45.0, 2.0, 45.0, 22.0, 1.0, 22.0],
        can_undo: true,
        mesh: vec![],
        grid: vec![],
        width: 44.0,
        height: 20.0,
        angle: 17.0,
        snap_lines: vec![],
    };
    let cases = [
        ("Undo", Undo, Route::History),
        ("Redo", Redo, Route::History),
        ("Run", Run { action: QuickAction::Undo, x: 1.0, y: -2.0 }, Route::QuickMenu),
        ("RunPlugin", RunPlugin { key: "opaque identifier".to_owned(), x: 3.0, y: -4.0 }, Route::Plugin),
        ("ClearLayer", ClearLayer, Route::Document),
        ("ToggleBars", ToggleBars, Route::Panels),
        ("Fit", Fit, Route::DirectCore),
        ("CopyPaste", CopyPaste, Route::Panels),
        ("QuickMenu", QuickMenu { x: 5.0, y: 6.0 }, Route::QuickMenu),
        ("QuickMenuAim", QuickMenuAim { x: 7.0, y: -8.0 }, Route::QuickMenu),
        ("QuickMenuLetGo", QuickMenuLetGo { x: 9.0, y: 10.0, run: false }, Route::QuickMenu),
        ("LayerSelect", LayerSelect { x: 11.0, y: 12.0 }, Route::Document),
        ("QuickShapeLast", QuickShapeLast, Route::Shape),
        ("Pick", Pick { x: 13.0, y: 14.0 }, Route::Eyedropper),
        ("PickDone", PickDone, Route::Eyedropper),
        ("PickCancel", PickCancel, Route::Eyedropper),
        ("ShapeSnapped", ShapeSnapped, Route::Shape),
        ("ShapeChanged", ShapeChanged, Route::Shape),
        ("ShapeEnded", ShapeEnded, Route::Shape),
        ("StrokeEnded", StrokeEnded, Route::StrokeNotice),
        ("ViewMoved", ViewMoved, Route::FrameRead),
        ("ViewSettles", ViewSettles, Route::FrameRead),
        ("Cursor", Cursor { x: 15.0, y: 16.0 }, Route::Cursor),
        ("CursorGone", CursorGone, Route::Cursor),
        ("PenHovers", PenHovers { x: 17.0, y: 18.0 }, Route::Cursor),
        ("TextLayer", TextLayer, Route::Text),
        ("TextTouched", TextTouched { edit: Some(53) }, Route::Text),
        ("BrushChanged", BrushChanged, Route::FrameRead),
        ("ToolChanged", ToolChanged, Route::Tool),
        ("StrokeTool", StrokeTool { tool: Some(ToolKind::Smudge) }, Route::FrameRead),
        ("StrokeTurned", StrokeTurned { purpose: GesturePurpose::Erase, pen: true }, Route::StrokeNotice),
        ("RecolorMoved", RecolorMoved { x: 19.0, y: 20.0 }, Route::DirectCore),
        ("RecolorTapped", RecolorTapped { x: 21.0, y: 22.0 }, Route::DirectCore),
        (
            "PourAt",
            PourAt { x: 23.0, y: 24.0, fill: menrva_core::Fill { r: 0.1, g: 0.2, b: 0.3, threshold: 0.4 } },
            Route::Fill,
        ),
        ("FillThreshold", FillThreshold { threshold: 0.57 }, Route::Fill),
        ("PourEnd", PourEnd { keep: false }, Route::Fill),
        ("Filled", Filled, Route::Fill),
        ("TransformTouched", TransformTouched, Route::Transform),
        ("TransformMoved", TransformMoved { transform: Some(transform) }, Route::Transform),
        (
            "TransformHeld",
            TransformHeld { handle: TransformHandle::Mesh { index: 5 }, x: 25.0, y: 26.0 },
            Route::Transform,
        ),
        ("TransformLetGo", TransformLetGo { handle: TransformHandle::Rotate, x: 27.0, y: 28.0 }, Route::Transform),
        ("TransformNumeric", TransformNumeric { angle: true, x: 29.0, y: 30.0, right: false }, Route::Transform),
        ("SelectionDrag", SelectionDrag { x0: 31.0, y0: 32.0, x1: 33.0, y1: 34.0 }, Route::Selection),
        ("SelectionThreshold", SelectionThreshold { x: 35.0, y: 36.0, threshold: 0.8, done: false }, Route::Selection),
        ("FreehandChanged", FreehandChanged, Route::FrameRead),
        ("SelectionChanged", SelectionChanged, Route::Selection),
        ("AdjustChanged", AdjustChanged, Route::Adjustment),
        ("AdjustMenu", AdjustMenu { x: 37.0, y: 38.0 }, Route::Adjustment),
        ("ShowColours", ShowColours, Route::Panels),
        ("ShowBrushes", ShowBrushes, Route::Panels),
        ("PanelFades", PanelFades, Route::Panels),
        ("PanelTapped", PanelTapped, Route::Panels),
        ("GuideTouched", GuideTouched, Route::Guide),
        ("GuideChanged", GuideChanged, Route::FrameRead),
        ("GuideNodeTapped", GuideNodeTapped { point: Some(2), x: 39.0, y: 40.0 }, Route::Guide),
        ("CropChanged", CropChanged, Route::FrameRead),
        ("PicturesArranged", PicturesArranged, Route::FrameRead),
    ];
    assert_eq!(cases.len(), 57);
    let session = CanvasSession::new(64, 64);
    let foreign = CanvasSession::new(64, 64);
    let original = observable(&session);
    let other_original = observable(&foreign);
    let mut sink = AppActionSink::new(&session, Host::default());
    for (i, (name, action, route)) in cases.iter().enumerate() {
        let p = plan(action);
        let last = i == cases.len() - 1;
        assert_eq!(p, Plan { name, route: *route });
        assert_eq!(
            DirectCoreOnly.supports(p, action),
            if *route == Route::DirectCore { Support::Ready } else { Support::Unavailable }
        );
        assert_eq!(sink.handle(&session, action, last), ActionResult::Refused);
        assert_eq!(sink.blocked().map(|b| b.reason), Some(BlockReason::Unavailable));
    }
    assert!(sink.host_mut().seen.is_empty());
    assert_eq!(observable(&session), original);
    sink.host_mut().support = true;
    for (i, (_, action, _)) in cases.iter().enumerate() {
        let last = i == cases.len() - 1;
        assert_eq!(sink.handle(&foreign, action, last), ActionResult::Refused);
        assert_eq!(sink.blocked().map(|b| b.reason), Some(BlockReason::ForeignSession));
        sink.host_mut().refuse = true;
        assert_eq!(sink.handle(&session, action, last), ActionResult::Refused);
        assert_eq!(sink.blocked().map(|b| b.reason), Some(BlockReason::Refused));
        assert_eq!(observable(&session), original);
        sink.host_mut().refuse = false;
        assert_eq!(sink.handle(&session, action, last), ActionResult::Applied);
        assert_eq!(sink.blocked(), None);
    }
    assert_eq!(observable(&foreign), other_original);
    assert_eq!(
        sink.host_mut().seen,
        cases.iter().enumerate().map(|(i, (_, a, _))| (a.clone(), i == cases.len() - 1)).collect::<Vec<_>>()
    );
}

// A deliberately narrow public-state observation. This is not a pixel or
// full document-state proof. Fresh sessions do not read/write user projects.
#[derive(Debug, PartialEq)]
struct Observable {
    width: u32,
    height: u32,
    tool: ToolKind,
    revision: u64,
    can_undo: bool,
    can_redo: bool,
    frames: u64,
    recent: Vec<(u32, u32)>,
}
fn observable(session: &CanvasSession) -> Observable {
    let info = session.info();
    Observable {
        width: info.width,
        height: info.height,
        tool: info.tool,
        revision: info.revision,
        can_undo: info.can_undo,
        can_redo: info.can_redo,
        frames: info.frames,
        recent: session.recent_brushes().into_iter().map(|b| (b.set, b.index)).collect(),
    }
}

#[test]
fn uncertain_sink_is_not_rearmed_by_host_readiness() {
    let session = CanvasSession::new(64, 64);
    let foreign = CanvasSession::new(64, 64);
    let mut sink = AppActionSink::new(&session, Host { support: true, ..Host::default() });
    let original = observable(&session);
    let first = TouchCommand::TextTouched { edit: None };
    let uncertain = TouchCommand::TransformMoved { transform: None };
    let later = TouchCommand::GuideNodeTapped { point: None, x: -3.125, y: 4.75 };
    assert_eq!(sink.handle(&session, &first, false), ActionResult::Applied);
    sink.host_mut().uncertain = true;
    assert_eq!(sink.handle(&session, &uncertain, false), ActionResult::Uncertain);
    let blocked = sink.blocked();
    assert_eq!(blocked.map(|b| b.reason), Some(BlockReason::Uncertain));
    sink.host_mut().uncertain = false;
    sink.host_mut().support = false;
    assert_eq!(sink.handle(&session, &uncertain, false), ActionResult::Uncertain);
    assert_eq!(sink.handle(&foreign, &later, true), ActionResult::Uncertain);
    sink.host_mut().support = true;
    assert_eq!(sink.handle(&session, &later, true), ActionResult::Uncertain);
    assert_eq!(sink.blocked(), blocked);
    assert_eq!(sink.host_mut().seen, [(first, false), (uncertain, false)]);
    assert_eq!(observable(&session), original);
}

type TestResult<T = ()> = Result<T, String>;
fn checked<T, E: std::fmt::Debug>(result: Result<T, E>) -> TestResult<T> {
    result.map_err(|e| format!("{e:?}"))
}
fn admitted(result: EventResult) -> TestResult<Command> {
    match result {
        EventResult::Dispatch(command) => Ok(command),
        EventResult::Rejected(reason) => Err(format!("input unexpectedly rejected: {reason:?}")),
    }
}

fn contact(router: &CaptureRouter, kind: Kind) -> ContactEvent {
    ContactEvent { epoch: router.epoch(), key: ContactKey { device: 7, contact: 13 }, source: Source::Native(kind) }
}
fn native(x: f64, y: f64, time_ms: f64, pressure: f32) -> NativeSample {
    NativeSample {
        x,
        y,
        time_ms,
        pressure: Some(pressure),
        lean: Some(Lean { tilt: 0.8125, orientation: -2.25 }),
        roll: Some(0.5625),
    }
}
fn sample_bits(actual: CoreSample, expected: PenSample) {
    assert_eq!(
        [actual.x, actual.y, actual.pressure, actual.tilt, actual.orientation, actual.roll].map(f32::to_bits),
        [expected.x, expected.y, expected.pressure, expected.tilt, expected.orientation, expected.roll]
            .map(f32::to_bits),
    );
    assert_eq!(actual.time_ms.to_bits(), expected.time_ms.to_bits());
}
fn expected_sample(x: f32, y: f32, time_ms: f64, pressure: f32) -> PenSample {
    PenSample { x, y, time_ms, pressure, tilt: 0.8125, orientation: -2.25, roll: 0.5625 }
}

fn assert_delivered(
    owner: &mut CanvasInputOwner,
    token: SessionToken,
    sink: &mut AppActionSink<Host>,
    expected: &[TouchCommand],
) -> TestResult {
    assert_eq!(owner.pending_actions(), expected.len());
    sink.host_mut().seen.clear();
    // A native action batch need not be bounded by the drain's scheduler pass.
    // These controlled inputs are tiny; exceed the bound loudly, never truncate.
    assert!(expected.len() < 32);
    assert_eq!(checked(drain_actions(owner, token, sink, 32))?, Drain { applied: expected.len(), stop: Stop::Empty },);
    let seen: Vec<_> = expected.iter().enumerate().map(|(i, a)| (a.clone(), i + 1 == expected.len())).collect();
    assert_eq!(sink.host_mut().seen, seen);
    assert_eq!(owner.pending_actions(), 0);
    Ok(())
}

/// Compare the public output/actions and actual selected brush against the
/// same input fed directly to a disposable real core. The recent brush is an
/// independent witness that the eraser reached the correct core tool, even
/// though no native GPU canvas or actual stroke pixels are produced here.
fn unshown_pen_case(kind: Kind, pointer: PointerKind) -> TestResult<(u32, u32)> {
    let session = CanvasSession::new(64, 64);
    let reference = CanvasSession::new(64, 64);
    assert!(session.touch_input_quiescent());
    assert!(reference.touch_input_quiescent());
    assert!(session.recent_brushes().is_empty());
    assert!(reference.recent_brushes().is_empty());

    // Native coordinates have a non-zero viewport offset and 2x scale.
    let geometry = checked(Geometry::new(
        LogicalRect { left: 20.0, top: 30.0, width: 32.0, height: 32.0 },
        2.0,
        TargetLimits { max_edge: 128, max_bytes: 65_536 },
    ))?;
    let mut router = checked(CaptureRouter::new())?;
    assert_eq!(checked(router.set_geometry(Some(geometry)))?, None);
    assert_eq!(checked(router.set_focus(Focus::Canvas))?, None);
    let event = contact(&router, kind);

    // A hover or missing pressure does not create an admitted down sample.
    assert_eq!(
        router.down(event, Hit::Canvas, native(21.5, 32.0, 10.0, 0.0)),
        EventResult::Rejected(Rejection::HoverOnly),
    );
    let mut missing = native(21.5, 32.0, 10.25, 0.25);
    missing.pressure = None;
    assert_eq!(router.down(event, Hit::Canvas, missing), EventResult::Rejected(Rejection::MissingPenPressure),);
    assert_eq!(router.count(), 0);

    let (mut owner, token) = checked(CanvasInputOwner::new(Arc::clone(&session), 2, 2))?;
    let mut sink = AppActionSink::new(&session, Host::default());
    let down = admitted(router.down(event, Hit::Canvas, native(21.5, 32.0, 11.125, 0.27)))?;
    let Command::Down { id, kind: got_kind, sample, tilt_known } = down else {
        return Err("pressed contact did not produce Down".into());
    };
    assert_eq!(got_kind, kind);
    assert!(tilt_known);
    assert_eq!(sample.pressure, Pressure::Measured(0.27));
    let canonical_down = expected_sample(3.0, 4.0, 11.125, 0.27);
    sample_bits(CoreSample::from(sample), canonical_down);
    assert_eq!(router.count(), 1);
    assert_eq!(
        router.down(event, Hit::Canvas, native(21.5, 32.0, 12.0, 0.27)),
        EventResult::Rejected(Rejection::DuplicateContact)
    );

    // Run exactly the same event on separate core sessions (no GPU/show or
    // storage methods on either). The reference uses literal PenSample
    // values rather than invoking the adapter under test.
    reference.set_pen_tilt_known(true);
    let expected = reference.touch_down(id, pointer, vec![canonical_down]);
    assert!(expected.contains(&TouchCommand::Cursor { x: 3.0, y: 4.0 }));
    checked(owner.submit(token, Request::Contact(down)))?;
    assert_eq!(checked(owner.advance(token))?, Progress::Executed);
    assert_eq!(owner.pending_actions(), expected.len());
    assert!(!session.touch_input_quiescent());
    let after_down = observable(&session);
    assert_eq!(after_down.recent, observable(&reference).recent);
    assert_eq!(after_down.recent.len(), 1);
    let Some(recent) = after_down.recent.first().copied() else {
        return Err("core did not record the stroke's chosen brush".into());
    };

    // Unavailable real action route: no execution, queue unmodified. Wrong
    // app session can never consume the batch; an explicit refusal keeps it.
    assert_eq!(checked(drain_actions(&mut owner, token, &mut sink, 4))?, Drain { applied: 0, stop: Stop::Refused });
    assert_eq!(owner.pending_actions(), expected.len());
    assert_eq!(checked(owner.advance(token))?, Progress::ActionsPending);
    assert_eq!(sink.blocked().map(|b| b.reason), Some(BlockReason::Unavailable));
    assert_eq!(observable(&session), after_down);
    let mut foreign = AppActionSink::new(&reference, Host { support: true, ..Host::default() });
    assert_eq!(checked(owner.handle_one(token, &mut foreign))?, ActionStep::Refused);
    assert_eq!(foreign.blocked().map(|b| b.reason), Some(BlockReason::ForeignSession));
    assert!(foreign.host_mut().seen.is_empty());
    sink.host_mut().support = true;
    sink.host_mut().refuse = true;
    assert_eq!(checked(owner.handle_one(token, &mut sink))?, ActionStep::Refused);
    assert_eq!(sink.blocked().map(|b| b.reason), Some(BlockReason::Refused));
    assert!(sink.host_mut().seen.is_empty());
    assert_eq!(owner.pending_actions(), expected.len());
    assert_eq!(observable(&session), after_down);
    sink.host_mut().refuse = false;
    assert_delivered(&mut owner, token, &mut sink, &expected)?;

    // Cross-check the core's actual pointer identity. A different ID cannot
    // produce a move or cancel this active pen, while the genuine ID does.
    // This deliberate malformed request exercises the adapter boundary below
    // admission; real callers should only submit admitted requests.
    let wrong_id = id.checked_add(100).ok_or("pointer ID overflow")?;
    let wrong = reference.touch_cancel_one(wrong_id);
    assert!(wrong.is_empty());
    checked(owner.submit(token, Request::Contact(Command::CancelOne { id: wrong_id })))?;
    assert_eq!(checked(owner.advance(token))?, Progress::Executed);
    assert_delivered(&mut owner, token, &mut sink, &wrong)?;
    assert!(!session.touch_input_quiescent());

    let moved = admitted(router.moved(event, native(24.125, 34.5, 15.875, 0.63)))?;
    let Command::Move { id: moved_id, sample } = moved else {
        return Err("missing Move".into());
    };
    assert_eq!(moved_id, id);
    let canonical_move = expected_sample(8.25, 9.0, 15.875, 0.63);
    sample_bits(CoreSample::from(sample), canonical_move);
    let expected = reference.touch_move(id, vec![canonical_move]);
    assert!(expected.contains(&TouchCommand::Cursor { x: 8.25, y: 9.0 }));
    checked(owner.submit(token, Request::Contact(moved)))?;
    assert_eq!(checked(owner.advance(token))?, Progress::Executed);
    assert_delivered(&mut owner, token, &mut sink, &expected)?;

    // A cancellation transition owns the old session. The router's old
    // epoch cannot relabel a delayed release, and the old dispatcher token
    // cannot submit after a successful resumption.
    assert_eq!(checked(router.invalidate_session())?, Some(Command::CancelAll));
    checked(owner.begin_cancel(token, AfterCancel::ResumeSameSession))?;
    assert_eq!(router.up(event, None), EventResult::Rejected(Rejection::StaleEpoch));
    assert!(
        matches!(owner.submit(token, Request::Contact(Command::CancelAll)), Err(e) if e.reason == Reject::Transition)
    );
    let expected = reference.touch_cancel();
    assert!(expected.contains(&TouchCommand::CursorGone));
    assert_eq!(checked(owner.advance(token))?, Progress::Executed);
    assert!(matches!(owner.finish_cancel(token), Err(Reject::Busy)));
    assert_delivered(&mut owner, token, &mut sink, &expected)?;
    assert_eq!(checked(owner.deadline(token))?, None);
    assert_eq!(reference.touch_deadline(), None);
    assert!(reference.touch_input_quiescent());
    assert!(session.touch_input_quiescent());
    let Transition::Resumed(resumed) = checked(owner.finish_cancel(token))? else {
        return Err("cancel barrier did not resume".into());
    };
    assert_ne!(resumed, token);
    assert_eq!(owner.advance(token), Err(Reject::Stale));
    assert_eq!(owner.handle_one(token, &mut sink), Err(Reject::Stale));
    assert_eq!(checked(owner.advance(resumed))?, Progress::Idle);
    checked(owner.begin_cancel(resumed, AfterCancel::Detach))?;
    assert_eq!(checked(owner.advance(resumed))?, Progress::Executed);
    assert_delivered(&mut owner, resumed, &mut sink, &[])?;
    let Transition::Detached(detached) = checked(owner.finish_cancel(resumed))? else {
        return Err("cancel barrier did not detach".into());
    };
    assert!(Arc::ptr_eq(&detached, &session));
    assert_eq!(owner.advance(resumed), Err(Reject::Detached));
    Ok(recent)
}

#[test]
fn actual_unshown_pen_and_eraser_preserve_admitted_samples_identity_and_cancel() -> TestResult {
    let pen = unshown_pen_case(Kind::Stylus, PointerKind::Stylus)?;
    let eraser = unshown_pen_case(Kind::StylusEraser, PointerKind::StylusEraser)?;
    // Distinct shipped paint/eraser brush places make a non-vacuous core-side
    // assertion that mapping both contacts to the same pointer kind fails.
    assert_ne!(pen, eraser);
    Ok(())
}

#[test]
fn actual_cancel_delivery_uncertainty_faults_the_owner_without_replaying() -> TestResult {
    let session = CanvasSession::new(64, 64);
    let (mut owner, token) = checked(CanvasInputOwner::new(Arc::clone(&session), 2, 2))?;
    let mut router = checked(CaptureRouter::new())?;
    checked(router.set_geometry(Some(checked(Geometry::new(
        LogicalRect { left: 0.0, top: 0.0, width: 32.0, height: 32.0 },
        1.0,
        TargetLimits { max_edge: 64, max_bytes: 16384 },
    ))?)))?;
    checked(router.set_focus(Focus::Canvas))?;
    let event = contact(&router, Kind::Stylus);
    let down = admitted(router.down(event, Hit::Canvas, native(3.0, 4.0, 100.0, 0.3)))?;
    checked(owner.submit(token, Request::Contact(down)))?;
    assert_eq!(checked(owner.advance(token))?, Progress::Executed);
    let mut sink = AppActionSink::new(&session, Host { support: true, ..Host::default() });
    let drained = checked(drain_actions(&mut owner, token, &mut sink, 32))?;
    assert_eq!(drained.stop, Stop::Empty);
    assert!(drained.applied > 0);
    assert_eq!(owner.pending_actions(), 0);

    // The actual core cancels before emitting retirement/UI actions. Keep the
    // session disposable; don't claim that the faulted owner can be reused.
    assert_eq!(checked(router.invalidate_session())?, Some(Command::CancelAll));
    checked(owner.begin_cancel(token, AfterCancel::Detach))?;
    assert_eq!(checked(owner.advance(token))?, Progress::Executed);
    let pending = owner.pending_actions();
    assert!(pending > 0);
    assert_eq!(checked(owner.deadline(token))?, None);
    assert!(session.touch_input_quiescent());

    let before = observable(&session);
    sink.host_mut().seen.clear();
    sink.host_mut().uncertain = true;
    assert_eq!(checked(drain_actions(&mut owner, token, &mut sink, 32))?, Drain { applied: 0, stop: Stop::Faulted });
    assert_eq!(owner.pending_actions(), pending);
    assert_eq!(sink.blocked().map(|b| b.reason), Some(BlockReason::Uncertain));
    assert_eq!(sink.host_mut().seen.len(), 1);
    sink.host_mut().uncertain = false;
    assert_eq!(owner.handle_one(token, &mut sink), Err(Reject::Faulted));
    assert_eq!(owner.advance(token), Err(Reject::Faulted));
    assert_eq!(owner.poll_cancel(token, 101.0), Err(Reject::Faulted));
    assert!(matches!(owner.finish_cancel(token), Err(Reject::Faulted)));
    assert_eq!(sink.host_mut().seen.len(), 1);
    assert_eq!(observable(&session), before);
    assert_eq!(owner.pending_actions(), pending);
    // The core is cancelled, but UI delivery remains uncertain. Dropping
    // only these test-owned objects does not promote the blocked transition.
    Ok(())
}
