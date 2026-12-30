//! The Studio shell's one workspace pointer lease. Existing dock controls only
//! request admission; the host supplies the current window/input authority.
//! No native capture installation, artwork operation or preference I/O here.

use crate::{
    dock_panel_host::{DockError, DockPlan, Slot},
    workspace_splitter::{
        BeginResize, DockSide, DockTarget, ResizeBounds, ResizeCommit, ResizeContext, ResizeError, ResizeGesture,
        ResizePreview, ResizeTicket, SizePreferences, Step,
    },
};
use std::num::NonZeroU64;

/// The host must prove this from its current window and input owner. Merely
/// having zero live contacts does not prove the document worker has drained.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorkspaceAdmission {
    pub window_active: bool,
    pub work_visible: bool,
    pub unmodal: bool,
    pub canvas_quiescent: bool,
}

impl WorkspaceAdmission {
    pub const fn ready(self) -> bool {
        self.window_active && self.work_visible && self.unmodal && self.canvas_quiescent
    }
}

/// A stream qualified by the central window owner, not by force, cursor shape
/// or the presence of a GPUI mouse event. A UI-only logical mouse stream is
/// permitted only when the host explicitly owns that route and prevents the
/// canvas/native pen route from admitting contacts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PointerRoute {
    IsolatedUiMouse(NonZeroU64),
    IdentifiedNativeMouse(NonZeroU64),
}

impl PointerRoute {
    fn pointer(self) -> u64 {
        match self {
            Self::IsolatedUiMouse(id) | Self::IdentifiedNativeMouse(id) => id.get(),
        }
    }
}

/// Logical window coordinates. No scale conversion or fabricated hardware time.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Position {
    pub x: f64,
    pub y: f64,
}

impl Position {
    fn coordinate(self, side: DockSide) -> f64 {
        if side == DockSide::Bottom { self.y } else { self.x }
    }

    fn valid(self) -> bool {
        self.x.is_finite() && self.y.is_finite()
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Press {
    /// Monotonic central dispatch serial, not a hardware timestamp. The
    /// window owner creates it once per actual primary-down dispatch.
    pub sequence: NonZeroU64,
    pub position: Position,
    pub first_focus_click: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Motion {
    PrimaryHeld(Position),
    PrimaryLost,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PointerError {
    StaleFrame,
    StalePress,
    Stale,
    Busy,
    NotAdmitted,
    Unqualified,
    FocusOnly,
    Cancelled,
    Resize(ResizeError),
    Dock(DockError),
}

impl From<ResizeError> for PointerError {
    fn from(error: ResizeError) -> Self {
        Self::Resize(error)
    }
}

impl From<DockError> for PointerError {
    fn from(error: DockError) -> Self {
        Self::Dock(error)
    }
}

/// Identity of the actual rendered handle. Never substitute the currently
/// rendered generation for a generation captured by an earlier callback.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HandleStamp {
    generation: u64,
    context: ResizeContext,
    target: DockTarget,
}

impl HandleStamp {
    pub const fn context(self) -> ResizeContext {
        self.context
    }

    pub const fn target(self) -> DockTarget {
        self.target
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Frame {
    generation: u64,
    context: ResizeContext,
    preferences: SizePreferences,
}

/// Identity of one admitted primary press, distinct from a rendered handle.
/// New preview frames do not invalidate a live lease. Foreign/stale callbacks
/// cannot cancel or consume a later lease.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PointerLease {
    ticket: ResizeTicket,
    route: PointerRoute,
}

#[derive(Debug, Clone, Copy)]
struct Active {
    lease: PointerLease,
    context: ResizeContext,
    preferences: SizePreferences,
    target: DockTarget,
    preview: Option<ResizePreview>,
}

/// A terminal receipt authorizes only an in-memory replacement of the exact
/// original layout's size book. It does not call WorkspacePrefs or save a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CompletedResize {
    context: ResizeContext,
    original: SizePreferences,
    commit: ResizeCommit,
}

impl CompletedResize {
    pub const fn context(self) -> ResizeContext {
        self.context
    }

    pub const fn target(self) -> DockTarget {
        self.commit.projection().target
    }

    /// Recheck the current owner and entire original size book before applying
    /// a terminal pointer/keyboard receipt. No-effect and repeated publication
    /// are not writes. The shell can expose the existing explicit Save sizes
    /// control after applying a changed book.
    pub fn apply(self, current: ResizeContext, preferences: &mut SizePreferences) -> Result<bool, PointerError> {
        if current != self.context || *preferences != self.original {
            return Err(PointerError::Stale);
        }
        let projected = self.commit.projection();
        DockPlan::for_preview(current, projected)?;
        if *preferences == projected.preferences {
            return Ok(false);
        }
        *preferences = projected.preferences;
        Ok(true)
    }
}

#[derive(Debug, Default)]
pub struct WorkspacePointerOwner {
    frame: Option<Frame>,
    last_frame: u64,
    last_press: u64,
    gesture: ResizeGesture,
    active: Option<Active>,
}

impl WorkspacePointerOwner {
    /// Register the exact base plan for this render, not preview preferences.
    /// Return true if a real context/book change retired an active pointer.
    /// Call once per actual frame; an out-of-order registration cannot retire
    /// a new lease. The host releases its route and keeps canvas admission
    /// closed until its existing geometry/quiescence barrier finishes.
    pub fn publish_frame(
        &mut self,
        generation: u64,
        context: ResizeContext,
        preferences: SizePreferences,
    ) -> Result<bool, PointerError> {
        if generation <= self.last_frame {
            return Err(PointerError::StaleFrame);
        }
        self.last_frame = generation;
        if let Err(error) = DockPlan::for_preferences(context, preferences) {
            self.clear_frame();
            return Err(error.into());
        }
        let cancelled =
            self.active.is_some_and(|a| a.context != context || a.preferences != preferences) && self.cancel_current();
        self.frame = Some(Frame { generation, context, preferences });
        Ok(cancelled)
    }

    /// Invalidate rendered handles when leaving Work/losing the active
    /// window. Keep the generation watermark, so old closures stay stale.
    pub fn clear_frame(&mut self) -> bool {
        self.frame = None;
        self.cancel_current()
    }

    pub fn handle(&self, target: DockTarget) -> Result<(HandleStamp, ResizeBounds), PointerError> {
        let f = self.frame.ok_or(PointerError::StaleFrame)?;
        // Accessibility's displayed value follows the transient plan while
        // admission remains tied to the committed base book and frame.
        let shown = self.active.and_then(|a| a.preview).map_or(f.preferences, |p| p.preferences);
        let bounds = f.context.bounds(shown, target)?;
        Ok((HandleStamp { generation: f.generation, context: f.context, target }, bounds))
    }

    fn matches_handle(
        &self,
        handle: HandleStamp,
        current: ResizeContext,
        preferences: SizePreferences,
    ) -> Result<ResizeBounds, PointerError> {
        let frame = self.frame.ok_or(PointerError::StaleFrame)?;
        if handle.generation != frame.generation
            || handle.context != frame.context
            || current != frame.context
            || preferences != frame.preferences
        {
            return Err(PointerError::StaleFrame);
        }
        let plan = DockPlan::for_preferences(current, preferences)?;
        if plan.slot(Slot::Dock(handle.target)).is_none() {
            return Err(PointerError::Resize(ResizeError::NotDocked));
        }
        Ok(current.bounds(preferences, handle.target)?)
    }

    /// A hit-tested, current native handle must be paired with the actual
    /// central primary press (including first-focus-click classification).
    /// No source/route is inferred from a GUI callback. A held lease is
    /// never replaced by a second down or a stale callback.
    pub fn begin(
        &mut self,
        handle: HandleStamp,
        current: ResizeContext,
        preferences: SizePreferences,
        admission: WorkspaceAdmission,
        route: Option<PointerRoute>,
        press: Press,
    ) -> Result<PointerLease, PointerError> {
        let sequence = press.sequence.get();
        if sequence <= self.last_press {
            return Err(PointerError::StalePress);
        }
        if self.active.is_some() {
            // Consume even a new, rejected press while a lease is held; it
            // must not acquire the splitter on delayed delivery after lift.
            self.last_press = sequence;
            return Err(PointerError::Busy);
        }
        let bounds = self.matches_handle(handle, current, preferences)?;
        self.last_press = sequence;
        if !admission.ready() || bounds.maximum == bounds.minimum {
            return Err(PointerError::NotAdmitted);
        }
        if press.first_focus_click {
            return Err(PointerError::FocusOnly);
        }
        let route = route.ok_or(PointerError::Unqualified)?;
        if !press.position.valid() {
            return Err(ResizeError::InvalidPosition.into());
        }
        let ticket = self.gesture.begin(BeginResize {
            context: current,
            preferences,
            target: handle.target,
            pointer: route.pointer(),
            coordinate: press.position.coordinate(handle.target.side),
            admitted: true,
        })?;
        let lease = PointerLease { ticket, route };
        self.active = Some(Active { lease, context: current, preferences, target: handle.target, preview: None });
        Ok(lease)
    }

    pub fn active_lease(&self) -> Option<PointerLease> {
        self.active.map(|a| a.lease)
    }

    /// Wired into the host's central pointer/viewport admission, not a second
    /// capture source. After release the host must still retire stale viewport
    /// coordinates before reopening canvas input.
    pub fn blocks_canvas(&self) -> bool {
        self.active.is_some()
    }

    fn check(
        &mut self,
        lease: PointerLease,
        route: PointerRoute,
        context: ResizeContext,
        preferences: SizePreferences,
        admission: WorkspaceAdmission,
    ) -> Result<Active, PointerError> {
        let active = self.active.filter(|a| a.lease == lease && a.lease.route == route).ok_or(PointerError::Stale)?;
        if !admission.ready() {
            self.cancel(lease);
            return Err(PointerError::NotAdmitted);
        }
        if context != active.context || preferences != active.preferences {
            self.cancel(lease);
            return Err(PointerError::Stale);
        }
        Ok(active)
    }

    pub fn moved(
        &mut self,
        lease: PointerLease,
        route: PointerRoute,
        context: ResizeContext,
        preferences: SizePreferences,
        admission: WorkspaceAdmission,
        motion: Motion,
    ) -> Result<ResizePreview, PointerError> {
        let active = self.check(lease, route, context, preferences, admission)?;
        let Motion::PrimaryHeld(position) = motion else {
            self.cancel(lease);
            return Err(PointerError::Cancelled);
        };
        if !position.valid() {
            self.cancel(lease);
            return Err(ResizeError::InvalidPosition.into());
        }
        let result =
            self.gesture.preview(lease.ticket, route.pointer(), context, position.coordinate(active.target.side));
        let preview = match result {
            Ok(preview) => preview,
            Err(error) => {
                self.cancel(lease);
                return Err(error.into());
            }
        };
        if let Some(active) = self.active.as_mut() {
            active.preview = Some(preview);
        }
        Ok(preview)
    }

    /// The native host renders only this checked projection; no copy of the
    /// preview book becomes committed settings during movement.
    pub fn display_plan(&self, context: ResizeContext, preferences: SizePreferences) -> Result<DockPlan, PointerError> {
        if let Some(active) = self.active {
            if context != active.context || preferences != active.preferences {
                return Err(PointerError::Stale);
            }
            if let Some(preview) = active.preview {
                return Ok(DockPlan::for_preview(context, preview)?);
            }
        }
        Ok(DockPlan::for_preferences(context, preferences)?)
    }

    /// Only a real primary release belonging to this lease can form a
    /// terminal receipt. Lost button, window exit or capture loss cancels.
    pub fn release(
        &mut self,
        lease: PointerLease,
        route: PointerRoute,
        context: ResizeContext,
        preferences: SizePreferences,
        admission: WorkspaceAdmission,
        position: Position,
    ) -> Result<CompletedResize, PointerError> {
        let active = self.check(lease, route, context, preferences, admission)?;
        if !position.valid() {
            self.cancel(lease);
            return Err(ResizeError::InvalidPosition.into());
        }
        let result =
            self.gesture.release(lease.ticket, route.pointer(), context, position.coordinate(active.target.side));
        self.active = None;
        Ok(CompletedResize { context, original: preferences, commit: result? })
    }

    /// A stale per-pointer cancellation cannot affect a subsequent drag.
    pub fn cancel(&mut self, lease: PointerLease) -> bool {
        if self.active.is_some_and(|a| a.lease == lease) {
            let _ = self.gesture.cancel(lease.ticket);
            self.active = None;
            true
        } else {
            false
        }
    }

    /// Central window lifecycle cancellation (focus loss, prompt, modal,
    /// geometry generation, device loss). Never use this for stale callbacks.
    pub fn cancel_current(&mut self) -> bool {
        self.active_lease().is_some_and(|lease| self.cancel(lease))
    }

    /// Keyboard/AT alternative with exactly the same terminal receipt and
    /// resize bounds. Host checks current focus/accessibility activation.
    pub fn step(
        &self,
        handle: HandleStamp,
        current: ResizeContext,
        preferences: SizePreferences,
        admission: WorkspaceAdmission,
        activation_qualified: bool,
        direction: Step,
    ) -> Result<CompletedResize, PointerError> {
        if self.active.is_some() {
            return Err(PointerError::Busy);
        }
        self.matches_handle(handle, current, preferences)?;
        if !admission.ready() || !activation_qualified {
            return Err(PointerError::NotAdmitted);
        }
        let commit = current.step(preferences, handle.target, direction, true)?;
        Ok(CompletedResize { context: current, original: preferences, commit })
    }
}

/// Source-reviewed GPUI event conversions, intentionally not an independent
/// event registration or device discriminator. The central window pointer
/// owner supplies a separately qualified route and the live lease.
pub mod native {
    use super::*;
    use crate::workspace_splitter::native::HandleEvent;
    use gpui::{MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point};

    fn position(point: Point<Pixels>) -> Position {
        Position { x: f64::from(f32::from(point.x)), y: f64::from(f32::from(point.y)) }
    }

    pub fn primary_press(event: &MouseDownEvent, sequence: NonZeroU64) -> Option<Press> {
        (event.button == MouseButton::Left).then_some(Press {
            sequence,
            position: position(event.position),
            first_focus_click: event.first_mouse,
        })
    }

    pub fn motion(event: &MouseMoveEvent) -> Motion {
        if event.pressed_button == Some(MouseButton::Left) {
            Motion::PrimaryHeld(position(event.position))
        } else {
            Motion::PrimaryLost
        }
    }

    pub fn primary_release(event: &MouseUpEvent) -> Option<Position> {
        (event.button == MouseButton::Left).then_some(position(event.position))
    }

    /// Pair the existing hit-tested handle request with a press retained only
    /// for that same synchronous central window dispatch. The handle's old
    /// callback drops first_mouse and must not manufacture it from focus.
    pub fn handle_press(handle: HandleStamp, event: HandleEvent, press: Press) -> Option<Press> {
        match event {
            HandleEvent::Begin { context, target, coordinate }
                if context == handle.context()
                    && target == handle.target()
                    && coordinate == press.position.coordinate(target.side) =>
            {
                Some(press)
            }
            _ => None,
        }
    }

    pub fn handle_step(handle: HandleStamp, event: HandleEvent) -> Option<Step> {
        match event {
            HandleEvent::Step { context, target, direction }
                if context == handle.context() && target == handle.target() =>
            {
                Some(direction)
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        layout::{Inspector, Layout, Panel, ShellLayout},
        workspace_splitter::{ResizeStamp, SizePreference},
    };

    type Check<T = ()> = Result<T, Box<dyn std::error::Error>>;
    fn checked<T, E: std::fmt::Debug>(result: Result<T, E>) -> Check<T> {
        result.map_err(|error| format!("{error:?}").into())
    }

    const READY: WorkspaceAdmission =
        WorkspaceAdmission { window_active: true, work_visible: true, unmodal: true, canvas_quiescent: true };
    const MOUSE: PointerRoute = PointerRoute::IsolatedUiMouse(NonZeroU64::MIN);
    const NATIVE: PointerRoute = PointerRoute::IdentifiedNativeMouse(NonZeroU64::MIN);
    const PRESS: Press =
        Press { sequence: NonZeroU64::MIN, position: Position { x: 500., y: 450. }, first_focus_click: false };

    fn press(offset: u64) -> Press {
        Press { sequence: NonZeroU64::MIN.saturating_add(offset), ..PRESS }
    }
    const RIGHT: DockTarget = DockTarget { side: DockSide::Right, panel: Panel::Layers };

    fn context(layout: Layout, inspector: Inspector, width: u32, height: u32) -> ResizeContext {
        ResizeContext {
            stamp: ResizeStamp { document: 1, layout: 2, geometry: 3 },
            shell: ShellLayout { layout, inspector },
            width,
            height,
        }
    }

    fn studio() -> ResizeContext {
        context(Layout::Studio, Inspector::Layers, 1600, 900)
    }

    fn started() -> Check<(WorkspacePointerOwner, ResizeContext, SizePreferences, PointerLease)> {
        let c = studio();
        let book = SizePreferences::new(c.shell.layout);
        let mut owner = WorkspacePointerOwner::default();
        assert!(!checked(owner.publish_frame(1, c, book))?);
        let (handle, _) = checked(owner.handle(RIGHT))?;
        let lease = checked(owner.begin(handle, c, book, READY, Some(MOUSE), PRESS))?;
        Ok((owner, c, book, lease))
    }

    #[test]
    fn all_admitted_docks_use_original_anchor_and_preserve_canvas_partition() -> Check {
        let mut tested = 0;
        for layout in Layout::ALL {
            for inspector in Inspector::ALL {
                let c = context(layout, inspector, 2000, 1000);
                let original = SizePreferences::new(layout);
                let base = checked(DockPlan::for_preferences(c, original))?;
                for slot in base.slots() {
                    let Slot::Dock(target) = slot.slot else { continue };
                    tested += 1;
                    let mut owner = WorkspacePointerOwner::default();
                    checked(owner.publish_frame(1, c, original))?;
                    let (h, bounds) = checked(owner.handle(target))?;
                    let lease = checked(owner.begin(h, c, original, READY, Some(MOUSE), PRESS))?;
                    let direction = if target.side == DockSide::Left { 1. } else { -1. };
                    let limit = Position { x: 500. + direction * 10000., y: 450. + direction * 10000. };
                    let first = checked(owner.moved(lease, MOUSE, c, original, READY, Motion::PrimaryHeld(limit)))?;
                    assert_eq!(checked(owner.handle(target))?.1.current, bounds.maximum);
                    assert_eq!(checked(owner.display_plan(c, original))?.layout_plan(), first.plan);
                    assert!(first.plan.canvas_width >= 600 && first.plan.canvas_height >= 400);
                    let near = Position { x: 500. + direction * 8., y: 450. + direction * 8. };
                    let second = checked(owner.moved(lease, MOUSE, c, original, READY, Motion::PrimaryHeld(near)))?;
                    assert_eq!(checked(owner.handle(target))?.1.current, bounds.current + 8);
                    assert_eq!(checked(owner.display_plan(c, original))?.layout_plan(), second.plan);
                    assert_eq!(second.preferences.entries().count(), 1);
                    assert_eq!(second.preferences.get(target).map(|p| p.extent), Some(bounds.current + 8));
                    // Release anywhere in the captured window, not only on the
                    // moving handle, recomputes from the original anchor.
                    let receipt = checked(owner.release(lease, MOUSE, c, original, READY, limit))?;
                    assert!(!owner.blocks_canvas());
                    assert!(owner.release(lease, MOUSE, c, original, READY, limit).is_err());
                    let mut current = original;
                    assert!(checked(receipt.apply(c, &mut current))?);
                    assert_eq!(current.get(target).map(|p| p.extent), Some(bounds.maximum));
                    assert_eq!(current.entries().count(), 1);
                    let snapshot = current;
                    assert_eq!(receipt.apply(c, &mut current), Err(PointerError::Stale));
                    assert_eq!(current, snapshot);
                }
                if layout == Layout::Canvas {
                    assert_eq!(base.slots().len(), 1);
                }
            }
        }
        assert!(tested >= 30);
        Ok(())
    }

    #[test]
    fn preview_rerenders_retain_lease_but_old_handles_and_foreign_pointers_do_not() -> Check {
        let (mut owner, c, book, lease) = started()?;
        let (old_handle, _) = checked(owner.handle(RIGHT))?;
        let point = Position { x: 450., y: 450. };
        checked(owner.moved(lease, MOUSE, c, book, READY, Motion::PrimaryHeld(point)))?;
        assert!(!checked(owner.publish_frame(2, c, book))?);
        assert!(owner.blocks_canvas());
        assert_eq!(owner.publish_frame(1, c, book), Err(PointerError::StaleFrame));
        assert_eq!(owner.active_lease(), Some(lease));
        // Same numeric device ID on a different route is not this stream.
        assert_eq!(owner.release(lease, NATIVE, c, book, READY, point), Err(PointerError::Stale));
        assert!(owner.blocks_canvas());
        assert_eq!(owner.begin(old_handle, c, book, READY, Some(MOUSE), press(1)), Err(PointerError::Busy));
        assert!(owner.cancel(lease));
        assert_eq!(owner.begin(old_handle, c, book, READY, Some(MOUSE), press(1)), Err(PointerError::StalePress));
        assert_eq!(owner.begin(old_handle, c, book, READY, Some(MOUSE), press(2)), Err(PointerError::StaleFrame));
        let (new_handle, _) = checked(owner.handle(RIGHT))?;
        let new = checked(owner.begin(new_handle, c, book, READY, Some(MOUSE), press(3)))?;
        assert_ne!(new, lease);
        assert!(!owner.cancel(lease));
        assert_eq!(owner.moved(lease, MOUSE, c, book, READY, Motion::PrimaryHeld(point)), Err(PointerError::Stale));
        assert_eq!(owner.active_lease(), Some(new));
        assert!(owner.clear_frame());
        assert_eq!(owner.handle(RIGHT), Err(PointerError::StaleFrame));
        assert_eq!(owner.publish_frame(2, c, book), Err(PointerError::StaleFrame));
        Ok(())
    }

    #[test]
    fn focus_only_unqualified_busy_canvas_and_narrow_drawers_are_not_admitted() -> Check {
        let c = studio();
        let book = SizePreferences::new(c.shell.layout);
        let mut owner = WorkspacePointerOwner::default();
        checked(owner.publish_frame(1, c, book))?;
        let (handle, _) = checked(owner.handle(RIGHT))?;
        for (index, admission) in [
            WorkspaceAdmission { window_active: false, ..READY },
            WorkspaceAdmission { work_visible: false, ..READY },
            WorkspaceAdmission { unmodal: false, ..READY },
            WorkspaceAdmission { canvas_quiescent: false, ..READY },
        ]
        .into_iter()
        .enumerate()
        {
            assert_eq!(
                owner.begin(handle, c, book, admission, Some(MOUSE), press(index as u64)),
                Err(PointerError::NotAdmitted)
            );
        }
        assert_eq!(owner.begin(handle, c, book, READY, None, press(4)), Err(PointerError::Unqualified));
        assert_eq!(
            owner.begin(handle, c, book, READY, Some(MOUSE), Press { first_focus_click: true, ..press(5) }),
            Err(PointerError::FocusOnly)
        );
        assert_eq!(owner.begin(handle, c, book, READY, Some(MOUSE), press(5)), Err(PointerError::StalePress));
        assert!(!owner.blocks_canvas());
        let narrow = context(Layout::Studio, Inspector::Layers, 320, 200);
        checked(owner.publish_frame(2, narrow, book))?;
        assert_eq!(owner.handle(RIGHT), Err(PointerError::Resize(ResizeError::NotDocked)));
        assert_eq!(owner.begin(handle, narrow, book, READY, Some(MOUSE), press(6)), Err(PointerError::StaleFrame));
        assert_eq!(checked(owner.display_plan(narrow, book))?.slots().len(), 1);
        Ok(())
    }

    #[test]
    fn lost_primary_focus_nonfinite_or_real_context_change_discards_preview() -> Check {
        for cause in 0..7 {
            let (mut owner, c, book, lease) = started()?;
            let point = Position { x: 450., y: 450. };
            checked(owner.moved(lease, MOUSE, c, book, READY, Motion::PrimaryHeld(point)))?;
            match cause {
                0 => {
                    assert_eq!(
                        owner.moved(lease, MOUSE, c, book, READY, Motion::PrimaryLost),
                        Err(PointerError::Cancelled)
                    );
                }
                1 => {
                    let focus = WorkspaceAdmission { window_active: false, ..READY };
                    assert_eq!(owner.release(lease, MOUSE, c, book, focus, point), Err(PointerError::NotAdmitted));
                }
                2 => {
                    let invalid = Position { x: point.x, y: f64::NAN };
                    assert_eq!(
                        owner.moved(lease, MOUSE, c, book, READY, Motion::PrimaryHeld(invalid)),
                        Err(PointerError::Resize(ResizeError::InvalidPosition))
                    );
                }
                3..=5 => {
                    let mut changed = c;
                    match cause {
                        3 => changed.stamp.document += 1,
                        4 => changed.stamp.layout += 1,
                        _ => changed.stamp.geometry += 1,
                    }
                    assert!(checked(owner.publish_frame(2, changed, book))?);
                }
                _ => {
                    let mut changed = book;
                    changed.set(SizePreference { target: RIGHT, extent: 280 });
                    assert_eq!(owner.release(lease, MOUSE, c, changed, READY, point), Err(PointerError::Stale));
                }
            }
            assert!(!owner.blocks_canvas());
            assert_eq!(owner.release(lease, MOUSE, c, book, READY, point), Err(PointerError::Stale));
            assert_eq!(checked(owner.display_plan(c, book))?, checked(DockPlan::for_preferences(c, book))?);
        }
        let (mut owner, c, _, _) = started()?;
        assert!(owner.publish_frame(2, c, SizePreferences::new(Layout::Canvas)).is_err());
        assert!(!owner.blocks_canvas());
        assert_eq!(owner.handle(RIGHT), Err(PointerError::StaleFrame));
        assert_eq!(owner.publish_frame(2, c, SizePreferences::new(Layout::Studio)), Err(PointerError::StaleFrame));
        Ok(())
    }

    #[test]
    fn same_visible_plan_does_not_admit_a_changed_hidden_book_or_publish_no_motion() -> Check {
        let (mut owner, c, book, lease) = started()?;
        let mut hidden = book;
        hidden.set(SizePreference { target: DockTarget { side: DockSide::Right, panel: Panel::Brush }, extent: 225 });
        assert_eq!(checked(c.project(book))?, checked(c.project(hidden))?);
        assert!(checked(owner.publish_frame(2, c, hidden))?);
        assert!(!owner.blocks_canvas());
        assert_eq!(owner.release(lease, MOUSE, c, hidden, READY, PRESS.position), Err(PointerError::Stale));
        let (h, _) = checked(owner.handle(RIGHT))?;
        assert_eq!(owner.begin(h, c, book, READY, Some(MOUSE), press(1)), Err(PointerError::StaleFrame));
        let lease = checked(owner.begin(h, c, hidden, READY, Some(MOUSE), press(2)))?;
        let receipt = checked(owner.release(lease, MOUSE, c, hidden, READY, PRESS.position))?;
        let before = hidden;
        assert!(!checked(receipt.apply(c, &mut hidden))?);
        assert_eq!(before, hidden);
        Ok(())
    }

    #[test]
    fn keyboard_steps_recheck_activation_and_terminal_book_never_write_preferences() -> Check {
        use crate::workspace_prefs::WorkspacePrefs;
        use std::{
            fs,
            path::PathBuf,
            sync::atomic::{AtomicU64, Ordering},
        };
        static NONCE: AtomicU64 = AtomicU64::new(0);
        struct Scratch(PathBuf);
        impl Drop for Scratch {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let scratch = Scratch(std::env::temp_dir().join(format!(
            "gpui-pointer-{}-{}",
            std::process::id(),
            NONCE.fetch_add(1, Ordering::Relaxed)
        )));
        fs::create_dir(&scratch.0)?;
        fs::write(scratch.0.join("artwork-sentinel"), b"unchanged")?;
        let mut prefs = WorkspacePrefs::load(&scratch.0)?;
        let (mut owner, c, book, lease) = started()?;
        let (handle, _) = checked(owner.handle(RIGHT))?;
        assert_eq!(owner.step(handle, c, book, READY, true, Step::Grow), Err(PointerError::Busy));
        checked(owner.moved(lease, MOUSE, c, book, READY, Motion::PrimaryHeld(Position { x: 450., y: 450. })))?;
        assert_eq!(fs::read_dir(&scratch.0)?.count(), 1);
        assert!(owner.cancel(lease));
        assert_eq!(owner.step(handle, c, book, READY, false, Step::Grow), Err(PointerError::NotAdmitted));
        let receipt = checked(owner.step(handle, c, book, READY, true, Step::Grow))?;
        let mut wrong = book;
        wrong.set(SizePreference { target: RIGHT, extent: 300 });
        assert_eq!(receipt.apply(c, &mut wrong), Err(PointerError::Stale));
        assert_eq!(wrong.get(RIGHT).map(|p| p.extent), Some(300));
        let mut current = book;
        assert!(checked(receipt.apply(c, &mut current))?);
        assert_eq!(current.get(RIGHT).map(|p| p.extent), Some(336));
        assert_eq!(fs::read_dir(&scratch.0)?.count(), 1);
        // Explicit existing preference publication is an independent action.
        assert!(prefs.save_sizes(current)?.is_some());
        assert_eq!(WorkspacePrefs::load(&scratch.0)?.sizes(c.shell.layout), current);
        assert_eq!(prefs.save_sizes(current)?, None);
        assert_eq!(fs::read(scratch.0.join("artwork-sentinel"))?, b"unchanged");
        assert_eq!(fs::read_dir(&scratch.0)?.count(), 2);
        Ok(())
    }

    #[test]
    fn actual_native_input_cancellation_precedes_splitter_admission_even_after_contact_count_is_zero() -> Check {
        use crate::{
            input_bridge::{Command, ContactKey, Focus, Hit},
            native_input::{Device, NativeInput, Point, Route, Tool},
            viewport::{Geometry, LogicalRect, TargetLimits},
        };
        let mut input = checked(NativeInput::new(Route::NativeOnly))?;
        let geometry = checked(Geometry::new(
            LogicalRect { left: 0., top: 0., width: 800., height: 600. },
            1.,
            TargetLimits { max_edge: 2048, max_bytes: 16 * 1024 * 1024 },
        ))?;
        checked(input.set_geometry(Some(geometry)))?;
        checked(input.set_focus(Focus::Canvas))?;
        let device = Device { slot: ContactKey { device: 5, contact: 7 }, tool: Tool::PrimaryMouse };
        let p = Point { x: 100., y: 100., time: std::time::Duration::from_millis(1) };
        let epoch = input.epoch();
        let (capture, _) = checked(input.down(epoch, device, Hit::Canvas, p))?;
        let c = studio();
        let book = SizePreferences::new(c.shell.layout);
        let mut owner = WorkspacePointerOwner::default();
        checked(owner.publish_frame(1, c, book))?;
        let (handle, _) = checked(owner.handle(RIGHT))?;
        let pending = WorkspaceAdmission { canvas_quiescent: false, ..READY };
        assert_eq!(input.count(), 1);
        assert_eq!(owner.begin(handle, c, book, pending, Some(MOUSE), PRESS), Err(PointerError::NotAdmitted));
        assert_eq!(checked(input.set_focus(Focus::Inactive))?, Some(Command::CancelAll));
        assert_eq!(input.count(), 0);
        // The worker's cancellation barrier is still pending, despite the
        // local contact count being zero. The host does not publish READY.
        assert_eq!(owner.begin(handle, c, book, pending, Some(MOUSE), press(1)), Err(PointerError::NotAdmitted));
        assert!(input.up(capture, device, None).is_err());
        // Once the simulated host acknowledges the barrier, the model may
        // admit one UI pointer, with the native input owner still inactive.
        // Rejected physical presses do not become admitted when readiness
        // changes; the user must produce a new real press.
        assert_eq!(owner.begin(handle, c, book, READY, Some(MOUSE), press(1)), Err(PointerError::StalePress));
        let lease = checked(owner.begin(handle, c, book, READY, Some(MOUSE), press(2)))?;
        assert!(owner.blocks_canvas());
        assert!(input.down(input.epoch(), device, Hit::Canvas, p).is_err());
        assert!(owner.cancel(lease));
        Ok(())
    }
}
