//! A checked presentation of the already-authoritative layout and splitter
//! plan. The shell retains document, content, viewport, focus, drawer,
//! pointer capture and preferences ownership.

use crate::{
    layout::{LayoutPlan, Panel},
    workspace_splitter::{DockSide, DockTarget, HANDLE, ResizeContext, ResizeError, ResizePreview, SizePreferences},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slot {
    ToolsRail,
    Dock(DockTarget),
    Canvas,
}

impl Slot {
    pub fn panel(self) -> Option<Panel> {
        match self {
            Self::ToolsRail => Some(Panel::Tools),
            Self::Dock(target) => Some(target.panel),
            Self::Canvas => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self.panel() {
            Some(panel) => panel.label(),
            None => "Canvas",
        }
    }
}

/// Relative logical body coordinates, not physical target pixels or native
/// absolute bounds. The actual viewport owner must measure native bounds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SlotRect {
    pub left: u32,
    pub top: u32,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SlotRequest {
    pub slot: Slot,
    pub bounds: SlotRect,
}

impl SlotRequest {
    /// A real supplied splitter is budgeted *inside* the admitted dock.
    /// Nothing is added to the canvas partition or a non-dock slot.
    pub fn content_bounds(self, with_handle: bool) -> SlotRect {
        if !with_handle {
            return self.bounds;
        }
        let Slot::Dock(target) = self.slot else { return self.bounds };
        let mut rect = self.bounds;
        match target.side {
            DockSide::Left => rect.width = rect.width.saturating_sub(HANDLE),
            DockSide::Right => {
                let taken = rect.width.min(HANDLE);
                rect.left = rect.left.saturating_add(taken);
                rect.width -= taken;
            }
            DockSide::Bottom => {
                let taken = rect.height.min(HANDLE);
                rect.top = rect.top.saturating_add(taken);
                rect.height -= taken;
            }
        }
        rect
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DockError {
    Projection(ResizeError),
    InvalidPartition,
    ChangedDockIdentity,
    DuplicatePanel,
    StalePreview,
    MissingSlot(Slot),
}

impl From<ResizeError> for DockError {
    fn from(error: ResizeError) -> Self {
        Self::Projection(error)
    }
}

/// Constructed only from the current exact default or splitter projection.
/// Private fields prevent a caller from injecting an arbitrary inventory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DockPlan {
    context: ResizeContext,
    plan: LayoutPlan,
    slots: Vec<SlotRequest>,
}

fn validate_partition(context: ResizeContext, plan: LayoutPlan) -> Result<(), DockError> {
    let default = context.shell.plan(context.width, context.height);
    if plan.rail_width != default.rail_width
        || plan.left.map(|d| d.panel) != default.left.map(|d| d.panel)
        || plan.right.map(|d| d.panel) != default.right.map(|d| d.panel)
        || plan.bottom.map(|d| d.panel) != default.bottom.map(|d| d.panel)
    {
        return Err(DockError::ChangedDockIdentity);
    }
    let side_sum = u64::from(plan.rail_width)
        + u64::from(plan.left.map_or(0, |dock| dock.extent))
        + u64::from(plan.right.map_or(0, |dock| dock.extent))
        + u64::from(plan.canvas_width);
    let height_sum = u64::from(plan.canvas_height) + u64::from(plan.bottom.map_or(0, |dock| dock.extent));
    if side_sum != u64::from(context.width)
        || height_sum != u64::from(context.height)
        || plan.canvas_width < context.width.min(600)
        || plan.canvas_height < context.height.min(400)
        || [plan.left, plan.right, plan.bottom].into_iter().flatten().any(|dock| dock.extent < HANDLE)
    {
        return Err(DockError::InvalidPartition);
    }
    Ok(())
}

impl DockPlan {
    pub fn default_for(context: ResizeContext) -> Result<Self, DockError> {
        Self::for_preferences(context, SizePreferences::new(context.shell.layout))
    }

    pub fn for_preferences(context: ResizeContext, preferences: SizePreferences) -> Result<Self, DockError> {
        let projected = context.project(preferences)?;
        Self::checked(context, projected)
    }

    /// A preview is transient and valid only for the current measured body,
    /// document/layout/geometry generations. Keep its exact projected plan.
    pub fn for_preview(current: ResizeContext, preview: ResizePreview) -> Result<Self, DockError> {
        if current != preview.context || current.project(preview.preferences)? != preview.plan {
            return Err(DockError::StalePreview);
        }
        Self::checked(current, preview.plan)
    }

    fn checked(context: ResizeContext, plan: LayoutPlan) -> Result<Self, DockError> {
        validate_partition(context, plan)?;
        let mut slots = Vec::with_capacity(5);
        let mut left = 0;
        let row_height = plan.canvas_height;
        let mut push_row = |slot, width| {
            let bounds = SlotRect { left, top: 0, width, height: row_height };
            slots.push(SlotRequest { slot, bounds });
            left += width; // closed validated u32 partition
        };
        if plan.rail_width > 0 {
            push_row(Slot::ToolsRail, plan.rail_width);
        }
        if let Some(dock) = plan.left {
            push_row(Slot::Dock(DockTarget { side: DockSide::Left, panel: dock.panel }), dock.extent);
        }
        // Even a zero-sized viewport is an explicit canvas slot. Owner
        // must withhold actual frame/input admission until bounds are valid.
        push_row(Slot::Canvas, plan.canvas_width);
        if let Some(dock) = plan.right {
            push_row(Slot::Dock(DockTarget { side: DockSide::Right, panel: dock.panel }), dock.extent);
        }
        if let Some(dock) = plan.bottom {
            slots.push(SlotRequest {
                slot: Slot::Dock(DockTarget { side: DockSide::Bottom, panel: dock.panel }),
                bounds: SlotRect { left: 0, top: row_height, width: context.width, height: dock.extent },
            });
        }
        let mut panels = Vec::with_capacity(4);
        for request in &slots {
            if let Some(panel) = request.slot.panel() {
                if panels.contains(&panel) {
                    return Err(DockError::DuplicatePanel);
                }
                panels.push(panel);
            }
        }
        Ok(Self { context, plan, slots })
    }

    pub const fn context(&self) -> ResizeContext {
        self.context
    }

    pub const fn layout_plan(&self) -> LayoutPlan {
        self.plan
    }

    pub fn slots(&self) -> &[SlotRequest] {
        &self.slots
    }

    pub fn slot(&self, slot: Slot) -> Option<SlotRequest> {
        self.slots.iter().copied().find(|request| request.slot == slot)
    }

    /// Resolve exactly one caller-owned content value per admitted slot, in
    /// visual order. Missing is an explicit host wiring error; only an
    /// explicit Unavailable reason can produce a placeholder. The caller
    /// must not return the same underlying controller for different panels.
    /// Resolution constructs presentation only, not side effects.
    pub fn bind<T>(
        &self,
        mut resolve: impl FnMut(SlotRequest) -> Option<SlotContent<T>>,
    ) -> Result<BoundDockPlan<T>, DockError> {
        let mut slots = Vec::with_capacity(self.slots.len());
        for &request in &self.slots {
            let content = resolve(request).ok_or(DockError::MissingSlot(request.slot))?;
            slots.push(BoundSlot { request, content });
        }
        Ok(BoundDockPlan { slots })
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum SlotContent<T> {
    Available(T),
    Unavailable(&'static str),
}

#[derive(Debug, PartialEq, Eq)]
pub struct BoundSlot<T> {
    pub request: SlotRequest,
    pub content: SlotContent<T>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct BoundDockPlan<T> {
    slots: Vec<BoundSlot<T>>,
}

impl<T> BoundDockPlan<T> {
    pub fn slots(&self) -> &[BoundSlot<T>] {
        &self.slots
    }

    pub fn into_slots(self) -> Vec<BoundSlot<T>> {
        self.slots
    }
}

// --- Native presentation, compiled by the GPUI experiment ---
pub mod native {
    use super::*;
    use crate::{
        studio_theme::{ChromeTokens, SurfaceRole, TextRole},
        workspace_controls::Choice,
    };
    use gpui::{AnyElement, Role, div, prelude::*, px, rgb};

    fn content(slot: Slot, content: SlotContent<AnyElement>, tokens: ChromeTokens) -> AnyElement {
        match content {
            SlotContent::Available(element) => element,
            SlotContent::Unavailable(reason) => div()
                .size_full()
                .min_w_0()
                .min_h_0()
                .overflow_hidden()
                .flex()
                .flex_col()
                .justify_center()
                .gap_1()
                .p_2()
                .text_color(rgb(tokens.text(TextRole::Secondary).hex()))
                .child(div().text_sm().child(slot.label()))
                .child(div().text_xs().child(reason))
                .into_any_element(),
        }
    }

    /// Each row/dock is clipped to its admitted slot. The canvas flexes to
    /// the remaining *actual* native width (including fractional logical
    /// point remainder); the existing viewport measures actual bounds.
    /// A caller-supplied handle is inserted inside its dock, not alongside
    /// it. No event listeners, second focus scope, or extra canvas padding.
    /// The caller's actual panel content owns its headers and controls.
    pub fn compose(
        bound: BoundDockPlan<AnyElement>,
        tokens: ChromeTokens,
        mut handle: impl FnMut(DockTarget) -> Option<AnyElement>,
    ) -> impl IntoElement {
        let mut row = div().flex_1().min_w_0().min_h_0().overflow_hidden().flex();
        let mut bottom = None;
        for slot in bound.into_slots() {
            let request = slot.request;
            let body = content(request.slot, slot.content, tokens);
            match request.slot {
                Slot::Canvas => {
                    // Existing canvas owns accessibility and measured
                    // rendering bounds; do not wrap with another named role.
                    row = row.child(div().flex_1().min_w_0().min_h_0().overflow_hidden().child(body));
                }
                Slot::ToolsRail => {
                    row = row.child(
                        div()
                            .id("dock-tools-rail")
                            .role(Role::Group)
                            .accessibility_id("dock-tools-rail")
                            .aria_label("Tools")
                            .w(px(request.bounds.width as f32))
                            .h_full()
                            .flex_shrink_0()
                            .min_h_0()
                            .overflow_hidden()
                            .bg(rgb(tokens.surface(SurfaceRole::Panel).hex()))
                            .child(body),
                    );
                }
                Slot::Dock(target) => {
                    let id = format!("dock-{}-{}", target.side.key(), Choice::Feature(target.panel).id());
                    let mut outer = div()
                        .id(id.clone())
                        .role(Role::Group)
                        .accessibility_id(id)
                        .aria_label(target.panel.label())
                        .min_h_0()
                        .min_w_0()
                        .overflow_hidden()
                        .flex_shrink_0()
                        .flex()
                        .bg(rgb(tokens.surface(SurfaceRole::Panel).hex()));
                    let owned = div().flex_1().min_w_0().min_h_0().overflow_hidden().child(body);
                    let splitter = handle(target);
                    match target.side {
                        DockSide::Left => {
                            outer = outer.w(px(request.bounds.width as f32)).h_full().child(owned);
                            if let Some(splitter) = splitter {
                                outer =
                                    outer.child(div().w(px(HANDLE as f32)).h_full().flex_shrink_0().child(splitter));
                            }
                            row = row.child(outer);
                        }
                        DockSide::Right => {
                            outer = outer.w(px(request.bounds.width as f32)).h_full();
                            if let Some(splitter) = splitter {
                                outer =
                                    outer.child(div().w(px(HANDLE as f32)).h_full().flex_shrink_0().child(splitter));
                            }
                            row = row.child(outer.child(owned));
                        }
                        DockSide::Bottom => {
                            outer = outer.h(px(request.bounds.height as f32)).w_full().flex_col();
                            if let Some(splitter) = splitter {
                                outer =
                                    outer.child(div().h(px(HANDLE as f32)).w_full().flex_shrink_0().child(splitter));
                            }
                            bottom = Some(outer.child(owned));
                        }
                    }
                }
            }
        }
        let mut body = div().w_full().flex_1().min_h_0().min_w_0().overflow_hidden().flex().flex_col().child(row);
        if let Some(bottom) = bottom {
            body = body.child(bottom);
        }
        body
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        layout::{Inspector, Layout, ShellLayout},
        workspace_splitter::{ResizeStamp, SizePreference, Step},
    };

    fn context(layout: Layout, inspector: Inspector, width: u32, height: u32) -> ResizeContext {
        ResizeContext {
            stamp: ResizeStamp { document: 1, layout: 2, geometry: 3 },
            shell: ShellLayout { layout, inspector },
            width,
            height,
        }
    }

    fn no_overlap(a: SlotRect, b: SlotRect) -> bool {
        let l = u64::from(a.left).max(u64::from(b.left));
        let r = (u64::from(a.left) + u64::from(a.width)).min(u64::from(b.left) + u64::from(b.width));
        let t = u64::from(a.top).max(u64::from(b.top));
        let end = (u64::from(a.top) + u64::from(a.height)).min(u64::from(b.top) + u64::from(b.height));
        r <= l || end <= t
    }

    fn verify_partition(dock: &DockPlan, width: u32, height: u32) {
        let slots = dock.slots();
        let total = slots.iter().map(|s| u64::from(s.bounds.width) * u64::from(s.bounds.height)).sum::<u64>();
        assert_eq!(total, u64::from(width) * u64::from(height));
        for (index, slot) in slots.iter().enumerate() {
            let rect = slot.bounds;
            assert!(u64::from(rect.left) + u64::from(rect.width) <= u64::from(width));
            assert!(u64::from(rect.top) + u64::from(rect.height) <= u64::from(height));
            for other in slots.iter().skip(index + 1) {
                assert!(no_overlap(rect, other.bounds));
                assert_ne!(slot.slot, other.slot);
                if let (Some(a), Some(b)) = (slot.slot.panel(), other.slot.panel()) {
                    assert_ne!(a, b);
                }
            }
            let inner = slot.content_bounds(true);
            if let Slot::Dock(target) = slot.slot {
                match target.side {
                    DockSide::Left => assert_eq!(inner.width + HANDLE, rect.width),
                    DockSide::Right => {
                        assert_eq!(inner.width + HANDLE, rect.width);
                        assert_eq!(inner.left, rect.left + HANDLE);
                    }
                    DockSide::Bottom => {
                        assert_eq!(inner.height + HANDLE, rect.height);
                        assert_eq!(inner.top, rect.top + HANDLE);
                    }
                }
            } else {
                assert_eq!(inner, rect);
            }
            assert_eq!(slot.content_bounds(false), rect);
        }
        assert_eq!(slots.iter().filter(|slot| slot.slot == Slot::Canvas).count(), 1);
    }

    #[test]
    fn all_ten_layouts_exact_shell_visual_order_and_closed_geometry() -> Result<(), DockError> {
        for layout in Layout::ALL {
            for inspector in Inspector::ALL {
                for width in [0, 1, 320, 600, 655, 656, 975, 976, 1335, 1336, 1600, u32::MAX] {
                    for height in [0, 1, 399, 400, 471, 472, 800, u32::MAX] {
                        let ctx = context(layout, inspector, width, height);
                        let native = DockPlan::default_for(ctx)?;
                        let plan = ctx.shell.plan(width, height);
                        assert_eq!(native.layout_plan(), plan);
                        let mut expected = Vec::new();
                        if plan.rail_width > 0 {
                            expected.push(Slot::ToolsRail);
                        }
                        if let Some(left) = plan.left {
                            expected.push(Slot::Dock(DockTarget { side: DockSide::Left, panel: left.panel }));
                        }
                        expected.push(Slot::Canvas);
                        if let Some(right) = plan.right {
                            expected.push(Slot::Dock(DockTarget { side: DockSide::Right, panel: right.panel }));
                        }
                        if let Some(bottom) = plan.bottom {
                            expected.push(Slot::Dock(DockTarget { side: DockSide::Bottom, panel: bottom.panel }));
                        }
                        assert_eq!(native.slots().iter().map(|slot| slot.slot).collect::<Vec<_>>(), expected);
                        verify_partition(&native, width, height);
                        assert_eq!(
                            native.slot(Slot::Canvas).map(|slot| (slot.bounds.width, slot.bounds.height)),
                            Some((plan.canvas_width, plan.canvas_height))
                        );
                    }
                }
            }
        }
        Ok(())
    }

    #[test]
    fn bindings_only_resolve_each_admitted_distinct_slot_once() -> Result<(), DockError> {
        for layout in Layout::ALL {
            for inspector in Inspector::ALL {
                let ctx = context(layout, inspector, 1600, 800);
                let plan = DockPlan::default_for(ctx)?;
                let mut observed = Vec::new();
                let bindings = plan.bind(|request| {
                    observed.push(request.slot);
                    Some(SlotContent::Available(request.slot))
                })?;
                assert_eq!(observed, plan.slots().iter().map(|slot| slot.slot).collect::<Vec<_>>());
                assert_eq!(bindings.slots().len(), observed.len());
                for bound in bindings.into_slots() {
                    assert_eq!(bound.content, SlotContent::Available(bound.request.slot));
                }
            }
        }
        Ok(())
    }

    #[test]
    fn narrow_drawer_and_canvas_only_never_resolve_hidden_features() -> Result<(), DockError> {
        for (layout, width, height) in [(Layout::Canvas, 1600, 800), (Layout::LayersComposite, 320, 240)] {
            let ctx = context(layout, Inspector::Brush, width, height);
            let plan = DockPlan::default_for(ctx)?;
            assert_eq!(plan.slots().len(), 1);
            assert_eq!(plan.slot(Slot::Dock(DockTarget { side: DockSide::Right, panel: Panel::Layers })), None);
            assert_eq!(plan.slot(Slot::ToolsRail), None);
            let mut requested = Vec::new();
            plan.bind(|request| {
                requested.push(request.slot);
                Some(SlotContent::Available(()))
            })?;
            assert_eq!(requested, vec![Slot::Canvas]);
        }
        Ok(())
    }

    #[test]
    fn explicit_unavailable_distinct_from_binding_error() -> Result<(), DockError> {
        let ctx = context(Layout::Studio, Inspector::Brush, 1200, 800);
        let plan = DockPlan::default_for(ctx)?;
        let brush = Slot::Dock(DockTarget { side: DockSide::Right, panel: Panel::Brush });
        let bound = plan.bind(|request| {
            Some(if request.slot == brush {
                SlotContent::Unavailable("Native controller not attached")
            } else {
                SlotContent::Available(())
            })
        })?;
        assert!(bound.slots().iter().any(|slot| slot.request.slot == brush
            && slot.content == SlotContent::Unavailable("Native controller not attached")));
        assert_eq!(
            plan.bind(|request| (request.slot != brush).then_some(SlotContent::Available(()))),
            Err(DockError::MissingSlot(brush))
        );
        assert_eq!(
            plan.bind(|request| (request.slot != Slot::Canvas).then_some(SlotContent::Available(()))),
            Err(DockError::MissingSlot(Slot::Canvas))
        );
        Ok(())
    }

    #[test]
    fn exact_splitter_projection_and_stale_preview_rejection() -> Result<(), DockError> {
        let ctx = context(Layout::LayersComposite, Inspector::Layers, 1600, 800);
        let mut prefs = SizePreferences::new(Layout::LayersComposite);
        let target = DockTarget { side: DockSide::Right, panel: Panel::Layers };
        prefs.set(SizePreference { target, extent: 320 });
        let plan = DockPlan::for_preferences(ctx, prefs)?;
        assert_eq!(plan.layout_plan(), ctx.project(prefs)?);
        assert_eq!(plan.slot(Slot::Dock(target)).map(|slot| slot.bounds.width), Some(320));
        let preview = ctx.step(prefs, target, Step::Grow, true)?.projection();
        let resized = DockPlan::for_preview(ctx, preview)?;
        assert_eq!(resized.layout_plan(), preview.plan);
        assert_eq!(resized.slot(Slot::Dock(target)).map(|slot| slot.bounds.width), Some(336));
        verify_partition(&resized, ctx.width, ctx.height);
        let stale = ResizeContext { stamp: ResizeStamp { geometry: 4, ..ctx.stamp }, ..ctx };
        assert_eq!(DockPlan::for_preview(stale, preview), Err(DockError::StalePreview));
        let forged = ResizePreview { plan: LayoutPlan { canvas_width: 0, ..preview.plan }, ..preview };
        assert_eq!(DockPlan::for_preview(ctx, forged), Err(DockError::StalePreview));
        Ok(())
    }

    #[test]
    fn malformed_or_duplicate_panel_plan_refuses_before_content_binding() {
        let ctx = context(Layout::LayersComposite, Inspector::Layers, 1600, 800);
        let base = ctx.shell.plan(ctx.width, ctx.height);
        let forged = LayoutPlan { canvas_width: u32::MAX, ..base };
        assert_eq!(DockPlan::checked(ctx, forged), Err(DockError::InvalidPartition));
        let duplicate = LayoutPlan { left: base.right, ..base };
        assert_eq!(DockPlan::checked(ctx, duplicate), Err(DockError::ChangedDockIdentity));
        let missing = LayoutPlan { right: None, ..base };
        assert_eq!(DockPlan::checked(ctx, missing), Err(DockError::ChangedDockIdentity));
        let zero_dock = LayoutPlan {
            right: base.right.map(|mut dock| {
                dock.extent = 0;
                dock
            }),
            ..base
        };
        assert_eq!(DockPlan::checked(ctx, zero_dock), Err(DockError::InvalidPartition));
    }
}
