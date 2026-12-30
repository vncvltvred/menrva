//! Synchronous action handling on the existing document worker. The port holds
//! one current presentation snapshot, never a second copy of the artwork.

use std::{
    convert::Infallible,
    sync::{Arc, Mutex, Weak},
};

use menrva_core::{CanvasInfo, CanvasSession, ToolKind, TouchCommand};

use crate::{
    app_actions::{AppActionHost, Plan, Support, plan},
    dispatch::{ActionResult, SessionToken},
    document_session::HostWork,
    document_worker::WorkerHost,
};

pub use cursor::CursorPolicy;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub matrix: [f32; 6],
    pub moving: bool,
}

#[derive(Clone, Debug)]
pub struct Selection {
    pub path: Vec<f32>,
    pub selected: bool,
}

/// Level-triggered reads for the shell. The sequence counts synchronous
/// effects on this artwork, including across a cancelled retirement.
/// StrokeEnded counts lifts, not changed pixels or undo steps.
#[derive(Clone, Debug)]
pub struct Snapshot {
    pub token: SessionToken,
    pub sequence: u64,
    pub last: Plan,
    pub last_in_batch: bool,
    pub info: CanvasInfo,
    pub borrowed_tool: Option<ToolKind>,
    pub stroke_ends: u64,
    pub cursor_visible: bool,
    pub view: Option<View>,
    pub freehand: Option<Arc<Selection>>,
}

struct Attached {
    token: SessionToken,
    source: Weak<CanvasSession>,
    policy: CursorPolicy,
    latest: Option<Arc<Snapshot>>,
    sequence: u64,
    stroke_ends: u64,
}

#[derive(Default)]
struct Slot {
    host: Weak<()>,
    attached: Option<Attached>,
}

pub struct ActionView(Arc<Mutex<Slot>>);
pub struct Factory(Weak<Mutex<Slot>>);

/// Retain the view in the UI driver. Move the factory into DocumentWorker::spawn.
/// The thread-affine AppActionSink and viewport adapter still own dispatch and rendering.
pub fn channel() -> (Factory, ActionView) {
    let slot = Arc::new(Mutex::new(Slot::default()));
    (Factory(Arc::downgrade(&slot)), ActionView(slot))
}

impl Factory {
    /// Called once for each fresh artwork by the worker, never on resume.
    pub fn host(&self) -> StudioActionHost {
        let id = Arc::new(());
        if let Some(slot) = self.0.upgrade()
            && let Ok(mut lock) = slot.lock()
            && lock.host.upgrade().is_none()
        {
            *lock = Slot { host: Arc::downgrade(&id), attached: None };
        }
        StudioActionHost { id, slot: self.0.clone(), cursor: None, faulted: false }
    }
}

impl ActionView {
    /// Supply the exact Receipt::Bound from the renderer. The weak pointer
    /// establishes identity only. Studio never upgrades it to issue edits.
    pub fn attach(&mut self, token: SessionToken, source: &Weak<CanvasSession>, policy: CursorPolicy) -> bool {
        let Ok(mut slot) = self.0.try_lock() else { return false };
        if !policy.valid() || slot.host.upgrade().is_none() || slot.attached.is_some() || source.strong_count() == 0 {
            return false;
        }
        slot.attached =
            Some(Attached { token, source: source.clone(), policy, latest: None, sequence: 0, stroke_ends: 0 });
        true
    }

    /// Only after a successful Resume on the original Arc. Invalidate the
    /// retired presentation rather than relabelling old output as current.
    pub fn resumed(&mut self, previous: SessionToken, next: SessionToken, source: &Weak<CanvasSession>) -> bool {
        let Ok(mut slot) = self.0.try_lock() else { return false };
        if previous == next || source.strong_count() == 0 || slot.host.upgrade().is_none() {
            return false;
        }
        let Some(active) = slot.attached.as_mut().filter(|a| a.token == previous && a.source.ptr_eq(source)) else {
            return false;
        };
        active.token = next;
        active.latest = None;
        true
    }

    /// At an idle input boundary only. A shown cursor must first be cleared
    /// by the corresponding real lift or cancellation.
    pub fn set_cursor(&mut self, token: SessionToken, policy: CursorPolicy) -> bool {
        let Ok(mut slot) = self.0.try_lock() else { return false };
        let Some(_host) = slot.host.upgrade() else { return false };
        let Some(active) = slot.attached.as_mut().filter(|a| a.token == token && a.source.strong_count() != 0) else {
            return false;
        };
        if !policy.valid() || active.latest.as_ref().is_some_and(|s| s.cursor_visible) {
            return false;
        }
        active.policy = policy;
        true
    }

    /// Poll after Drain. No canvas call or wait on a contended lock.
    pub fn snapshot(&self, token: SessionToken) -> Option<Arc<Snapshot>> {
        let slot = self.0.try_lock().ok()?;
        let _host = slot.host.upgrade()?;
        let a = slot.attached.as_ref().filter(|a| a.token == token && a.source.strong_count() != 0)?;
        a.latest.clone()
    }
}

/// Renderer wraps this host. It does not need a second GPU or frame queue.
pub struct StudioActionHost {
    id: Arc<()>,
    slot: Weak<Mutex<Slot>>,
    cursor: Option<cursor::Tip>,
    faulted: bool,
}

fn eligible(action: &TouchCommand) -> bool {
    use TouchCommand::*;
    match action {
        Cursor { x, y } | PenHovers { x, y } | RecolorMoved { x, y } | RecolorTapped { x, y } => {
            x.is_finite() && y.is_finite()
        }
        Fit
        | CursorGone
        | StrokeEnded
        | ViewMoved
        | ViewSettles
        | BrushChanged
        | StrokeTool { .. }
        | FreehandChanged
        | PicturesArranged => true,
        _ => false,
    }
}

impl StudioActionHost {
    fn owns(&self, slot: &Slot) -> bool {
        std::ptr::eq(slot.host.as_ptr(), Arc::as_ptr(&self.id))
    }

    fn apply_bound(
        &mut self,
        session: &CanvasSession,
        a: &mut Attached,
        action: &TouchCommand,
        last_in_batch: bool,
    ) -> ActionResult {
        use TouchCommand::*;
        let Some(sequence) = a.sequence.checked_add(1) else {
            return ActionResult::Refused;
        };
        let recovery = session.reopened_after_loss();
        let info = session.info();
        if info.error.is_some() || !session.canvas_made() || session.model_info().is_some() {
            return ActionResult::Refused;
        }
        let mut state = Snapshot {
            token: a.token,
            sequence,
            last: plan(action),
            last_in_batch,
            info,
            borrowed_tool: a.latest.as_ref().and_then(|s| s.borrowed_tool),
            stroke_ends: a.stroke_ends,
            cursor_visible: a.latest.as_ref().is_some_and(|s| s.cursor_visible),
            view: a.latest.as_ref().and_then(|s| s.view),
            freehand: a.latest.as_ref().and_then(|s| s.freehand.clone()),
        };
        // Validate before the effect. No refusal below may follow a write.
        let wrote = match *action {
            Cursor { .. } | PenHovers { .. } | CursorGone => {
                let Some(next) = cursor::prepare(session, &state.info, a.policy, self.cursor.as_ref(), action) else {
                    return ActionResult::Refused;
                };
                state.cursor_visible = !next.loops.is_empty();
                session.set_cursor_outline(next.loops, next.width);
                self.cursor = next.tip;
                true
            }
            Fit => {
                session.settle_to_fit();
                true
            }
            RecolorMoved { x, y } if session.recolor_on() => {
                session.recolor_move_to(x, y);
                true
            }
            RecolorTapped { x, y } if session.recolor_on() => {
                session.recolor_tap(x, y);
                true
            }
            StrokeEnded => {
                // A normal lift has no follow-up write. Never swallow a text
                // prompt, blocked-layer alert or QuickShape overlay refresh.
                let Some(layer) = session.layers().into_iter().find(|l| l.current) else {
                    return ActionResult::Refused;
                };
                if layer.text || session.why_unpainted().is_some() || session.quickshape_info().is_some() {
                    return ActionResult::Refused;
                }
                let Some(count) = a.stroke_ends.checked_add(1) else { return ActionResult::Refused };
                state.stroke_ends = count;
                false
            }
            StrokeTool { tool } => {
                state.borrowed_tool = tool;
                false
            }
            ViewMoved | ViewSettles => {
                let Ok(matrix) = <[f32; 6]>::try_from(session.view_matrix()) else { return ActionResult::Refused };
                if !matrix.iter().all(|v| v.is_finite()) {
                    return ActionResult::Refused;
                }
                state.view = Some(View { matrix, moving: session.view_moving() });
                false
            }
            FreehandChanged => {
                let path = session.freehand_path();
                if !path.len().is_multiple_of(2) || !path.iter().all(|n| n.is_finite()) {
                    return ActionResult::Refused;
                }
                state.freehand = Some(Arc::new(Selection { path, selected: session.has_selection() }));
                false
            }
            // CanvasInfo holds the actual current sliders and editor-aware
            // history availability. No extra undo is issued on notification.
            BrushChanged | PicturesArranged => false,
            _ => return ActionResult::Refused,
        };
        if wrote {
            state.info = session.info();
            if state.info.error.is_some() || !session.canvas_made() || recovery != session.reopened_after_loss() {
                self.faulted = true;
                return ActionResult::Uncertain;
            }
        }
        if !wrote && recovery != session.reopened_after_loss() {
            return ActionResult::Refused;
        }
        a.sequence = sequence;
        a.stroke_ends = state.stroke_ends;
        a.latest = Some(Arc::new(state));
        ActionResult::Applied
    }
}

impl AppActionHost for StudioActionHost {
    fn supports(&self, proposed: Plan, action: &TouchCommand) -> Support {
        if !self.faulted
            && proposed == plan(action)
            && eligible(action)
            && let Some(slot) = self.slot.upgrade()
            && let Ok(lock) = slot.lock()
            && self.owns(&lock)
            && lock.attached.as_ref().is_some_and(|a| a.source.strong_count() != 0)
        {
            Support::Ready
        } else {
            Support::Unavailable
        }
    }

    fn apply(&mut self, session: &CanvasSession, proposed: Plan, action: &TouchCommand, last: bool) -> ActionResult {
        if self.faulted {
            return ActionResult::Uncertain;
        }
        if proposed == plan(action)
            && eligible(action)
            && let Some(slot) = self.slot.upgrade()
            && let Ok(mut lock) = slot.lock()
            && self.owns(&lock)
            && let Some(active) = lock.attached.as_mut().filter(|a| std::ptr::eq(a.source.as_ptr(), session))
        {
            return self.apply_bound(session, active, action, last);
        }
        ActionResult::Refused
    }
}

impl WorkerHost for StudioActionHost {
    type Job = Infallible;
    type Delivery = Infallible;

    fn frame(&mut self, _: SessionToken, _: &Arc<CanvasSession>, job: Infallible) -> Infallible {
        match job {}
    }

    fn work(&self) -> HostWork {
        if !self.faulted
            && self.cursor.is_none()
            && let Some(slot) = self.slot.upgrade()
            && let Ok(lock) = slot.lock()
            && self.owns(&lock)
        {
            HostWork::Settled
        } else {
            HostWork::Outstanding
        }
    }
}

mod cursor {
    use super::{CanvasInfo, CanvasSession, TouchCommand};

    #[derive(Clone, Copy, Debug, PartialEq)]
    pub enum CursorPolicy {
        /// Explicitly disabled by the host. No fabricated scale or preferences.
        Hidden,
        /// Paint all outline pixels on the actual core canvas. Physical
        /// coordinates already include the native device scale.
        Contrast { pixels_per_point: f32, painting: bool, hovering: bool, pressing_from_afar: bool },
    }

    impl CursorPolicy {
        pub(super) fn valid(self) -> bool {
            match self {
                Self::Hidden => true,
                Self::Contrast { pixels_per_point, .. } => pixels_per_point.is_finite() && pixels_per_point > 0.0,
            }
        }
    }

    pub(super) struct Tip {
        shape: std::sync::Arc<Vec<Vec<f32>>>,
        radius: f32,
    }

    pub(super) struct Outline {
        pub tip: Option<Tip>,
        pub loops: Vec<Vec<f32>>,
        pub width: f32,
    }

    pub(super) fn prepare(
        session: &CanvasSession,
        info: &CanvasInfo,
        policy: CursorPolicy,
        prior: Option<&Tip>,
        action: &TouchCommand,
    ) -> Option<Outline> {
        let none = || Outline { tip: None, loops: Vec::new(), width: 0.0 };
        let CursorPolicy::Contrast { pixels_per_point, painting, hovering, pressing_from_afar } = policy else {
            return Some(none());
        };
        let (x, y) = match *action {
            TouchCommand::Cursor { x, y } if (painting || pressing_from_afar) && session.painting_outline_shows() => {
                (x, y)
            }
            TouchCommand::PenHovers { x, y } if hovering => (x, y),
            _ => return Some(none()),
        };
        if session.arranging_pictures() {
            return None;
        }
        let at: [f32; 2] = session.cursor_point(x, y).try_into().ok()?;
        let radius = session
            .cursor_radius()
            .unwrap_or_else(|| prior.map_or(info.brush_diameter * info.zoom * 0.5, |tip| tip.radius));
        if !radius.is_finite() || radius < 0.0 || !at.iter().all(|n| n.is_finite()) {
            return None;
        }
        let shape = prior.map_or_else(|| std::sync::Arc::new(session.brush_outline()), |tip| tip.shape.clone());
        let loops = if radius / pixels_per_point < 2.0 {
            Vec::new()
        } else {
            projected(&shape, at, radius, session.cursor_turn())?
        };
        Some(Outline { tip: Some(Tip { shape, radius }), loops, width: pixels_per_point })
    }

    // Source contours are in diameters with the fixed rotation already
    // applied. Rotate by the latest stamp's additional clockwise angle.
    fn projected(shape: &[Vec<f32>], [x, y]: [f32; 2], radius: f32, turn: f32) -> Option<Vec<Vec<f32>>> {
        if ![x, y, radius, turn].iter().all(|v| v.is_finite()) || radius <= 0.0 {
            return None;
        }
        let mut result = Vec::new();
        if shape.is_empty() {
            let mut ring = Vec::with_capacity(128);
            for i in 0..64 {
                let (s, c) = (std::f64::consts::TAU * f64::from(i) / 64.).sin_cos();
                ring.extend([x + radius * c as f32, y + radius * s as f32]);
            }
            result.push(ring);
        } else {
            let (s, c) = turn.sin_cos();
            for line in shape {
                let (points, tail) = line.as_chunks::<2>();
                if points.len() < 3 || !tail.is_empty() {
                    return None;
                }
                let mut ring = Vec::with_capacity(line.len());
                for &[u, v] in points {
                    ring.extend([x + (c * u - s * v) * 2. * radius, y + (s * u + c * v) * 2. * radius]);
                }
                result.push(ring);
            }
        }
        result.iter().flatten().all(|v| v.is_finite()).then_some(result)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn round_tip_uses_physical_radius_and_centre() -> Result<(), &'static str> {
            let outline = projected(&[], [12., 20.], 3., 0.).ok_or("round tip")?;
            let [ring] = outline.as_slice() else { return Err("expected one contour") };
            assert_eq!(ring.len(), 128);
            assert!(ring.starts_with(&[15., 20.]));
            assert!(ring.as_chunks::<2>().0.iter().all(|[x, y]| ((x - 12.).hypot(y - 20.) - 3.).abs() < 0.00001));
            Ok(())
        }

        #[test]
        fn holes_and_clockwise_stamp_rotation_survive_projection() -> Result<(), &'static str> {
            let shape = [vec![0.5, 0., 0., 0.5, -0.5, 0.], vec![0.25, 0., -0.25, 0., 0., 0.25]];
            let rings = projected(&shape, [20., 8.], 4., std::f32::consts::FRAC_PI_2).ok_or("projection")?;
            let [outer, inner] = rings.as_slice() else { return Err("missing contour") };
            assert_eq!(outer, &[20., 12., 16., 8., 20., 4.]);
            assert_eq!(inner, &[20., 10., 20., 6., 18., 8.]);
            Ok(())
        }

        #[test]
        fn bad_geometry_is_rejected_before_any_write() {
            for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 0., -1.] {
                assert!(projected(&[], [0., 0.], bad, 0.).is_none());
                assert!(
                    !CursorPolicy::Contrast {
                        pixels_per_point: bad,
                        painting: true,
                        hovering: false,
                        pressing_from_afar: false
                    }
                    .valid()
                );
            }
            for bad in [vec![0., 0., 1., 1.], vec![0.; 7], vec![f32::NAN; 6], vec![f32::MAX; 6]] {
                assert!(projected(&[bad], [0., 0.], 4., 0.).is_none());
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{canvas_adapter::CanvasInputOwner, dispatch::ActionSink};

    #[test]
    fn unsupported_actions_and_nonfinite_points_never_enter_a_handler() {
        use TouchCommand::*;
        for command in [
            Undo,
            Redo,
            ClearLayer,
            ShapeSnapped,
            ToolChanged,
            SelectionChanged,
            Filled,
            TransformTouched,
            Cursor { x: f32::NAN, y: 0. },
            RecolorTapped { x: 0., y: f32::INFINITY },
        ] {
            assert!(!eligible(&command));
        }
        for command in [StrokeEnded, CursorGone, Fit, BrushChanged, ViewMoved, ViewSettles, StrokeTool { tool: None }] {
            assert!(eligible(&command));
        }
    }

    #[test]
    fn cursor_policy_requires_a_live_host_and_canvas() -> Result<(), String> {
        for drop_host in [true, false] {
            let (factory, mut view) = channel();
            let host = factory.host();
            let session = CanvasSession::new(20, 18);
            let source = Arc::downgrade(&session);
            let (owner, token) = CanvasInputOwner::new(session, 2, 2).map_err(|e| format!("{e:?}"))?;
            let policy = CursorPolicy::Contrast {
                pixels_per_point: 1.,
                painting: true,
                hovering: true,
                pressing_from_afar: false,
            };
            assert!(view.attach(token, &source, CursorPolicy::Hidden));
            assert!(view.set_cursor(token, policy));
            // No input submitted. Expire just one side of the attachment.
            if drop_host {
                drop(host);
            } else {
                drop(owner);
            }
            assert_eq!(source.strong_count() != 0, drop_host);
            assert!(!view.set_cursor(token, CursorPolicy::Hidden), "drop_host={drop_host}");
        }
        Ok(())
    }

    #[test]
    fn foreign_session_and_dropped_view_cannot_consume_user_actions() -> Result<(), String> {
        let (factory, mut view) = channel();
        let host = factory.host();
        let own = CanvasSession::new(20, 18);
        let foreign = CanvasSession::new(20, 18);
        let (_owner, token) = CanvasInputOwner::new(own.clone(), 2, 2).map_err(|e| format!("{e:?}"))?;
        let (_other, next) = CanvasInputOwner::new(foreign.clone(), 2, 2).map_err(|e| format!("{e:?}"))?;
        assert!(view.attach(token, &Arc::downgrade(&own), CursorPolicy::Hidden));
        assert!(!view.resumed(token, next, &Arc::downgrade(&foreign)));
        let mut sink = crate::app_actions::AppActionSink::new(&own, host);
        assert_eq!(sink.handle(&foreign, &TouchCommand::Fit, true), ActionResult::Refused);
        assert_eq!(sink.handle(&own, &TouchCommand::Undo, true), ActionResult::Refused);
        assert!(view.snapshot(token).is_none());
        drop(view);
        assert_eq!(sink.handle(&own, &TouchCommand::CursorGone, true), ActionResult::Refused);
        assert_eq!(sink.host_mut().work(), HostWork::Outstanding);
        Ok(())
    }

    #[cfg(feature = "native-viewport")]
    #[test]
    #[ignore = "requires the serial editable GPU qualification slot"]
    fn real_canvas_cursor_and_lift_leave_history_with_the_core() -> Result<(), String> {
        use TouchCommand::*;
        let (factory, mut view) = channel();
        let host = factory.host();
        let session = CanvasSession::new(32, 24);
        let gpu = menrva_gpu::Gpu::headless().map_err(|e| format!("{e:?}"))?;
        session.use_gpu(gpu.clone());
        session.show_in(256, 192);
        session.fit_view();
        assert!(session.canvas_made());
        let (_owner, token) = CanvasInputOwner::new(session.clone(), 2, 2).map_err(|e| format!("{e:?}"))?;
        let policy =
            CursorPolicy::Contrast { pixels_per_point: 1., painting: true, hovering: true, pressing_from_afar: false };
        assert!(view.attach(token, &Arc::downgrade(&session), policy));
        let mut sink = crate::app_actions::AppActionSink::new(&session, host);
        let before = session.edits();
        for event in [Cursor { x: 64., y: 48. }, CursorGone, StrokeEnded] {
            assert_eq!(sink.handle(&session, &event, true), ActionResult::Applied);
        }
        let snapshot = view.snapshot(token).ok_or("missing action state")?;
        assert_eq!(snapshot.sequence, 3);
        assert_eq!(snapshot.stroke_ends, 1);
        assert!(!snapshot.cursor_visible);
        assert_eq!(session.edits(), before);
        assert_eq!(sink.host_mut().work(), HostWork::Settled);
        assert_eq!(gpu.errors(), 0);
        session.detach_window();
        session.release_canvas();
        Ok(())
    }
}
