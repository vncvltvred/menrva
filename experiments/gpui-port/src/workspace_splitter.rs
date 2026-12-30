//! Size adjustment for already-admitted workspace docks only. The existing
//! ShellLayout remains the sole default/visibility planner. No floating
//! windows, preference writes, artwork or native input ownership here.

use crate::layout::{DockedPanel, Layout, LayoutPlan, Panel, ShellLayout};

const CANVAS_MIN_W: u32 = 600;
const CANVAS_MIN_H: u32 = 400;
pub const KEY_STEP: u32 = 16;
/// Inside the dock's admitted extent, never an extra width/height charge.
pub const HANDLE: u32 = 12;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DockSide {
    Left,
    Right,
    Bottom,
}

impl DockSide {
    pub const ALL: [Self; 3] = [Self::Left, Self::Right, Self::Bottom];

    pub const fn key(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Right => "right",
            Self::Bottom => "bottom",
        }
    }

    fn dock(self, plan: LayoutPlan) -> Option<DockedPanel> {
        match self {
            Self::Left => plan.left,
            Self::Right => plan.right,
            Self::Bottom => plan.bottom,
        }
    }

    fn minimum(self) -> u32 {
        match self {
            Self::Left | Self::Right => 160,
            Self::Bottom => 48,
        }
    }

    fn maximum(self) -> u32 {
        match self {
            Self::Left | Self::Right => 640,
            Self::Bottom => 320,
        }
    }

    fn surplus(self, plan: LayoutPlan) -> u32 {
        match self {
            Self::Left | Self::Right => plan.canvas_width.saturating_sub(CANVAS_MIN_W),
            Self::Bottom => plan.canvas_height.saturating_sub(CANVAS_MIN_H),
        }
    }

    fn direction(self, delta: f64) -> f64 {
        match self {
            Self::Left => delta,
            Self::Right | Self::Bottom => -delta,
        }
    }

    fn apply(self, mut plan: LayoutPlan, extent: u32) -> LayoutPlan {
        if let Some(mut dock) = self.dock(plan) {
            let previous = dock.extent;
            dock.extent = extent;
            let resized = |canvas: u32| {
                if extent >= previous { canvas - (extent - previous) } else { canvas + (previous - extent) }
            };
            match self {
                Self::Left => {
                    plan.left = Some(dock);
                    plan.canvas_width = resized(plan.canvas_width);
                }
                Self::Right => {
                    plan.right = Some(dock);
                    plan.canvas_width = resized(plan.canvas_width);
                }
                Self::Bottom => {
                    plan.bottom = Some(dock);
                    plan.canvas_height = resized(plan.canvas_height);
                }
            }
        }
        plan
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DockTarget {
    pub side: DockSide,
    pub panel: Panel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SizePreference {
    pub target: DockTarget,
    pub extent: u32,
}

/// Requested sizes per layout/side/panel. The caller may keep one book per
/// preset. A Studio inspector switch or narrow drawer never loses another
/// panel's wish. Fixed capacity follows the closed semantic inventory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SizePreferences {
    pub layout: Layout,
    entries: [Option<SizePreference>; Panel::ALL.len() * DockSide::ALL.len()],
}

impl SizePreferences {
    pub const fn new(layout: Layout) -> Self {
        Self { layout, entries: [None; Panel::ALL.len() * DockSide::ALL.len()] }
    }

    fn index(target: DockTarget) -> Option<usize> {
        let panel = Panel::ALL.iter().position(|panel| *panel == target.panel)?;
        let side = DockSide::ALL.iter().position(|side| *side == target.side)?;
        Some(panel * DockSide::ALL.len() + side)
    }

    pub fn get(&self, target: DockTarget) -> Option<SizePreference> {
        Self::index(target).and_then(|index| self.entries.get(index)).copied().flatten()
    }

    /// Host may restore known typed preferences; projection independently
    /// bounds any extent and ignores destinations not admitted by the layout.
    pub fn set(&mut self, preference: SizePreference) {
        if let Some(slot) = Self::index(preference.target).and_then(|index| self.entries.get_mut(index)) {
            *slot = Some(preference);
        }
    }

    pub fn entries(&self) -> impl Iterator<Item = SizePreference> + '_ {
        self.entries.iter().copied().flatten()
    }

    fn for_dock(&self, side: DockSide, plan: LayoutPlan) -> Option<SizePreference> {
        let dock = side.dock(plan)?;
        self.get(DockTarget { side, panel: dock.panel })
    }
}

/// The host supplies fresh document, layout, and measured body generations.
/// A geometry generation changes on real external body/scale changes, not
/// for intermediate preview splits within that same measured body.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResizeStamp {
    pub document: u64,
    pub layout: u64,
    pub geometry: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResizeContext {
    pub stamp: ResizeStamp,
    pub shell: ShellLayout,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResizeBounds {
    pub target: DockTarget,
    pub minimum: u32,
    pub current: u32,
    pub maximum: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResizeError {
    WrongWorkspace,
    NotDocked,
    Busy,
    NotAdmitted,
    Stale,
    InvalidPosition,
    Exhausted,
}

fn bounds(plan: LayoutPlan, target: DockTarget) -> Result<ResizeBounds, ResizeError> {
    let side = target.side;
    let dock = side.dock(plan).filter(|dock| dock.panel == target.panel).ok_or(ResizeError::NotDocked)?;
    // The plan was derived from the default and earlier bounded adjustments.
    // Never reduce a side below its minimum or consume the canvas reserve.
    let minimum = side.minimum().min(dock.extent);
    let maximum = side.maximum().min(dock.extent.saturating_add(side.surplus(plan)));
    Ok(ResizeBounds { target, minimum, current: dock.extent, maximum })
}

impl ResizeContext {
    /// Authoritative default visibility first, then bounded wishes. Apply
    /// shrink requests before growth; ties resolve left/right/bottom for a
    /// deterministic projection. Latent wishes can re-expand when space
    /// returns; only the target preference is replaced by explicit resize.
    pub fn project(self, preferences: SizePreferences) -> Result<LayoutPlan, ResizeError> {
        if preferences.layout != self.shell.layout {
            return Err(ResizeError::WrongWorkspace);
        }
        let mut plan = self.shell.plan(self.width, self.height);
        for shrinking in [true, false] {
            for side in DockSide::ALL {
                let Some(preference) = preferences.for_dock(side, plan) else { continue };
                let limit = bounds(plan, preference.target)?;
                if (preference.extent < limit.current) == shrinking {
                    let extent = preference.extent.clamp(limit.minimum, limit.maximum);
                    plan = side.apply(plan, extent);
                }
            }
        }
        Ok(plan)
    }

    pub fn bounds(self, preferences: SizePreferences, target: DockTarget) -> Result<ResizeBounds, ResizeError> {
        bounds(self.project(preferences)?, target)
    }

    fn resize(
        self,
        mut preferences: SizePreferences,
        target: DockTarget,
        requested: u32,
    ) -> Result<ResizePreview, ResizeError> {
        let limit = self.bounds(preferences, target)?;
        let extent = requested.clamp(limit.minimum, limit.maximum);
        // Clamped no-effect movement must not rewrite a latent preference.
        if extent != limit.current {
            preferences.set(SizePreference { target, extent });
        }
        let plan = self.project(preferences)?;
        Ok(ResizePreview { context: self, target, preferences, plan })
    }

    /// An explicit focused keyboard/assistive step uses the same bounds.
    /// Caller must revalidate current context and focus/command ownership.
    pub fn step(
        self,
        preferences: SizePreferences,
        target: DockTarget,
        direction: Step,
        admitted: bool,
    ) -> Result<ResizeCommit, ResizeError> {
        if !admitted {
            return Err(ResizeError::NotAdmitted);
        }
        let limit = self.bounds(preferences, target)?;
        let requested = match direction {
            Step::Grow => limit.current.saturating_add(KEY_STEP),
            Step::Shrink => limit.current.saturating_sub(KEY_STEP),
        };
        self.resize(preferences, target, requested).map(ResizeCommit)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Grow,
    Shrink,
}

/// Transient geometry only; never publish or persist this while dragging.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResizePreview {
    pub context: ResizeContext,
    pub target: DockTarget,
    pub preferences: SizePreferences,
    pub plan: LayoutPlan,
}

/// Terminal resize receipt, not a persistence operation. Only a valid
/// release or admitted keyboard step produces it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResizeCommit(ResizePreview);

impl ResizeCommit {
    pub const fn projection(self) -> ResizePreview {
        self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResizeTicket {
    serial: u64,
    pointer: u64,
}

#[derive(Debug, Clone, Copy)]
struct Active {
    ticket: ResizeTicket,
    context: ResizeContext,
    preferences: SizePreferences,
    target: DockTarget,
    origin: f64,
    initial_extent: u32,
}

/// Gesture lease only. Host must hold the real window pointer route and
/// invoke cancel on focus loss, input cancellation or document replacement.
/// No overlay capture or parallel viewport pointer owner is installed here.
#[derive(Debug, Default)]
pub struct ResizeGesture {
    serial: u64,
    active: Option<Active>,
}

#[derive(Debug, Clone, Copy)]
pub struct BeginResize {
    pub context: ResizeContext,
    pub preferences: SizePreferences,
    pub target: DockTarget,
    pub pointer: u64,
    /// Window logical x for side docks, y for bottom.
    pub coordinate: f64,
    pub admitted: bool,
}

impl ResizeGesture {
    pub fn begin(&mut self, request: BeginResize) -> Result<ResizeTicket, ResizeError> {
        if self.active.is_some() {
            return Err(ResizeError::Busy);
        }
        if !request.admitted {
            return Err(ResizeError::NotAdmitted);
        }
        if !request.coordinate.is_finite() {
            return Err(ResizeError::InvalidPosition);
        }
        let limit = request.context.bounds(request.preferences, request.target)?;
        self.serial = self.serial.checked_add(1).ok_or(ResizeError::Exhausted)?;
        let ticket = ResizeTicket { serial: self.serial, pointer: request.pointer };
        self.active = Some(Active {
            ticket,
            context: request.context,
            preferences: request.preferences,
            target: request.target,
            origin: request.coordinate,
            initial_extent: limit.current,
        });
        Ok(ticket)
    }

    /// Captured move from the central host. Recompute from original anchor,
    /// not a previous rounded preview; stale foreign tickets cannot cancel
    /// a newer owner. A real context change cancels this gesture.
    pub fn preview(
        &mut self,
        ticket: ResizeTicket,
        pointer: u64,
        current: ResizeContext,
        coordinate: f64,
    ) -> Result<ResizePreview, ResizeError> {
        let active = self
            .active
            .filter(|active| active.ticket == ticket && ticket.pointer == pointer)
            .ok_or(ResizeError::Stale)?;
        if current != active.context {
            self.active = None;
            return Err(ResizeError::Stale);
        }
        let delta = coordinate - active.origin;
        if !coordinate.is_finite() || !delta.is_finite() {
            self.active = None;
            return Err(ResizeError::InvalidPosition);
        }
        let requested = f64::from(active.initial_extent) + active.target.side.direction(delta);
        let limit = current.bounds(active.preferences, active.target)?;
        let extent = requested.clamp(f64::from(limit.minimum), f64::from(limit.maximum)).round() as u32;
        current.resize(active.preferences, active.target, extent)
    }

    /// A valid terminal event consumes the lease; repeat release is stale.
    /// Wrong pointer/ticket leaves the actual live owner alone.
    pub fn release(
        &mut self,
        ticket: ResizeTicket,
        pointer: u64,
        current: ResizeContext,
        coordinate: f64,
    ) -> Result<ResizeCommit, ResizeError> {
        let result = self.preview(ticket, pointer, current, coordinate);
        if self.active.is_some_and(|active| active.ticket == ticket && ticket.pointer == pointer) {
            self.active = None;
        }
        result.map(ResizeCommit)
    }

    pub fn cancel(&mut self, ticket: ResizeTicket) -> bool {
        if self.active.is_some_and(|active| active.ticket == ticket) {
            self.active = None;
            true
        } else {
            false
        }
    }

    pub fn active(&self) -> bool {
        self.active.is_some()
    }
}

// --- Native presentation, compiled by the GPUI experiment ---
pub mod native {
    use super::*;
    use crate::{
        studio_theme::{ChromeTokens, EdgeRole, SurfaceRole},
        workspace_controls::Choice,
    };
    use gpui::{AccessibleAction, Context, MouseButton, Orientation, Role, Window, div, prelude::*, px, rgb};
    use std::rc::Rc;

    #[derive(Debug, Clone, Copy, PartialEq)]
    pub enum HandleEvent {
        Begin { context: ResizeContext, target: DockTarget, coordinate: f64 },
        Step { context: ResizeContext, target: DockTarget, direction: Step },
    }

    pub type Dispatch<T> = Rc<dyn Fn(&mut T, HandleEvent, &mut Window, &mut Context<T>)>;

    /// Mount inside the dock adjacent to the canvas, only for a genuine
    /// projected dock. This handle requests admission; central pointer/focus
    /// owner handles capture, event suppression, motion, release and cancel.
    /// Numeric accessibility steps use the same host-owned step route.
    pub fn handle<T: 'static>(
        context: ResizeContext,
        bounds: ResizeBounds,
        tokens: ChromeTokens,
        admitted: bool,
        dispatch: Dispatch<T>,
        cx: &Context<T>,
    ) -> impl IntoElement {
        handle_with_admission(context, bounds, tokens, admitted, admitted, dispatch, cx)
    }

    /// Split physical dragging from semantic increments. The latter must
    /// remain discoverable without a qualified mouse; dispatch still checks
    /// the host's live activation/focus authority.
    pub fn handle_with_admission<T: 'static>(
        context: ResizeContext,
        bounds: ResizeBounds,
        tokens: ChromeTokens,
        pointer_admitted: bool,
        semantic_admitted: bool,
        dispatch: Dispatch<T>,
        cx: &Context<T>,
    ) -> impl IntoElement {
        let side = bounds.target.side;
        let id = format!(
            "workspace-splitter-{}-{}-{}",
            context.shell.layout.key(),
            side.key(),
            Choice::Feature(bounds.target.panel).id()
        );
        let can_drag = pointer_admitted && bounds.maximum > bounds.minimum;
        let can_step = semantic_admitted && bounds.maximum > bounds.minimum;
        let can_resize = can_drag || can_step;
        let line_color = if can_resize { tokens.edge(EdgeRole::Control) } else { tokens.edge(EdgeRole::Decorative) };
        let mut line = div().bg(rgb(line_color.hex()));
        let mut element = div()
            .id(id.clone())
            .role(Role::Splitter)
            .accessibility_id(id)
            .aria_label(format!("Resize {} panel", bounds.target.panel.label()))
            .aria_description(if can_resize { "Resize panel in logical points" } else { "Panel resizing unavailable" })
            .aria_numeric_value(f64::from(bounds.current))
            .aria_min_numeric_value(f64::from(bounds.minimum))
            .aria_max_numeric_value(f64::from(bounds.maximum))
            .aria_numeric_value_step(f64::from(KEY_STEP))
            .aria_orientation(if side == DockSide::Bottom { Orientation::Horizontal } else { Orientation::Vertical })
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgb(tokens.surface(SurfaceRole::Panel).hex()));
        if side == DockSide::Bottom {
            line = line.h(px(2.0)).w_full();
            element = element.h(px(HANDLE as f32)).w_full();
        } else {
            line = line.w(px(2.0)).h_full();
            element = element.w(px(HANDLE as f32)).h_full();
        }
        if can_drag {
            let start = Rc::clone(&dispatch);
            element = if side == DockSide::Bottom { element.cursor_row_resize() } else { element.cursor_col_resize() };
            element = element.on_mouse_down(
                MouseButton::Left,
                cx.listener(move |view, event: &gpui::MouseDownEvent, window, cx| {
                    let value = if side == DockSide::Bottom { event.position.y } else { event.position.x };
                    start(
                        view,
                        HandleEvent::Begin { context, target: bounds.target, coordinate: f64::from(f32::from(value)) },
                        window,
                        cx,
                    );
                }),
            );
        }
        if can_step {
            for (available, action, direction) in [
                (bounds.current < bounds.maximum, AccessibleAction::Increment, Step::Grow),
                (bounds.current > bounds.minimum, AccessibleAction::Decrement, Step::Shrink),
            ] {
                if available {
                    let dispatch = Rc::clone(&dispatch);
                    let listener = cx.listener(move |view, _: &(), window, cx| {
                        dispatch(view, HandleEvent::Step { context, target: bounds.target, direction }, window, cx);
                    });
                    element = element.on_a11y_action(action, move |_, window, cx| listener(&(), window, cx));
                }
            }
        }
        element.child(line)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::Inspector;

    fn context(layout: Layout, width: u32, height: u32) -> ResizeContext {
        ResizeContext {
            stamp: ResizeStamp { document: 1, layout: 2, geometry: 3 },
            shell: ShellLayout { layout, inspector: Inspector::Layers },
            width,
            height,
        }
    }

    fn target(side: DockSide, panel: Panel) -> DockTarget {
        DockTarget { side, panel }
    }

    fn partition(plan: LayoutPlan, base: LayoutPlan, width: u32, height: u32) {
        assert_eq!(plan.rail_width, base.rail_width);
        assert_eq!(
            u64::from(plan.canvas_width)
                + u64::from(plan.rail_width)
                + u64::from(plan.left.map_or(0, |dock| dock.extent))
                + u64::from(plan.right.map_or(0, |dock| dock.extent)),
            u64::from(width)
        );
        assert_eq!(
            u64::from(plan.canvas_height) + u64::from(plan.bottom.map_or(0, |dock| dock.extent)),
            u64::from(height)
        );
        assert!(plan.canvas_width >= width.min(CANVAS_MIN_W));
        assert!(plan.canvas_height >= height.min(CANVAS_MIN_H));
        for side in DockSide::ALL {
            assert_eq!(side.dock(plan).map(|dock| dock.panel), side.dock(base).map(|dock| dock.panel));
            if let Some(dock) = side.dock(plan) {
                assert!(dock.extent >= side.minimum());
                assert!(dock.extent <= side.maximum());
            }
        }
    }

    #[test]
    fn all_ten_exact_defaults_and_extreme_wishes_keep_closed_partition() -> Result<(), ResizeError> {
        for layout in Layout::ALL {
            for inspector in Inspector::ALL {
                for width in [0, 1, 320, 599, 600, 655, 656, 975, 976, 1055, 1056, 1335, 1336, 1600, u32::MAX] {
                    for height in [0, 1, 399, 400, 471, 472, 547, 548, 800, u32::MAX] {
                        let mut ctx = context(layout, width, height);
                        ctx.shell.inspector = inspector;
                        let base = ctx.shell.plan(width, height);
                        let defaults = SizePreferences::new(layout);
                        assert_eq!(ctx.project(defaults)?, base);
                        for wanted in [0, 1, 200, 640, u32::MAX] {
                            let mut prefs = defaults;
                            for panel in Panel::ALL {
                                for side in DockSide::ALL {
                                    prefs.set(SizePreference { target: target(side, panel), extent: wanted });
                                }
                            }
                            let adjusted = ctx.project(prefs)?;
                            partition(adjusted, base, width, height);
                            assert_eq!(adjusted, ctx.project(prefs)?);
                            assert_eq!(ctx.shell, ShellLayout { layout, inspector });
                        }
                    }
                }
            }
        }
        Ok(())
    }

    #[test]
    fn narrow_drawers_and_studio_inspector_wishes_survive_without_reopening() -> Result<(), ResizeError> {
        let wide = context(Layout::Studio, 1600, 800);
        let panes = [target(DockSide::Right, Panel::Layers), target(DockSide::Right, Panel::Colour)];
        let mut prefs = SizePreferences::new(Layout::Studio);
        for (target, extent) in panes.into_iter().zip([500, 240]) {
            prefs.set(SizePreference { target, extent });
        }
        assert_eq!(prefs.entries().count(), 2);
        assert_eq!(wide.project(prefs)?.right.map(|dock| dock.extent), Some(500));
        let narrow = ResizeContext { width: 700, ..wide };
        assert_eq!(narrow.project(prefs)?.right, None);
        assert_eq!(narrow.bounds(prefs, target(DockSide::Right, Panel::Layers)), Err(ResizeError::NotDocked));
        let colour = ResizeContext { shell: ShellLayout { inspector: Inspector::Colour, ..wide.shell }, ..wide };
        assert_eq!(colour.project(prefs)?.right.map(|dock| dock.extent), Some(240));
        assert_eq!(wide.project(prefs)?.right.map(|dock| dock.extent), Some(500));
        assert_eq!(wide.project(SizePreferences::new(Layout::Canvas)), Err(ResizeError::WrongWorkspace));
        Ok(())
    }

    #[test]
    fn keyboard_steps_same_bounds_and_cannot_resize_hidden_panels() -> Result<(), ResizeError> {
        let ctx = context(Layout::Studio, 1000, 800);
        let prefs = SizePreferences::new(Layout::Studio);
        let target = target(DockSide::Right, Panel::Layers);
        let limit = ctx.bounds(prefs, target)?;
        let grow = ctx.step(prefs, target, Step::Grow, true)?.projection();
        assert_eq!(grow.plan.right.map(|dock| dock.extent), Some((limit.current + KEY_STEP).min(limit.maximum)));
        let shrink = ctx.step(grow.preferences, target, Step::Shrink, true)?.projection();
        assert_eq!(ctx.project(shrink.preferences)?, shrink.plan);
        assert_eq!(ctx.step(prefs, target, Step::Shrink, false), Err(ResizeError::NotAdmitted));
        let narrow = ResizeContext { width: 400, ..ctx };
        assert_eq!(narrow.step(prefs, target, Step::Grow, true), Err(ResizeError::NotDocked));
        Ok(())
    }

    fn request(ctx: ResizeContext, target: DockTarget, pointer: u64) -> BeginResize {
        BeginResize {
            context: ctx,
            preferences: SizePreferences::new(ctx.shell.layout),
            target,
            pointer,
            coordinate: 100.0,
            admitted: true,
        }
    }

    #[test]
    fn drag_directions_anchor_preview_and_terminal_receipt_match() -> Result<(), ResizeError> {
        for (layout, target, coordinate) in [
            (Layout::Studio, target(DockSide::Right, Panel::Layers), 60.0),
            (Layout::BrushMaterial, target(DockSide::Left, Panel::Brush), 140.0),
            (Layout::Animation, target(DockSide::Bottom, Panel::Animation), 60.0),
        ] {
            let ctx = context(layout, 1600, 800);
            let begin = request(ctx, target, 4);
            let initial = ctx.bounds(begin.preferences, target)?.current;
            let mut gesture = ResizeGesture::default();
            let ticket = gesture.begin(begin)?;
            let first = gesture.preview(ticket, 4, ctx, coordinate)?;
            assert_eq!(target.side.dock(first.plan).map(|dock| dock.extent), Some(initial + 40));
            let _ = gesture.preview(ticket, 4, ctx, 100.25)?;
            assert_eq!(gesture.preview(ticket, 4, ctx, coordinate)?, first);
            let terminal = gesture.release(ticket, 4, ctx, coordinate)?.projection();
            assert_eq!(terminal, first);
            assert_eq!(ctx.project(terminal.preferences)?, terminal.plan);
            assert_eq!(gesture.release(ticket, 4, ctx, coordinate), Err(ResizeError::Stale));
            assert!(!gesture.active());
        }
        Ok(())
    }

    #[test]
    fn cancel_stale_context_and_foreign_pointer_preserve_original_preferences() -> Result<(), ResizeError> {
        let ctx = context(Layout::LayersComposite, 1600, 800);
        let begin = request(ctx, target(DockSide::Right, Panel::Layers), 1);
        let original = ctx.project(begin.preferences)?;
        let mut gesture = ResizeGesture::default();
        let first = gesture.begin(begin)?;
        assert_eq!(gesture.begin(begin), Err(ResizeError::Busy));
        assert_eq!(gesture.preview(first, 2, ctx, 10.0), Err(ResizeError::Stale));
        assert!(gesture.active());
        assert_ne!(gesture.preview(first, 1, ctx, -100.0)?.plan, original);
        assert!(gesture.cancel(first));
        assert_eq!(ctx.project(begin.preferences)?, original);
        let second = gesture.begin(begin)?;
        assert!(!gesture.cancel(first));
        assert_eq!(gesture.release(first, 1, ctx, 10.0), Err(ResizeError::Stale));
        assert!(gesture.active());
        let replaced = ResizeContext { stamp: ResizeStamp { geometry: 4, ..ctx.stamp }, ..ctx };
        assert_eq!(gesture.preview(second, 1, replaced, 10.0), Err(ResizeError::Stale));
        assert!(!gesture.active());
        assert_eq!(gesture.release(second, 1, ctx, 10.0), Err(ResizeError::Stale));
        for replaced in [
            ResizeContext { stamp: ResizeStamp { document: 2, ..ctx.stamp }, ..ctx },
            ResizeContext { stamp: ResizeStamp { layout: 3, ..ctx.stamp }, ..ctx },
            ResizeContext { width: 1599, ..ctx },
        ] {
            let ticket = gesture.begin(begin)?;
            assert_eq!(gesture.preview(ticket, 1, replaced, 10.0), Err(ResizeError::Stale));
            assert!(!gesture.active());
        }
        Ok(())
    }

    #[test]
    fn extreme_drag_and_noop_preserve_bounds_and_latent_preferences() -> Result<(), ResizeError> {
        let ctx = context(Layout::Studio, 976, 800);
        let target = target(DockSide::Right, Panel::Layers);
        let mut begin = request(ctx, target, 7);
        begin.preferences.set(SizePreference { target, extent: u32::MAX });
        let mut gesture = ResizeGesture::default();
        let ticket = gesture.begin(begin)?;
        let terminal = gesture.release(ticket, 7, ctx, -1.0e100)?.projection();
        assert_eq!(terminal.preferences, begin.preferences);
        partition(terminal.plan, ctx.shell.plan(ctx.width, ctx.height), ctx.width, ctx.height);
        let ticket = gesture.begin(begin)?;
        assert_eq!(gesture.preview(ticket, 7, ctx, f64::NAN), Err(ResizeError::InvalidPosition));
        assert!(!gesture.active());
        let denied = BeginResize { admitted: false, ..begin };
        assert_eq!(gesture.begin(denied), Err(ResizeError::NotAdmitted));
        let invalid = BeginResize { coordinate: f64::INFINITY, ..begin };
        assert_eq!(gesture.begin(invalid), Err(ResizeError::InvalidPosition));
        Ok(())
    }
}
