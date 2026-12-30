//! Shell navigation and presentation custody. No document model or paint simulation.

use crate::{
    focus_accessibility::{Control, FocusId, OwnerEpoch, Role, Scope},
    input_bridge::Focus,
    native_focus::{workspace_choices, workspace_triggers},
    studio_toolbar::{ToolbarAction, ToolbarRow},
    viewport::{FrameTicket, Geometry, GeometryError},
};
use crate::{
    layout::{Inspector, Layout, LayoutPlan, Panel, ShellLayout},
    workspace_controls::{Availability, Choice, ControlGeometry, ControlIntent, WorkspaceChooser},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Work,
    Chooser,
    Drawer(Panel),
}

pub fn inspector_id(owner: OwnerEpoch, inspector: Inspector) -> FocusId {
    let control = match inspector {
        Inspector::Layers => 10,
        Inspector::Colour => 11,
        Inspector::Brush => 12,
    };
    FocusId { owner, control }
}

pub fn back(owner: OwnerEpoch) -> FocusId {
    FocusId { owner, control: 20 }
}
pub fn canvas(owner: OwnerEpoch) -> FocusId {
    FocusId { owner, control: 30 }
}
pub fn tool_id(owner: OwnerEpoch, action: ToolbarAction) -> FocusId {
    use ToolbarAction::*;
    let control = match action {
        Paint => 40,
        Erase => 41,
        Smudge => 42,
        Undo => 43,
        Redo => 44,
        Fit => 45,
        Selection => 46,
        Transform => 47,
    };
    FocusId { owner, control }
}

/// A sibling's new label can move a focused button with no change to its
/// ID or the viewport. This list revision has no document or layout authority.
#[derive(Default)]
pub struct HeaderContent {
    previous: Vec<(Option<FocusId>, String)>,
    revision: u64,
}

impl HeaderContent {
    pub fn observe(&mut self, content: Vec<(Option<FocusId>, String)>) -> (Vec<Option<FocusId>>, u64) {
        if content != self.previous {
            self.previous = content;
            // Only adjacent mounted renders are compared for reveal.
            self.revision = self.revision.wrapping_add(1);
        }
        (self.previous.iter().map(|(id, _)| *id).collect(), self.revision)
    }
}

fn button(id: FocusId, scope: Scope, name: &'static str, tab_order: u32) -> Control {
    Control {
        id,
        scope,
        role: Role::Button,
        label_key: name,
        label: name.to_owned(),
        tab_order,
        visible: true,
        enabled: true,
    }
}

impl Navigation {
    /// A resize temporarily withdraws input and the old scene. A visible
    /// viewport can keep its existing, non-activating focus handle during
    /// that wait. Never recreate a lost handle or claim input admission.
    pub fn canvas_target(&self, status: Status, scope: Scope, plan: LayoutPlan, retained: bool) -> bool {
        self.feature.is_none()
            && plan.canvas_width > 0
            && plan.canvas_height > 0
            && (status == Status::Connected
                || (status == Status::Waiting && retained && scope == Scope::Workspace && self.page() == Page::Work))
    }

    /// Background registrations retain launcher identity while only the modal
    /// subtree is rendered. Disabled choices remain labelled, without a handle.
    pub fn controls(
        &self,
        owner: OwnerEpoch,
        scope: Scope,
        plan: LayoutPlan,
        canvas_target: bool,
        tools: &[ToolbarRow],
        availability: impl Fn(Panel) -> Availability,
    ) -> Vec<Control> {
        let mut rows =
            workspace_triggers(owner, format!("Workspace · {}", self.layout.layout.label()), "Features".into(), 0)
                .to_vec();
        if self.feature.is_some() {
            rows.push(button(back(owner), Scope::Workspace, "Back", 2));
        } else {
            for tool in tools {
                let mut row = button(tool_id(owner, tool.action), Scope::Workspace, tool.action.label(), 3);
                row.enabled = tool.availability.is_ok();
                rows.push(row);
            }
            if canvas_target {
                let mut view = button(canvas(owner), Scope::Workspace, "Canvas", 4);
                view.role = Role::Canvas;
                rows.push(view);
            }
            if self.layout.layout == Layout::Studio && plan.right.is_some() {
                for inspector in Inspector::ALL {
                    rows.push(button(inspector_id(owner, inspector), Scope::Workspace, inspector.label(), 5));
                }
            }
        }
        if let Scope::Modal(modal) = scope
            && self.chooser.cursor.is_some()
        {
            rows.extend(workspace_choices(modal, self.chooser, str::to_owned, availability));
            rows.push(button(back(modal), scope, "Close", 100));
        }
        rows
    }
}

#[derive(Default)]
pub struct Navigation {
    pub layout: ShellLayout,
    pub chooser: WorkspaceChooser,
    pub feature: Option<Panel>,
}

impl Navigation {
    pub fn new(layout: ShellLayout) -> Self {
        Self { layout, ..Self::default() }
    }

    pub fn page(&self) -> Page {
        if self.chooser.cursor.is_some() { Page::Chooser } else { self.feature.map_or(Page::Work, Page::Drawer) }
    }

    /// Revalidate even pointer intents captured by a previously painted row.
    pub fn apply(&mut self, intent: ControlIntent, availability: impl Fn(Panel) -> Availability) -> bool {
        use ControlIntent::*;
        match intent {
            OpenPresets => self.chooser.open_presets(self.layout.layout),
            OpenFeatures => self.chooser.open_features(self.feature),
            Dismiss if self.chooser.cursor.is_some() => self.chooser.dismiss(),
            Dismiss if self.feature.is_some() => self.feature = None,
            SelectPreset(preset) if matches!(self.chooser.cursor, Some(Choice::Preset(_))) => {
                self.layout.set_layout(preset);
                self.chooser.dismiss();
                self.feature = None;
            }
            RevealFeature(panel)
                if matches!(self.chooser.cursor, Some(Choice::Feature(_)))
                    && availability(panel) == Availability::Available =>
            {
                self.feature = Some(panel);
                self.chooser.dismiss();
            }
            _ => return false,
        }
        true
    }

    /// Dismiss stale gallery and chooser state when the owner changes. Never
    /// carry a previous document's transient destination into its replacement.
    pub fn reset_transient(&mut self) {
        self.chooser.dismiss();
        self.feature = None;
    }

    pub fn inspect(&mut self, inspector: Inspector) -> bool {
        if self.page() != Page::Work || self.layout.layout != Layout::Studio {
            return false;
        }
        self.layout.set_inspector(inspector);
        true
    }

    pub fn plan(&self, width: f32, height: f32) -> (LayoutPlan, ControlGeometry) {
        let points = |n: f32| if n.is_finite() { n.floor() as u32 } else { 0 };
        let (width, height) = (points(width), points(height));
        (self.layout.plan(width, height), ControlGeometry::for_body(width, height))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Starting,
    Disconnected,
    Waiting,
    Connected,
    Unavailable(GeometryError),
    Blocked(&'static str),
    Closing,
    Fatal(&'static str),
}

impl Status {
    pub fn label(self) -> &'static str {
        match self {
            Self::Starting => "Opening artwork",
            Self::Disconnected => "Disconnected · no artwork",
            Self::Waiting => "Waiting for a canvas frame",
            Self::Connected => "Canvas connected",
            Self::Unavailable(GeometryError::Invalid) => "Canvas area unavailable",
            Self::Unavailable(GeometryError::TooLarge) => "Canvas exceeds the renderer limit",
            Self::Blocked(_) => "Input paused",
            Self::Closing => "Closing artwork",
            Self::Fatal(_) => "Canvas stopped",
        }
    }

    pub fn detail(self) -> &'static str {
        match self {
            Self::Starting => "Waiting for the document worker and canvas device.",
            Self::Disconnected => "No renderer or pen input is attached.",
            Self::Waiting => "The renderer has not supplied a current frame.",
            Self::Connected => "A current frame was queued into the GPUI scene.",
            Self::Unavailable(_) => "Resize the window to request another frame.",
            Self::Blocked(reason) | Self::Fatal(reason) => reason,
            Self::Closing => "Waiting for the document owner to finish.",
        }
    }
}

/// The native feedback element sits between these two runs. Keep all
/// details in the semantic description, even when one line needs scrolling.
pub struct StatusText {
    pub leading: String,
    pub trailing: String,
    pub description: String,
}

impl StatusText {
    pub fn new(
        status: Status,
        seconds: Option<u64>,
        feedback: Option<&str>,
        message: Option<&str>,
        compact: bool,
    ) -> Self {
        let mut leading = Vec::new();
        let mut trailing = Vec::new();
        let mut details = vec![status.detail().to_owned()];
        let urgent = matches!(status, Status::Fatal(_) | Status::Unavailable(_) | Status::Blocked(_));
        if urgent {
            leading.push(status.label().to_owned());
        }
        if let Some(seconds) = seconds {
            let wait = format!("Waiting for worker · {seconds}s");
            leading.push(if compact { format!("Worker · {seconds}s") } else { wait.clone() });
            details.push(wait);
        }
        if let Some(feedback) = feedback {
            details.push(feedback.to_owned());
        }
        if !urgent {
            trailing.push(status.label());
        }
        if let Some(message) = message {
            details.push(message.to_owned());
            trailing.push(message);
        }
        if urgent || (!compact && feedback.is_none() && message.is_none()) {
            trailing.push(status.detail());
        }
        Self { leading: leading.join(" · "), trailing: trailing.join(" · "), description: details.join(" ") }
    }
}

/// Admission state for the one native input host. Never infer pen provenance from GPUI mouse events.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Admission {
    pub geometry: Option<Geometry>,
    pub focus: Focus,
}

impl Admission {
    /// Both setters synchronously invalidate old captures. At most the first
    /// changed field can have contacts, so there is at most one cancellation.
    pub fn install(
        self,
        input: &mut crate::native_input::NativeInput,
    ) -> Result<Option<crate::input_bridge::Command>, crate::input_bridge::Exhausted> {
        let geometry = input.set_geometry(self.geometry)?;
        let focus = input.set_focus(self.focus)?;
        Ok(geometry.or(focus))
    }
}

/// Presentation and shutdown admission. The publisher retains all payloads.
/// A token change must follow the worker's cancellation and quiescence barrier.
#[derive(Default)]
pub struct Gate {
    geometry: Option<Geometry>,
    geometry_error: Option<GeometryError>,
    shown: bool,
    pending: Option<FrameTicket>,
    resuming: bool,
    closing: bool,
    blocked: Option<&'static str>,
    failure: Option<&'static str>,
}

impl Gate {
    pub fn status(&self) -> Status {
        if let Some(reason) = self.failure {
            Status::Fatal(reason)
        } else if self.closing {
            Status::Closing
        } else if let Some(name) = self.blocked {
            Status::Blocked(name)
        } else if let Some(error) = self.geometry_error {
            Status::Unavailable(error)
        } else if self.shown {
            Status::Connected
        } else {
            Status::Waiting
        }
    }

    pub fn admission(&self, active: bool, canvas_focused: bool) -> Admission {
        if self.status() != Status::Connected {
            return Admission { geometry: None, focus: Focus::Inactive };
        }
        let focus = match (active, canvas_focused) {
            (false, _) => Focus::Inactive,
            (true, true) => Focus::Canvas,
            (true, false) => Focus::Interface,
        };
        Admission { geometry: self.geometry, focus }
    }

    pub fn stop(&mut self, reason: &'static str) {
        self.failure.get_or_insert(reason);
    }

    pub fn block(&mut self, action: Option<&'static str>) {
        self.blocked = action;
    }

    /// Return true exactly once if an old editable geometry needs cancellation.
    pub fn invalidate(&mut self) -> bool {
        let cancel = self.shown && !self.closing && !self.resuming && self.failure.is_none();
        self.shown = false;
        self.geometry = None;
        self.geometry_error = None;
        self.resuming |= cancel;
        cancel
    }

    pub fn resumed(&mut self) -> bool {
        std::mem::take(&mut self.resuming)
    }

    pub fn may_measure(&self) -> bool {
        !self.resuming && !self.closing && self.failure.is_none()
    }

    pub fn measured(&mut self, geometry: Result<Option<Geometry>, GeometryError>) {
        if !self.may_measure() {
            return;
        }
        self.geometry_error = geometry.as_ref().err().copied();
        self.geometry = geometry.ok().flatten();
    }

    pub fn can_paint(&self) -> bool {
        self.may_measure() && self.geometry.is_some()
    }

    pub fn can_begin(&self) -> bool {
        self.can_paint() && self.pending.is_none() && self.blocked.is_none()
    }

    pub fn submitted(&mut self, ticket: FrameTicket) {
        self.pending = Some(ticket);
    }

    pub fn returned(&mut self, ticket: FrameTicket) -> bool {
        if self.pending != Some(ticket) {
            return false;
        }
        self.pending = None;
        true
    }

    /// Only the successful scene callback can transition to connected.
    pub fn painted(&mut self) -> bool {
        if !self.can_paint() || self.shown {
            return false;
        }
        self.shown = true;
        true
    }

    pub fn resume_editing(&mut self) {
        self.closing = false;
        self.shown = false;
        self.geometry = None;
        self.geometry_error = None;
    }

    pub fn start_close(&mut self) -> bool {
        let first = !self.closing;
        self.closing = true;
        first && !self.resuming
    }

    pub fn closing(&self) -> bool {
        self.closing
    }

    pub fn has_job(&self) -> bool {
        self.pending.is_some()
    }

    pub fn can_detach(&self) -> bool {
        self.pending.is_none() && !self.resuming
    }

    pub fn can_restore(&self) -> bool {
        self.closing && self.can_detach() && self.failure.is_none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        frame_publisher::{FramePublisher, PublishError},
        input_bridge::{
            CaptureRouter, Command, ContactEvent, ContactKey, EventResult, Hit, Kind, Lean, NativeSample, Pressure,
            Rejection, Source,
        },
        viewport::{Completion, LogicalRect, TargetLimits},
    };
    use std::sync::Arc;

    type Check = Result<(), &'static str>;
    const BOUNDS: LogicalRect = LogicalRect { left: 40., top: 52., width: 200., height: 160. };

    #[test]
    fn exact_modal_ids_and_availability_survive_rerender() {
        use crate::native_focus::{workspace_choice_id, workspace_intent, workspace_trigger_id};
        use std::num::NonZeroU64;
        let mut nav = Navigation::default();
        let workspace = OwnerEpoch(NonZeroU64::MIN);
        let modal = OwnerEpoch(workspace.0.saturating_add(1));
        let id = workspace_trigger_id(workspace, false);
        let available = |_: Panel| Availability::Available;
        let missing = |_: Panel| Availability::Unavailable("offline");
        assert_eq!(workspace_intent(id, workspace, None, nav.chooser, available), Some(ControlIntent::OpenFeatures));
        nav.apply(ControlIntent::OpenFeatures, available);
        let choice = workspace_choice_id(modal, Choice::Feature(Panel::Files));
        let plan = nav.plan(1280., 800.).0;
        let rows = nav.controls(workspace, Scope::Modal(modal), plan, true, &[], missing);
        assert!(rows.iter().any(|c| c.id == choice && !c.enabled));
        assert!(rows.iter().any(|c| c.id == id && c.scope == Scope::Workspace));
        assert_eq!(workspace_intent(choice, workspace, Some(modal), nav.chooser, missing), None);
        assert_eq!(workspace_intent(choice, workspace, Some(workspace), nav.chooser, available), None);
        assert_eq!(
            workspace_intent(choice, workspace, Some(modal), nav.chooser, available),
            Some(ControlIntent::RevealFeature(Panel::Files))
        );
        nav.reset_transient();
        assert_eq!(workspace_intent(choice, workspace, Some(modal), nav.chooser, available), None);
    }

    #[test]
    fn narrow_status_prioritizes_stop_wait_and_settings_without_dropping_details() {
        use crate::workspace_controls::PreferenceFeedback;
        for feedback in [
            PreferenceFeedback::Blocked,
            PreferenceFeedback::NotSaved,
            PreferenceFeedback::DurabilityUnconfirmed,
            PreferenceFeedback::RestoredFallback,
        ] {
            let text = StatusText::new(
                Status::Fatal("Renderer failed"),
                Some(42),
                feedback.text(),
                Some("Import refused"),
                true,
            );
            assert_eq!(text.leading, "Canvas stopped · Worker · 42s");
            for detail in
                ["Renderer failed", "Waiting for worker · 42s", feedback.text().unwrap_or_default(), "Import refused"]
            {
                assert!(!detail.is_empty() && text.description.contains(detail));
            }
            let connected = StatusText::new(Status::Connected, None, feedback.text(), None, true);
            assert!(connected.leading.is_empty());
            assert_eq!(connected.trailing, Status::Connected.label());
        }
        let wait = StatusText::new(Status::Closing, Some(12), None, None, true);
        assert_eq!(wait.leading, "Worker · 12s");
        assert_eq!(wait.trailing, "Closing artwork");
    }

    #[test]
    fn a_wider_sibling_reveals_the_same_header_command_once() {
        use crate::native_focus::test_registry::DirectRevealState;
        let owner = OwnerEpoch(std::num::NonZeroU64::MIN);
        let focused = tool_id(owner, ToolbarAction::Redo);
        let render = |undo: &str| {
            vec![
                (None, "Menrva".to_owned()),
                (Some(tool_id(owner, ToolbarAction::Undo)), undo.to_owned()),
                (Some(focused), "Redo".to_owned()),
            ]
        };
        let mut content = HeaderContent::default();
        let mut reveal = DirectRevealState::default();
        for (label, item) in [
            ("Undo", Some(2)),
            ("Undo", None),
            ("Undo · Unavailable", Some(2)),
            ("Undo · Unavailable", None),
            ("Undo", Some(2)),
        ] {
            let (roster, revision) = content.observe(render(label));
            let plan = reveal.update(&roster, Some(focused), [revision, 11]);
            assert_eq!(plan.item, item);
            assert!(!plan.replace_handle);
        }
        let (roster, revision) = content.observe(render("Undo"));
        assert_eq!(reveal.update(&roster, Some(focused), [revision, 12]).item, Some(2));
    }

    #[test]
    fn collapsed_inspector_and_disconnected_canvas_are_not_focus_targets() {
        use std::num::NonZeroU64;
        let owner = OwnerEpoch(NonZeroU64::MIN);
        let nav = Navigation::default();
        let rows = |width, live| {
            nav.controls(owner, Scope::Workspace, nav.plan(width, 800.).0, live, &[], |_| Availability::Available)
        };
        assert_eq!(rows(300., false).len(), 2);
        let wide = rows(1380., true);
        assert!(wide.iter().any(|c| c.id == canvas(owner) && c.role == Role::Canvas));
        for item in Inspector::ALL {
            assert!(wide.iter().any(|c| c.id == inspector_id(owner, item)));
        }
        assert_eq!(wide.len(), 6);
    }

    #[test]
    fn connecting_from_gallery_retires_old_feature_intents_without_resetting_workspace() {
        let mut nav = Navigation::new(ShellLayout { layout: Layout::Animation, inspector: Inspector::Brush });
        let available = |_: Panel| Availability::Available;
        nav.apply(ControlIntent::OpenFeatures, available);
        nav.apply(ControlIntent::RevealFeature(Panel::Files), available);
        assert_eq!(nav.page(), Page::Drawer(Panel::Files));
        nav.apply(ControlIntent::OpenFeatures, available);
        nav.reset_transient();
        assert_eq!(nav.page(), Page::Work);
        assert!(!nav.apply(ControlIntent::RevealFeature(Panel::Files), available));
        assert_eq!(nav.layout.layout, Layout::Animation);
        assert_eq!(nav.layout.inspector, Inspector::Brush);
    }

    #[test]
    fn explicit_layout_commit_retains_the_shared_inspector() {
        use ControlIntent::*;
        let mut nav = Navigation::new(ShellLayout { layout: Layout::Studio, inspector: Inspector::Colour });
        let available = |_: Panel| Availability::Available;
        for choice in Layout::ALL {
            let prior = nav.layout;
            assert!(nav.apply(OpenPresets, available));
            nav.chooser.step(false);
            assert_eq!(nav.layout, prior);
            assert!(nav.apply(Dismiss, available));
            assert!(!nav.apply(SelectPreset(choice), available));
            assert_eq!(nav.layout, prior);
            assert!(nav.apply(OpenPresets, available));
            assert!(nav.apply(SelectPreset(choice), available));
            assert_eq!(nav.layout.layout, choice);
            assert_eq!(nav.layout.inspector, Inspector::Colour);
            assert_eq!(nav.page(), Page::Work);
        }
    }

    #[test]
    fn canvas_directory_rechecks_every_feature_and_refuses_stale_activation() -> Check {
        use ControlIntent::*;
        let mut nav = Navigation::default();
        let available = |_: Panel| Availability::Available;
        let missing = |_: Panel| Availability::Unavailable("no owner");
        nav.apply(OpenPresets, available);
        nav.apply(SelectPreset(Layout::Canvas), available);
        for panel in Panel::ALL {
            assert!(nav.apply(OpenFeatures, available));
            assert!(nav.chooser.choices().contains(&Choice::Feature(panel)));
            nav.chooser.cursor = Some(Choice::Feature(panel));
            let intent = nav.chooser.activate(available).ok_or("feature unavailable")?;
            assert!(!nav.apply(intent, missing));
            assert_eq!(nav.page(), Page::Chooser);
            assert!(nav.apply(intent, available));
            assert_eq!(nav.page(), Page::Drawer(panel));
            assert!(nav.apply(Dismiss, available));
            assert!(!nav.apply(intent, available));
            assert_eq!(nav.page(), Page::Work);
            assert!(!nav.layout.panels_visible());
        }
        Ok(())
    }

    #[test]
    fn use_logical_size_once_at_dock_thresholds() {
        let mut nav = Navigation::new(ShellLayout { layout: Layout::LayersComposite, ..Default::default() });
        assert!(nav.plan(1335.99, 400.).0.left.is_none());
        assert!(nav.plan(1336., 400.).0.left.is_some());
        assert_eq!(nav.plan(1336., 400.).0.canvas_width, 600);
        assert_eq!(nav.plan(f32::INFINITY, -2.).0.canvas_width, 0);
        assert_eq!(nav.plan(24., f32::NAN).1.drawer_height, 0);
        assert!(!nav.inspect(Inspector::Brush));
        nav.layout.set_layout(Layout::Studio);
        assert!(nav.inspect(Inspector::Brush));
        assert_eq!(nav.plan(1280., 800.).0.right.map(|d| d.panel), Some(Panel::Brush));
    }

    fn bounds() -> Result<Geometry, &'static str> {
        Geometry::new(BOUNDS, 1.5, TargetLimits { max_edge: 1024, max_bytes: 4 * 1024 * 1024 }).map_err(|_| "geometry")
    }

    #[test]
    fn real_publisher_rejects_cancelled_old_job_without_constructing_an_image() -> Check {
        let mut publisher = FramePublisher::<(), ()>::new().map_err(|_| "publisher")?;
        publisher.attach(Some(Arc::new(()))).map_err(|_| "attachment")?;
        publisher.set_geometry(Some(bounds()?)).map_err(|_| "geometry")?;
        let old = publisher.begin().map_err(|_| "begin")?.ok_or("old job")?;
        let mut gate = Gate::default();
        gate.measured(Ok(Some(bounds()?)));
        gate.submitted(old.ticket());
        assert!(!gate.can_detach());
        assert!(!gate.invalidate());
        publisher.set_geometry(None).map_err(|_| "invalidate")?;
        publisher.set_geometry(Some(bounds()?)).map_err(|_| "restore")?;
        gate.measured(Ok(Some(bounds()?)));
        assert!(publisher.begin().map_err(|_| "busy")?.is_none());
        let ticket = old.ticket();
        assert!(gate.returned(ticket));
        let status = publisher.publish(old.cancel("cancelled"), |_, _| Err("must never convert"));
        assert_eq!(status, Ok(Completion::Stale));
        let current = publisher.begin().map_err(|_| "begin")?.ok_or("current job")?;
        gate.submitted(current.ticket());
        assert!(!gate.returned(ticket) && !gate.can_detach());
        assert!(gate.returned(current.ticket()));
        assert!(gate.can_detach());
        let result = publisher.publish(current.cancel("refused"), |_, _| Err("must never convert"));
        assert_eq!(result, Err(PublishError::Producer("refused")));
        Ok(())
    }

    #[test]
    fn closing_withdraws_the_layout_but_keeps_the_exact_outstanding_ticket() -> Check {
        let mut publisher = FramePublisher::<(), ()>::new().map_err(|_| "publisher")?;
        publisher.attach(Some(Arc::new(()))).map_err(|_| "attachment")?;
        publisher.set_geometry(Some(bounds()?)).map_err(|_| "geometry")?;
        let pending = publisher.begin().map_err(|_| "begin")?.ok_or("frame")?;
        let mut gate = Gate::default();
        gate.measured(Ok(Some(bounds()?)));
        gate.submitted(pending.ticket());
        assert!(gate.start_close());
        publisher.set_geometry(None).map_err(|_| "retire")?;
        assert!(!gate.can_paint() && !gate.can_detach() && !gate.start_close());
        assert!(publisher.acknowledged().is_none() && publisher.wake().is_none());
        assert!(gate.returned(pending.ticket()) && !gate.returned(pending.ticket()));
        assert_eq!(publisher.publish(pending.cancel("withdrawn"), |_, _| Err("no conversion")), Ok(Completion::Stale));
        assert!(gate.can_detach());
        assert!(publisher.begin().map_err(|_| "closed")?.is_none());
        gate.resume_editing();
        assert!(!gate.can_paint());
        publisher.set_geometry(Some(bounds()?)).map_err(|_| "fresh")?;
        assert!(publisher.begin().map_err(|_| "resume")?.is_some());
        Ok(())
    }

    #[test]
    fn a_fatal_view_can_finish_close_review_but_cannot_restore_pixels() -> Check {
        let mut gate = Gate::default();
        assert!(!gate.can_restore());
        gate.measured(Ok(Some(bounds()?)));
        assert!(gate.painted());
        assert!(gate.invalidate());
        assert!(!gate.start_close() && !gate.can_restore());
        assert!(gate.resumed() && gate.can_restore());
        gate.stop("Device lost");
        assert!(gate.can_detach() && !gate.can_restore());
        gate.resume_editing();
        assert_eq!(gate.status(), Status::Fatal("Device lost"));
        assert!(gate.start_close() && !gate.can_restore());
        assert!(!gate.can_paint());
        Ok(())
    }

    #[test]
    fn resize_keeps_the_canvas_handle_without_preserving_input_or_stealing_focus() -> Check {
        use crate::focus_accessibility::Origin;
        use crate::native_focus::test_registry::{Registry, Route};
        let owner = OwnerEpoch(std::num::NonZeroU64::MIN);
        let id = canvas(owner);
        let mut nav = Navigation::default();
        let plan = nav.plan(1400., 800.).0;
        let scope = Scope::Workspace;
        let mut gate = Gate::default();
        let mut focus = Registry::default();
        focus.set_active(true);
        assert!(!nav.canvas_target(gate.status(), scope, plan, false));
        gate.measured(Ok(Some(bounds()?)));
        assert!(gate.painted());
        let rows = |status, old| {
            nav.controls(owner, scope, plan, nav.canvas_target(status, scope, plan, old), &[], |_| {
                Availability::Available
            })
        };
        focus.replace_frame(1, rows(gate.status(), false), |c| (c.id, 1)).map_err(|_| "shown")?;
        assert!(matches!(focus.request_focus(focus.stamp(), id, Origin::Pointer), Route::Focus(_)));
        let retained = focus.binding(id).and_then(|b| b.handle).is_some();
        assert!(gate.invalidate());
        assert_eq!(gate.status(), Status::Waiting);
        focus.replace_frame(2, rows(gate.status(), retained), |c| (c.id, 2)).map_err(|_| "waiting")?;
        assert_eq!(focus.focused_handle(), Some(&(id, 1)));
        assert!(!focus.binding(id).ok_or("canvas")?.control.role.activates());
        assert_eq!(gate.admission(true, true), Admission { geometry: None, focus: Focus::Inactive });
        assert!(!nav.canvas_target(gate.status(), Scope::Modal(owner), plan, true));
        assert!(!nav.canvas_target(gate.status(), scope, plan, false));
        assert!(gate.resumed());
        gate.measured(Ok(Some(bounds()?)));
        assert!(gate.painted());
        focus.replace_frame(3, rows(gate.status(), true), |c| (c.id, 3)).map_err(|_| "fresh")?;
        assert_eq!(focus.focused_handle(), Some(&(id, 1)));
        assert!(gate.invalidate());
        let other = workspace_triggers(owner, "Workspace".into(), "Features".into(), 0)
            .into_iter()
            .next()
            .ok_or("workspace")?
            .id;
        assert!(matches!(focus.request_focus(focus.stamp(), other, Origin::Keyboard), Route::Focus(_)));
        focus.replace_frame(4, rows(gate.status(), true), |c| (c.id, 4)).map_err(|_| "waiting again")?;
        assert!(gate.resumed());
        gate.measured(Ok(Some(bounds()?)));
        assert!(gate.painted());
        focus.replace_frame(5, rows(gate.status(), true), |c| (c.id, 5)).map_err(|_| "returned")?;
        assert_eq!(focus.focused(), Some(other));
        nav.feature = Some(Panel::Layers);
        assert!(!nav.canvas_target(Status::Waiting, scope, plan, true));
        Ok(())
    }

    #[test]
    fn panel_device_loss_replaces_the_canvas_binding_and_status_together() -> Check {
        use crate::focus_accessibility::Origin;
        use crate::native_focus::test_registry::{Registry, Route};
        let owner = OwnerEpoch(std::num::NonZeroU64::MIN);
        let nav = Navigation::default();
        let plan = nav.plan(1400., 800.).0;
        let rows = |status| {
            nav.controls(owner, Scope::Workspace, plan, status == Status::Connected, &[], |_| Availability::Available)
        };
        let mut gate = Gate::default();
        gate.measured(Ok(Some(bounds()?)));
        assert!(gate.painted());
        let projected = gate.status();
        let mut focus = Registry::default();
        focus.set_active(true);
        focus.replace_frame(1, rows(projected), |c| c.id).map_err(|_| "connected")?;
        let old = focus.stamp();
        let canvas = canvas(owner);
        assert!(matches!(focus.request_focus(old, canvas, Origin::Pointer), Route::Focus(_)));
        gate.stop("Layer renderer lost");
        let current = gate.status();
        assert_ne!(projected, current);
        focus.cancel();
        focus.replace_frame(2, rows(current), |c| c.id).map_err(|_| "stopped")?;
        assert!(focus.binding(canvas).is_none());
        assert_ne!(focus.focused(), Some(canvas));
        assert!(!focus.current(old));
        let footer = StatusText::new(current, None, None, None, true);
        assert_eq!(footer.leading, "Canvas stopped");
        assert!(footer.description.contains("Layer renderer lost"));
        assert_eq!(gate.admission(true, true).focus, Focus::Inactive);
        Ok(())
    }

    #[test]
    fn blocked_or_fatal_actions_never_enable_admission() -> Check {
        let mut gate = Gate::default();
        gate.measured(Err(GeometryError::TooLarge));
        assert_eq!(gate.status(), Status::Unavailable(GeometryError::TooLarge));
        assert!(!gate.can_begin());
        gate.measured(Ok(Some(bounds()?)));
        assert!(gate.painted());
        gate.block(Some("ShowColours"));
        assert!(!gate.can_begin());
        assert_eq!(gate.admission(true, true).focus, Focus::Inactive);
        gate.block(None);
        assert!(gate.can_begin());
        gate.stop("Device lost");
        gate.block(None);
        assert_eq!(gate.status(), Status::Fatal("Device lost"));
        assert!(!gate.can_paint());
        assert_eq!(gate.admission(true, true).focus, Focus::Inactive);
        Ok(())
    }

    #[test]
    fn repeated_resizes_and_close_do_not_overtake_resumption() -> Check {
        let mut gate = Gate::default();
        gate.measured(Ok(Some(bounds()?)));
        assert!(gate.painted() && !gate.painted());
        assert!(gate.invalidate() && !gate.invalidate());
        gate.measured(Ok(Some(bounds()?)));
        assert!(!gate.can_begin() && !gate.can_detach());
        assert!(!gate.start_close() && !gate.start_close());
        assert!(gate.resumed() && !gate.resumed());
        assert!(gate.closing() && gate.can_detach() && !gate.can_begin());
        Ok(())
    }

    #[test]
    fn resume_requires_fresh_bounds_and_scene_receipt() -> Check {
        let mut gate = Gate::default();
        gate.measured(Ok(Some(bounds()?)));
        assert!(gate.painted());
        assert!(gate.invalidate() && gate.resumed());
        assert!(!gate.painted());
        gate.measured(Ok(Some(bounds()?)));
        assert_eq!(gate.status(), Status::Waiting);
        assert!(gate.painted());
        assert_eq!(gate.status(), Status::Connected);
        assert!(gate.start_close() && !gate.start_close());
        Ok(())
    }

    #[test]
    fn focus_gates_contacts_and_preserves_eraser_axes_without_promoted_mouse() -> Check {
        let mut link = Gate::default();
        link.measured(Ok(Some(bounds()?)));
        assert_eq!(link.admission(true, true).focus, Focus::Inactive);
        assert!(link.painted());
        assert_eq!(link.admission(true, false).focus, Focus::Interface);
        let current = link.admission(true, true);
        let mut router = CaptureRouter::new().map_err(|_| "router exhausted")?;
        router.set_geometry(current.geometry).map_err(|_| "geometry")?;
        router.set_focus(current.focus).map_err(|_| "focus")?;
        let event = ContactEvent {
            epoch: router.epoch(),
            key: ContactKey { device: 7, contact: 5 },
            source: Source::Native(Kind::StylusEraser),
        };
        let lean = Lean { tilt: 0.45, orientation: 1.25 };
        let input =
            NativeSample { x: 52., y: 60., time_ms: 1., pressure: Some(0.375), lean: Some(lean), roll: Some(0.2) };
        let EventResult::Dispatch(Command::Down { kind, sample, tilt_known, .. }) =
            router.down(event, Hit::Canvas, input)
        else {
            return Err("eraser refused");
        };
        assert!(tilt_known);
        assert_eq!(kind, Kind::StylusEraser);
        assert_eq!((sample.x, sample.y), (18., 12.));
        assert_eq!((sample.pressure, sample.lean, sample.roll), (Pressure::Measured(0.375), Some(lean), Some(0.2)));
        let mouse = ContactEvent { source: Source::CompatibilityMouse, ..event };
        assert_eq!(router.down(mouse, Hit::Canvas, input), EventResult::Rejected(Rejection::CompatibilityMouse));
        assert_eq!(router.count(), 1);
        let lost = link.admission(false, true);
        assert_eq!(router.set_focus(lost.focus), Ok(Some(Command::CancelAll)));
        assert_eq!(router.moved(event, input), EventResult::Rejected(Rejection::StaleEpoch));
        Ok(())
    }
    #[test]
    fn native_owner_retires_exactly_one_contact_across_cancelled_close() -> Check {
        use crate::native_input::{Device, NativeInput, Point, Reject, Route, Tool, platform_pen::Pen};
        use std::time::Duration;
        let mut gate = Gate::default();
        let mut input = NativeInput::new(Route::NativeOnly).map_err(|_| "input")?;
        let slot = ContactKey { device: 7, contact: 5 };
        let pen = Device {
            slot,
            tool: Tool::Pen(Pen {
                eraser: true,
                pressure: Some(0.375),
                lean: Some(Lean { tilt: 0.45, orientation: 1.25 }),
                roll: None,
            }),
        };
        let at = Point { x: 52., y: 60., time: Duration::from_millis(10) };
        gate.measured(Ok(Some(bounds()?)));
        assert_eq!(gate.admission(true, true).install(&mut input), Ok(None));
        assert!(input.down(input.epoch(), pen, Hit::Canvas, at).is_err());
        assert!(gate.painted());
        assert_eq!(gate.admission(true, true).install(&mut input), Ok(None));
        let (capture, command) = input.down(input.epoch(), pen, Hit::Canvas, at).map_err(|_| "pen down")?;
        assert!(matches!(command, Command::Down { kind: Kind::StylusEraser, tilt_known: true, .. }));
        let mouse = Device { slot: ContactKey { device: 8, contact: 1 }, tool: Tool::PromotedMouse };
        assert!(matches!(
            input.down(input.epoch(), mouse, Hit::Canvas, at),
            Err(Reject::Admission(Rejection::CompatibilityMouse))
        ));
        assert_eq!(input.count(), 1);
        assert!(gate.start_close());
        assert_eq!(gate.admission(false, false).install(&mut input), Ok(Some(Command::CancelAll)));
        assert_eq!(gate.admission(false, false).install(&mut input), Ok(None));
        assert_eq!(input.count(), 0);
        gate.resume_editing();
        assert_eq!(gate.status(), Status::Waiting);
        assert!(!gate.can_paint());
        gate.measured(Ok(Some(bounds()?)));
        assert!(gate.painted());
        assert_eq!(gate.admission(true, true).install(&mut input), Ok(None));
        assert!(matches!(input.moved(capture, pen, at), Err(Reject::Admission(Rejection::StaleEpoch))));
        assert_eq!(input.count(), 0);
        Ok(())
    }

    #[test]
    fn all_disabled_features_leave_close_focusable() {
        use std::num::NonZeroU64;
        let mut nav = Navigation::default();
        nav.chooser.open_features(None);
        let owner = OwnerEpoch(NonZeroU64::MIN);
        let modal = OwnerEpoch(owner.0.saturating_add(1));
        let rows = nav.controls(owner, Scope::Modal(modal), nav.plan(320., 200.).0, false, &[], |_| {
            Availability::Unavailable("offline")
        });
        assert_eq!(rows.iter().filter(|c| c.scope == Scope::Modal(modal) && !c.enabled).count(), Panel::ALL.len());
        let enabled: Vec<_> =
            rows.iter().filter(|c| c.scope == Scope::Modal(modal) && c.enabled).map(|c| c.id).collect();
        assert_eq!(enabled, vec![back(modal)]);
    }
}

/// The three launch routes have distinct file and directory contracts.
/// Only a completed document selection may request a fresh writable store.
#[cfg(unix)]
pub mod launch {
    use super::*;
    use std::path::{Path, PathBuf};

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Action {
        New,
        Open,
        Browse,
    }

    impl Action {
        pub const ALL: [Self; 3] = [Self::New, Self::Open, Self::Browse];
        pub fn control(self, owner: OwnerEpoch) -> Control {
            let (control, label) = match self {
                Self::New => (80, "New 1024 × 768…"),
                Self::Open => (81, "Import a .procraft copy…"),
                Self::Browse => (82, "Browse Gallery · read only…"),
            };
            button(FocusId { owner, control }, Scope::Workspace, label, control as u32)
        }

        pub fn resolve(owner: OwnerEpoch, id: FocusId, page: Page, status: Status) -> Option<Self> {
            if page != Page::Work || status != Status::Disconnected {
                return None;
            }
            Self::ALL.into_iter().find(|a| a.control(owner).id == id)
        }
    }

    pub enum Selection {
        Gallery(String),
        Document { fresh: PathBuf, source: Option<PathBuf> },
    }

    /// A picker result holds only the selected parent. Dropping an
    /// expired choice must have no private store to clean up.
    pub struct PendingFolder {
        fresh: PathBuf,
        parent: std::fs::File,
    }

    impl PendingFolder {
        pub fn inspect(fresh: PathBuf) -> Result<Self, &'static str> {
            let parent = fresh.parent().ok_or("Missing session parent")?;
            let parent = std::fs::File::open(parent).map_err(|_| "Cannot hold the chosen folder")?;
            Ok(Self { fresh, parent })
        }

        /// Only a document task admitted by Studio may acquire these paths.
        /// Keep the original handle alive through the existing private-path checks.
        pub fn reserve(self) -> Result<(PathBuf, developer::Paths), &'static str> {
            use std::os::unix::fs::MetadataExt;
            const CHANGED: &str = "Choose the session folder again";
            let held = self.parent.metadata().map_err(|_| CHANGED)?;
            let named = self.fresh.parent().ok_or(CHANGED)?.symlink_metadata().map_err(|_| CHANGED)?;
            if !named.is_dir() || (named.dev(), named.ino()) != (held.dev(), held.ino()) {
                return Err(CHANGED);
            }
            let paths = developer::reserve(&self.fresh)?;
            Ok((self.fresh, paths))
        }
    }

    fn exact(path: &Path) -> bool {
        path.is_absolute()
            && path.to_str().is_some()
            && path.canonicalize().is_ok_and(|p| p.as_os_str() == path.as_os_str())
    }

    /// Inspect the user's complete selection off the event thread, before
    /// reserving anything. The core rechecks the package at worker admission.
    pub fn selected(action: Action, folders: Vec<PathBuf>, source: Option<PathBuf>) -> Result<Selection, &'static str> {
        let [root] = folders.as_slice() else { return Err("Choose one folder") };
        if !exact(root) || !root.is_dir() {
            return Err("Choose an existing absolute folder without aliases");
        }
        match (action, &source) {
            (Action::Browse, None) => {
                return Ok(Selection::Gallery(root.to_str().ok_or("Invalid Gallery path")?.to_owned()));
            }
            (Action::New, None) => (),
            (Action::Open, Some(path))
                if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("procraft"))
                    && exact(path)
                    && path.is_file() => {}
            _ => return Err("Choose one regular .procraft file without aliases"),
        }
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|_| "Session clock unavailable")?
            .as_nanos();
        let fresh = root.join(format!("Menrva-session-{stamp}"));
        Ok(Selection::Document { fresh, source })
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::{
            fs,
            num::NonZeroU64,
            os::unix::fs::{DirBuilderExt, symlink},
        };

        #[test]
        fn import_and_gallery_have_distinct_accessible_labels() {
            let owner = OwnerEpoch(NonZeroU64::MIN);
            let import = Action::Open.control(owner);
            let gallery = Action::Browse.control(owner);
            assert_ne!(import.id, gallery.id);
            assert_eq!(import.label, "Import a .procraft copy…");
            assert_eq!(gallery.label, "Browse Gallery · read only…");
        }

        #[test]
        fn launch_requires_the_current_workspace_and_no_session() {
            let owner = OwnerEpoch(NonZeroU64::MIN);
            for action in Action::ALL {
                let id = action.control(owner).id;
                assert_eq!(Action::resolve(owner, id, Page::Work, Status::Disconnected), Some(action));
                assert_eq!(Action::resolve(owner, id, Page::Drawer(Panel::Files), Status::Disconnected), None);
                assert_eq!(Action::resolve(owner, id, Page::Work, Status::Starting), None);
                assert_eq!(Action::resolve(owner, id, Page::Work, Status::Connected), None);
                assert_eq!(Action::resolve(OwnerEpoch(NonZeroU64::MAX), id, Page::Work, Status::Disconnected), None);
            }
        }

        #[test]
        fn unclaimed_and_replaced_folders_never_receive_a_session() -> Result<(), Box<dyn std::error::Error>> {
            let root = std::env::temp_dir().canonicalize()?.join(format!("studio-pick-{}", std::process::id()));
            let chosen = root.join("private");
            let original = root.join("held");
            let create = |p: &Path| fs::DirBuilder::new().mode(0o700).create(p);
            create(&root)?;
            create(&chosen)?;
            let pick = || -> Result<PendingFolder, &'static str> {
                let Selection::Document { fresh, .. } = selected(Action::New, vec![chosen.clone()], None)? else {
                    return Err("missing selection");
                };
                PendingFolder::inspect(fresh)
            };
            drop(pick()?);
            assert_eq!(fs::read_dir(&chosen)?.count(), 0);
            let delayed = pick()?;
            fs::rename(&chosen, &original)?;
            create(&chosen)?;
            assert!(delayed.reserve().is_err());
            assert_eq!(fs::read_dir(&chosen)?.count(), 0);
            assert_eq!(fs::read_dir(&original)?.count(), 0);
            let (fresh, paths) = pick()?.reserve()?;
            assert_eq!(fresh.parent(), Some(chosen.as_path()));
            assert!(paths.locks.is_dir() && Path::new(&paths.gallery).is_dir());
            fs::remove_dir(paths.locks)?;
            fs::remove_dir(paths.gallery)?;
            fs::remove_dir(fresh)?;
            fs::remove_dir(original)?;
            fs::remove_dir(chosen)?;
            fs::remove_dir(root)?;
            Ok(())
        }

        #[test]
        fn explicit_paths_are_read_only_until_private_session_reservation() -> Result<(), Box<dyn std::error::Error>> {
            let root = std::env::temp_dir().canonicalize()?.join(format!("menrva-launch-{}", std::process::id()));
            fs::DirBuilder::new().mode(0o700).create(&root)?;
            let source = root.join("Chosen.PROCRAFT");
            fs::write(&source, b"source retained")?;
            let alias = root.join("alias.procraft");
            symlink(&source, &alias)?;
            let choose = |action, path| selected(action, vec![root.clone()], path);
            assert!(selected(Action::New, vec![], None).is_err());
            assert!(selected(Action::Browse, vec![root.clone(), root.clone()], None).is_err());
            assert!(choose(Action::Open, None).is_err());
            assert!(choose(Action::Open, Some(alias)).is_err());
            assert!(choose(Action::Open, Some(root.join("missing.procraft"))).is_err());
            assert!(choose(Action::New, Some(source.clone())).is_err());
            assert!(choose(Action::Browse, Some(source.clone())).is_err());
            assert!(matches!(choose(Action::Browse,None)?,Selection::Gallery(path) if Path::new(&path)==root));
            assert!(matches!(choose(Action::New, None)?, Selection::Document { source: None, .. }));
            let Selection::Document { fresh, source: Some(chosen) } = choose(Action::Open, Some(source.clone()))?
            else {
                return Err("expected package".into());
            };
            assert_eq!(chosen, source);
            assert_eq!(fresh.parent(), Some(root.as_path()));
            drop(PendingFolder::inspect(fresh.clone())?);
            assert_eq!(fs::read(&source)?, b"source retained");
            assert_eq!(fs::read_dir(&root)?.count(), 2);
            let paths = developer::reserve(&fresh)?;
            assert!(Path::new(&paths.gallery).is_dir() && paths.locks.is_dir());
            assert!(developer::reserve(&fresh).is_err());
            assert_eq!(fs::read(&source)?, b"source retained");
            fs::remove_dir_all(root)?;
            Ok(())
        }
    }
}

/// Shared private store reservation for explicit launches. A target
/// must be new, so ArtworkStore::open cannot sweep an existing Gallery.
pub mod developer {
    use std::{
        ffi::OsString,
        path::{Path, PathBuf},
    };
    pub const FLAG: &str = "--gpui-new-fixture";
    pub const WIDTH: u32 = 512;
    pub const HEIGHT: u32 = 384;

    pub fn target(args: impl IntoIterator<Item = OsString>) -> Result<Option<PathBuf>, &'static str> {
        let args: Vec<_> = args.into_iter().collect();
        if !args.iter().any(|a| a == FLAG) {
            return Ok(None);
        }
        let [flag, path] = args.as_slice() else { return Err("Use --gpui-new-fixture NEW_ABSOLUTE_PATH alone") };
        let path = Path::new(path);
        if flag != FLAG || !path.is_absolute() || path.file_name().is_none() || path.to_str().is_none() {
            return Err("A new absolute UTF-8 fixture path is required");
        }
        Ok(Some(path.to_owned()))
    }

    #[cfg(unix)]
    pub struct Paths {
        pub gallery: String,
        pub locks: PathBuf,
    }

    #[cfg(unix)]
    pub fn reserve(path: &Path) -> Result<Paths, &'static str> {
        use std::{
            fs::DirBuilder,
            os::unix::fs::{DirBuilderExt, MetadataExt},
        };
        let parent = path.parent().ok_or("Missing parent")?;
        let name = path.file_name().ok_or("Missing session name")?;
        let real = parent.canonicalize().map_err(|_| "Cannot resolve session parent")?;
        let metadata = real.metadata().map_err(|_| "Cannot verify session parent")?;
        if real.join(name).as_os_str() != path.as_os_str() || !metadata.is_dir() || metadata.mode() & 0o077 != 0 {
            return Err("Use a canonical path under a trusted private directory");
        }
        let gallery = path.join("gallery").into_os_string().into_string().map_err(|_| "Invalid session path")?;
        let locks = path.join("open");
        let mut create = DirBuilder::new();
        create.mode(0o700);
        create.create(path).map_err(|_| "Session root must be fresh and writable")?;
        create.create(&gallery).map_err(|_| "Cannot create private gallery")?;
        create.create(&locks).map_err(|_| "Cannot create private lock directory")?;
        Ok(Paths { gallery, locks })
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        #[test]
        fn normal_start_and_unrelated_args_do_not_request_new_artwork() {
            assert_eq!(target([]), Ok(None));
            assert_eq!(target(["--other".into()]), Ok(None));
            assert!(target([FLAG.into()]).is_err());
            assert!(target([FLAG.into(), "relative".into()]).is_err());
            assert!(target([FLAG.into(), "relative".into(), FLAG.into()]).is_err());
        }

        #[test]
        #[cfg(unix)]
        fn private_fixture_never_adopts_an_existing_store() -> Result<(), String> {
            use std::fs;
            use std::os::unix::fs::{DirBuilderExt, symlink};
            let scratch = std::env::temp_dir().canonicalize().map_err(|e| e.to_string())?;
            let root = scratch.join(format!(
                "gpui-private-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_err(|e| e.to_string())?
                    .as_nanos()
            ));
            fs::DirBuilder::new().mode(0o700).create(&root).map_err(|e| e.to_string())?;
            let fresh = root.join("first");
            assert_eq!(target([FLAG.into(), fresh.clone().into_os_string()]), Ok(Some(fresh.clone())));
            let paths = reserve(&fresh)?;
            assert!(paths.locks.is_dir() && Path::new(&paths.gallery).is_dir());
            assert!(reserve(&fresh).is_err());
            assert!(reserve(&fresh.join("..").join("escape")).is_err());
            let alias = root.join("alias");
            symlink(&fresh, &alias).map_err(|e| e.to_string())?;
            assert!(reserve(&alias.join("escape")).is_err());
            assert!(!fresh.join("escape").exists());
            fs::remove_file(alias).map_err(|e| e.to_string())?;
            for directory in [PathBuf::from(paths.gallery), paths.locks, fresh, root] {
                fs::remove_dir(directory).map_err(|e| e.to_string())?;
            }
            Ok(())
        }
    }
}

/// Configuration is a separate, explicitly selected GPUI directory. Loading,
/// switching layouts, changing a theme and resizing a dock never write.
pub mod settings {
    use super::*;
    use crate::{
        dock_panel_host::{DockPlan, Slot},
        studio_theme::Theme,
        workspace_controls::PreferenceFeedback,
        workspace_prefs::{PrefsError, RestoreStatus, WorkspacePrefs},
        workspace_splitter::{DockSide, DockTarget, ResizeContext, ResizeStamp, SizePreferences, Step},
    };
    use std::{
        ffi::OsString,
        path::{Path, PathBuf},
    };

    const OPTION: &str = "--gpui-settings-dir";

    pub fn parse(args: impl IntoIterator<Item = OsString>) -> Result<(Option<PathBuf>, Vec<OsString>), &'static str> {
        let mut args = args.into_iter();
        let mut chosen = None;
        let mut tail = Vec::new();
        while let Some(arg) = args.next() {
            if arg != OPTION {
                tail.push(arg);
                continue;
            }
            let path = PathBuf::from(args.next().ok_or("Missing dedicated GPUI settings directory")?);
            if chosen.is_some() || !path.is_absolute() {
                return Err("Choose one absolute GPUI settings directory");
            }
            chosen = Some(path);
        }
        Ok((chosen, tail))
    }

    pub fn load(directory: &Path) -> Result<WorkspacePrefs, PrefsError> {
        let meta = directory.symlink_metadata()?;
        if !directory.is_absolute() || !meta.is_dir() || directory.canonicalize()?.as_os_str() != directory.as_os_str()
        {
            return Err(PrefsError::Invalid);
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if meta.mode() & 0o077 != 0 {
                return Err(PrefsError::Invalid);
            }
        }
        WorkspacePrefs::load(directory)
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum Edit {
        Theme(Theme),
        Resize(DockTarget, Step),
        Reset,
        Save(Field),
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum Field {
        Selection,
        Theme,
        Sizes,
    }

    pub struct Row {
        pub control: Control,
        pub edit: Edit,
        pub selected: Option<bool>,
    }

    pub struct Workspace {
        owner: Option<WorkspacePrefs>,
        pub theme: Theme,
        sizes: Vec<SizePreferences>,
    }

    pub struct Publication {
        owner: WorkspacePrefs,
        field: Field,
        selection: ShellLayout,
        theme: Theme,
        sizes: SizePreferences,
    }

    impl Publication {
        /// Called on the background executor. Only the explicitly chosen
        /// field is published, with the original owner's stale-write check.
        pub fn execute(mut self) -> (WorkspacePrefs, PreferenceFeedback) {
            let result = match self.field {
                Field::Selection => self.owner.save_if_changed(self.selection),
                Field::Theme => self.owner.save_theme(Some(self.theme)),
                Field::Sizes => self.owner.save_sizes(self.sizes),
            };
            let feedback = match result {
                Ok(Some(status)) => PreferenceFeedback::saved(Ok(status)),
                Ok(None) => PreferenceFeedback::Quiet,
                Err(error) => PreferenceFeedback::saved(Err(&error)),
            };
            // Theme and size saves preserve unknown selection keys. Keep their
            // fallback notice unless the save itself needs attention.
            let feedback = match feedback {
                PreferenceFeedback::Quiet => PreferenceFeedback::restored(Ok(self.owner.status())),
                warning => warning,
            };
            (self.owner, feedback)
        }
    }

    fn selection_needs_save(owner: &WorkspacePrefs, selection: ShellLayout) -> bool {
        owner.status() == RestoreStatus::Fallback || owner.state() != selection
    }

    impl Workspace {
        pub fn restore(
            restored: Option<Result<WorkspacePrefs, PrefsError>>,
        ) -> (Self, ShellLayout, PreferenceFeedback) {
            let feedback = restored.as_ref().map_or(PreferenceFeedback::Quiet, |r| {
                PreferenceFeedback::restored(r.as_ref().map(WorkspacePrefs::status))
            });
            let owner = restored.and_then(Result::ok);
            let state = owner.as_ref().map(WorkspacePrefs::state).unwrap_or_default();
            let theme = owner.as_ref().and_then(WorkspacePrefs::theme).unwrap_or(Theme::NeutralDark);
            let sizes = Layout::ALL
                .into_iter()
                .map(|layout| owner.as_ref().map_or_else(|| SizePreferences::new(layout), |p| p.sizes(layout)))
                .collect();
            (Self { owner, theme, sizes }, state, feedback)
        }
        pub fn sizes(&self, layout: Layout) -> SizePreferences {
            self.sizes.iter().find(|s| s.layout == layout).copied().unwrap_or_else(|| SizePreferences::new(layout))
        }
        pub fn plan(&self, shell: ShellLayout, stamp: ResizeStamp, width: f32, height: f32) -> Option<DockPlan> {
            if !width.is_finite() || !height.is_finite() {
                return None;
            }
            let context = ResizeContext { stamp, shell, width: width.floor() as u32, height: height.floor() as u32 };
            DockPlan::for_preferences(context, self.sizes(shell.layout)).ok()
        }
        pub fn can_save(&self) -> bool {
            self.owner.is_some()
        }
        pub fn returned(&mut self, owner: WorkspacePrefs) {
            self.owner = Some(owner);
        }
        pub fn publish(&mut self, field: Field, selection: ShellLayout) -> Option<Publication> {
            let owner = self.owner.as_ref()?;
            let sizes = self.sizes(selection.layout);
            let changed = match field {
                Field::Selection => selection_needs_save(owner, selection),
                Field::Theme => owner.theme().unwrap_or(Theme::NeutralDark) != self.theme,
                Field::Sizes => owner.sizes(selection.layout) != sizes,
            };
            if !changed {
                return None;
            }
            Some(Publication { owner: self.owner.take()?, field, selection, theme: self.theme, sizes })
        }
        pub fn apply(&mut self, edit: Edit, plan: &DockPlan) -> bool {
            let context = plan.context();
            let layout = context.shell.layout;
            let Some(sizes) = self.sizes.iter_mut().find(|s| s.layout == layout) else { return false };
            if context.project(*sizes) != Ok(plan.layout_plan()) {
                return false;
            }
            match edit {
                Edit::Theme(theme) => self.theme = theme,
                Edit::Reset => *sizes = SizePreferences::new(layout),
                Edit::Resize(target, step) => {
                    let Ok(commit) = context.step(*sizes, target, step, true) else {
                        return false;
                    };
                    *sizes = commit.projection().preferences;
                }
                Edit::Save(_) => return false,
            }
            true
        }

        pub fn rows(&self, owner: OwnerEpoch, plan: &DockPlan) -> Vec<Row> {
            let context = plan.context();
            let sizes = self.sizes(context.shell.layout);
            let mut rows = Vec::new();
            let mut row = |control, key: &'static str, name: String, edit, selected, enabled| {
                let mut item = button(FocusId { owner, control }, Scope::Workspace, key, 10);
                item.label = name;
                item.enabled = enabled;
                rows.push(Row { control: item, edit, selected });
            };
            for theme in Theme::ALL {
                let id = match theme {
                    Theme::NeutralDark => 51,
                    Theme::NeutralLight => 52,
                };
                let current = self.theme == theme;
                let key = theme.label();
                let caption = if current { format!("{key} · Current") } else { key.to_owned() };
                row(id, key, caption, Edit::Theme(theme), Some(current), true);
            }
            for request in plan.slots() {
                let Slot::Dock(target) = request.slot else { continue };
                let Ok(limit) = context.bounds(sizes, target) else { continue };
                let id = match target.side {
                    DockSide::Left => 60,
                    DockSide::Right => 62,
                    DockSide::Bottom => 64,
                };
                for (offset, verb, step, enabled) in [
                    (0, "Shrink", Step::Shrink, limit.current > limit.minimum),
                    (1, "Grow", Step::Grow, limit.current < limit.maximum),
                ] {
                    let caption = format!("{verb} {} · {} pt", target.panel.label(), limit.current);
                    row(id + offset, verb, caption, Edit::Resize(target, step), None, enabled);
                }
            }
            if sizes.entries().next().is_some() {
                row(70, "Reset sizes", "Reset this layout’s sizes".into(), Edit::Reset, None, true);
            }
            if let Some(p) = self.owner.as_ref() {
                for (id, field, key, changed) in [
                    (71, Field::Selection, "Save current workspace", selection_needs_save(p, context.shell)),
                    (72, Field::Theme, "Save theme", p.theme().unwrap_or(Theme::NeutralDark) != self.theme),
                    (73, Field::Sizes, "Save this layout’s sizes", p.sizes(context.shell.layout) != sizes),
                ] {
                    if changed {
                        row(id, key, key.into(), Edit::Save(field), None, true);
                    }
                }
            }
            rows
        }
    }
}

#[cfg(test)]
mod settings_tests {
    use super::{settings::*, *};
    use crate::{
        dock_panel_host::Slot,
        studio_theme::Theme,
        workspace_controls::PreferenceFeedback,
        workspace_splitter::{ResizeStamp, Step},
    };
    use std::num::NonZeroU64;
    const STAMP: ResizeStamp = ResizeStamp { document: 1, layout: 2, geometry: 3 };

    #[test]
    fn settings_register_the_current_theme_under_the_same_button_identity() -> Result<(), String> {
        let (mut model, shell, _) = Workspace::restore(None);
        let owner = OwnerEpoch(NonZeroU64::MIN);
        let plan = model.plan(shell, STAMP, 1200., 800.).ok_or("plan")?;
        for active in Theme::ALL {
            assert!(model.apply(Edit::Theme(active), &plan));
            let rows = model.rows(owner, &plan);
            for (theme, control) in [(Theme::NeutralDark, 51), (Theme::NeutralLight, 52)] {
                let row = rows.iter().find(|r| r.edit == Edit::Theme(theme)).ok_or("theme")?;
                let expected =
                    if theme == active { format!("{} · Current", theme.label()) } else { theme.label().to_owned() };
                assert_eq!(row.control.id, FocusId { owner, control });
                assert_eq!(row.control.label_key, theme.label());
                assert_eq!(row.control.label, expected);
                assert_eq!(row.selected, Some(theme == active));
            }
        }
        Ok(())
    }

    #[test]
    fn default_chrome_has_no_file_owner_and_no_hidden_resize_controls() -> Result<(), String> {
        let (mut model, layout, _) = Workspace::restore(None);
        let owner = OwnerEpoch(NonZeroU64::MIN);
        assert!(!model.can_save());
        assert!(model.publish(Field::Selection, layout).is_none());
        for preset in Layout::ALL {
            let shell = ShellLayout { layout: preset, ..layout };
            for (width, height) in [(0., 0.), (320., 200.), (1456.5, 936.25)] {
                let plan = model.plan(shell, STAMP, width, height).ok_or("plan")?;
                let rows = model.rows(owner, &plan);
                assert!(rows.iter().all(|r| !matches!(r.edit, Edit::Save(_))));
                for r in rows {
                    if let Edit::Resize(target, _) = r.edit {
                        assert!(plan.slot(Slot::Dock(target)).is_some());
                    }
                }
            }
        }
        assert!(model.plan(layout, STAMP, f32::NAN, 600.).is_none());
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn unknown_selection_is_adopted_only_by_explicit_save() -> Result<(), Box<dyn std::error::Error>> {
        use crate::workspace_prefs::RestoreStatus;
        use std::{fs, os::unix::fs::DirBuilderExt};
        let folder = std::env::temp_dir().canonicalize()?.join(format!(
            "gpui-adopt-{}-{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_nanos()
        ));
        fs::DirBuilder::new().mode(0o700).create(&folder)?;
        let file = folder.join("gpui-workspace.prefs");
        let original = b"menrva-gpui-workspace:1\nlayout=future-layout\ninspector=brush\n";
        fs::write(&file, original)?;
        let (mut model, shell, feedback) = Workspace::restore(Some(load(&folder)));
        assert_eq!(feedback, PreferenceFeedback::RestoredFallback);
        let owner = OwnerEpoch(NonZeroU64::MIN);
        let plan = model.plan(shell, STAMP, 1540., 800.).ok_or("wide")?;
        let offered = |model: &Workspace| {
            model.rows(owner, &plan).iter().any(|row| matches!(row.edit, Edit::Save(Field::Selection)))
        };
        assert!(offered(&model));
        assert_eq!(fs::read(&file)?, original);
        assert!(model.apply(Edit::Theme(Theme::NeutralLight), &plan));
        let target =
            plan.slots().iter().find_map(|s| if let Slot::Dock(t) = s.slot { Some(t) } else { None }).ok_or("dock")?;
        assert!(model.apply(Edit::Resize(target, Step::Grow), &plan));
        for field in [Field::Theme, Field::Sizes] {
            let (prefs, feedback) = model.publish(field, shell).ok_or("customization")?.execute();
            assert_eq!(prefs.status(), RestoreStatus::Fallback);
            assert!(matches!(
                feedback,
                PreferenceFeedback::RestoredFallback | PreferenceFeedback::DurabilityUnconfirmed
            ));
            model.returned(prefs);
        }
        assert!(offered(&model));
        let (prefs, feedback) = model.publish(Field::Selection, shell).ok_or("adopt")?.execute();
        assert!(matches!(feedback, PreferenceFeedback::Quiet | PreferenceFeedback::DurabilityUnconfirmed));
        assert_eq!(prefs.status(), RestoreStatus::Exact);
        model.returned(prefs);
        assert!(!offered(&model));
        assert!(model.publish(Field::Selection, shell).is_none());
        let saved = load(&folder)?;
        assert_eq!(saved.state(), shell);
        assert_eq!(saved.theme(), Some(Theme::NeutralLight));
        assert_eq!(saved.status(), RestoreStatus::Exact);
        fs::remove_file(file)?;
        fs::remove_dir(folder)?;
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn save_theme_follows_its_identity_when_the_previous_index_changes_meaning()
    -> Result<(), Box<dyn std::error::Error>> {
        use crate::native_focus::test_registry::DirectRevealState;
        use std::{fs, os::unix::fs::DirBuilderExt};
        let folder = std::env::temp_dir().canonicalize()?.join(format!(
            "gpui-reveal-{}-{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_nanos()
        ));
        fs::DirBuilder::new().mode(0o700).create(&folder)?;
        let (mut model, mut shell, _) = Workspace::restore(Some(load(&folder)));
        shell.layout = Layout::LayersComposite;
        let owner = OwnerEpoch(NonZeroU64::MIN);
        let wide = model.plan(shell, STAMP, 1600., 900.).ok_or("wide")?;
        assert!(model.apply(Edit::Theme(Theme::NeutralLight), &wide));
        let rows = model.rows(owner, &wide);
        let theme = rows.iter().find(|r| r.edit == Edit::Save(Field::Theme)).ok_or("save theme")?.control.id;
        let roster = |rows: &[Row]| rows.iter().map(|r| Some(r.control.id)).collect::<Vec<_>>();
        let mut state = DirectRevealState::default();
        let first = state.update(&roster(&rows), Some(theme), [2, 3]).item.ok_or("wide focus")?;
        let narrow = model.plan(shell, ResizeStamp { geometry: 4, ..STAMP }, 700., 900.).ok_or("narrow")?;
        let rows = model.rows(owner, &narrow);
        let changed = state.update(&roster(&rows), Some(theme), [2, 4]);
        assert!(changed.replace_handle);
        assert_eq!(rows.get(changed.item.ok_or("narrow focus")?).map(|r| r.control.id), Some(theme));
        assert!(rows.get(first).is_none());
        let target =
            wide.slots().iter().find_map(|s| if let Slot::Dock(t) = s.slot { Some(t) } else { None }).ok_or("dock")?;
        assert!(model.apply(Edit::Resize(target, Step::Shrink), &wide));
        let resized =
            model.plan(shell, ResizeStamp { layout: 3, geometry: 5, ..STAMP }, 1600., 900.).ok_or("resized")?;
        let rows = model.rows(owner, &resized);
        assert_ne!(rows.get(first).ok_or("stale slot")?.control.id, theme);
        let next = state.update(&roster(&rows), Some(theme), [3, 5]);
        assert!(next.replace_handle);
        assert_eq!(rows.get(next.item.ok_or("resized focus")?).map(|r| r.control.id), Some(theme));
        assert_eq!(state.update(&roster(&rows), Some(theme), [3, 5]).item, None);
        assert!(state.unmount());
        fs::remove_dir(folder)?;
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn explicit_fields_survive_reload_and_malformed_files_are_not_repaired() -> Result<(), Box<dyn std::error::Error>> {
        use std::{fs, os::unix::fs::DirBuilderExt};
        let folder = std::env::temp_dir().canonicalize()?.join(format!(
            "gpui-settings-{}-{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_nanos()
        ));
        fs::DirBuilder::new().mode(0o700).create(&folder)?;
        let opts = vec![
            "--gpui-settings-dir".into(),
            folder.clone().into_os_string(),
            "--gpui-new-fixture".into(),
            folder.join("dev").into_os_string(),
        ];
        let (settings, args) = parse(opts)?;
        assert_eq!(settings, Some(folder.clone()));
        assert_eq!(developer::target(args)?, Some(folder.join("dev")));
        let (mut model, state, _) = Workspace::restore(Some(load(&folder)));
        assert!(model.can_save());
        for field in [Field::Selection, Field::Theme, Field::Sizes] {
            assert!(model.publish(field, state).is_none());
        }
        let plan = model.plan(state, STAMP, 1540., 800.).ok_or("wide plan")?;
        let target =
            plan.slots().iter().find_map(|s| if let Slot::Dock(t) = s.slot { Some(t) } else { None }).ok_or("dock")?;
        assert!(model.apply(Edit::Theme(Theme::NeutralLight), &plan));
        assert!(model.apply(Edit::Resize(target, Step::Grow), &plan));
        assert!(!model.apply(Edit::Resize(target, Step::Grow), &plan));
        let wide = model.plan(state, STAMP, 1540., 800.).ok_or("resized")?;
        assert_ne!(wide.layout_plan(), plan.layout_plan());
        assert!(model.plan(state, STAMP, 300., 200.).ok_or("narrow")?.slot(Slot::Dock(target)).is_none());
        assert_eq!(fs::read_dir(&folder)?.count(), 0);
        for field in [Field::Theme, Field::Sizes] {
            let pending = model.publish(field, state).ok_or("changed field")?;
            assert!(model.publish(field, state).is_none());
            let (owner, feedback) = pending.execute();
            model.returned(owner);
            assert_ne!(feedback, PreferenceFeedback::NotSaved);
            assert!(model.publish(field, state).is_none());
        }
        let changed = ShellLayout { layout: Layout::Canvas, ..state };
        let (saved, _) = model.publish(Field::Selection, changed).ok_or("selection")?.execute();
        assert_eq!(saved.state(), changed);
        let (reopened, selected, _) = Workspace::restore(Some(load(&folder)));
        assert_eq!(selected, changed);
        assert_eq!(reopened.theme, Theme::NeutralLight);
        assert_eq!(reopened.plan(state, STAMP, 1540., 800.), Some(wide));
        let file = folder.join("gpui-workspace.prefs");
        fs::write(&file, b"invalid")?;
        let (mut denied, _, feedback) = Workspace::restore(Some(load(&folder)));
        assert_eq!(feedback, PreferenceFeedback::Blocked);
        assert!(denied.publish(Field::Selection, changed).is_none());
        assert_eq!(fs::read(&file)?, b"invalid");
        fs::remove_file(file)?;
        fs::remove_dir(folder)?;
        Ok(())
    }
}

/// Abnormal loss is never a drained worker receipt. Only a new explicit
/// answer for this very failure may abandon the retained session.
#[derive(Default)]
pub struct Abandonment {
    pending: Option<std::rc::Rc<()>>,
}

impl Abandonment {
    pub fn ask(&mut self) -> Option<std::rc::Rc<()>> {
        if self.pending.is_some() {
            return None;
        }
        let ticket = std::rc::Rc::new(());
        self.pending = Some(ticket.clone());
        Some(ticket)
    }

    pub fn answer(&mut self, ticket: &std::rc::Rc<()>, response: Option<usize>, idle: bool) -> bool {
        if !self.pending.as_ref().is_some_and(|active| std::rc::Rc::ptr_eq(active, ticket)) {
            return false;
        }
        self.pending = None;
        response == Some(1) && idle
    }
}

#[cfg(test)]
mod terminal_tests {
    use super::*;
    #[test]
    fn abandoning_an_unreviewed_session_requires_fresh_explicit_consent() -> Result<(), &'static str> {
        let mut first = Abandonment::default();
        let old = first.ask().ok_or("no initial prompt")?;
        assert!(first.ask().is_none());
        assert!(!first.answer(&old, None, true));
        for (response, idle) in [(Some(0), true), (Some(1), false), (Some(2), true)] {
            let retry = first.ask().ok_or("no retry")?;
            assert!(!first.answer(&old, Some(1), true));
            assert!(!first.answer(&retry, response, idle));
        }
        let mut next = Abandonment::default();
        let current = next.ask().ok_or("no new prompt")?;
        assert!(!next.answer(&old, Some(1), true));
        assert!(next.answer(&current, Some(1), true));
        assert!(!next.answer(&current, Some(1), true));
        Ok(())
    }
}

/// A mounted panel cannot mint a canvas, shell button or modal identity.
/// A disabled description stays discoverable but gets no activation path.
pub struct PanelFrame {
    pub panel: Panel,
    pub owner: OwnerEpoch,
    rows: Vec<Control>,
}

impl PanelFrame {
    pub fn checked(panel: Panel, owner: OwnerEpoch, rows: Vec<Control>) -> Option<Self> {
        let mut ids = std::collections::BTreeSet::new();
        if rows.iter().any(|c| {
            c.id.owner != owner
                || !ids.insert(c.id)
                || c.scope != Scope::Workspace
                || c.role == Role::Canvas
                || c.label.trim().is_empty()
                || c.label_key.trim().is_empty()
        }) {
            return None;
        }
        Some(Self { panel, owner, rows })
    }
    pub fn rows(&self) -> &[Control] {
        &self.rows
    }
    pub fn target(&self, id: FocusId) -> Option<&Control> {
        self.rows.iter().find(|c| c.id == id && c.enabled && c.visible)
    }
}

#[cfg(test)]
mod panel_tests {
    use super::*;
    use std::num::NonZeroU64;
    #[test]
    fn mounted_panels_cannot_alias_the_workspace_or_activate_stale_handles() -> Result<(), &'static str> {
        use crate::focus_accessibility::Origin;
        use crate::native_focus::test_registry::{Registry, Route};
        let owner = OwnerEpoch(NonZeroU64::MIN);
        let other = OwnerEpoch(NonZeroU64::MAX);
        let row = button(back(owner), Scope::Workspace, "Layer", 10);
        for malformed in [
            vec![row.clone(), row.clone()],
            vec![Control { role: Role::Canvas, ..row.clone() }],
            vec![Control { scope: Scope::Modal(owner), ..row.clone() }],
            vec![Control { id: back(other), ..row.clone() }],
        ] {
            assert!(PanelFrame::checked(Panel::Layers, owner, malformed).is_none());
        }
        let first = PanelFrame::checked(Panel::Layers, owner, vec![row.clone()]).ok_or("first panel")?;
        let mut focus = Registry::default();
        focus.set_active(true);
        focus.replace_frame(1, first.rows().to_vec(), |c| c.id).map_err(|_| "register panel")?;
        let stale = focus.stamp();
        assert!(matches!(focus.pointer_or_assistive(stale, row.id, Origin::Pointer), Route::Activate(_)));
        let disabled = PanelFrame::checked(Panel::Layers, owner, vec![Control { enabled: false, ..row.clone() }])
            .ok_or("disabled panel")?;
        assert!(disabled.target(row.id).is_none());
        focus.replace_frame(2, disabled.rows().to_vec(), |c| c.id).map_err(|_| "disable panel")?;
        assert_eq!(focus.pointer_or_assistive(stale, row.id, Origin::Pointer), Route::Consume);
        assert_eq!(focus.pointer_or_assistive(focus.stamp(), row.id, Origin::Assistive), Route::Consume);
        Ok(())
    }
}

pub mod commands {
    use super::*;
    use crate::command_palette_model::{Context, Host, MenuIntent, Receipt, Target};

    pub fn trigger(owner: OwnerEpoch, search: bool) -> Control {
        let (control, label) = if search { (91, "Commands") } else { (90, "Menu") };
        button(FocusId { owner, control }, Scope::Workspace, label, 3)
    }

    /// Only a real synchronous window operation can return Applied here.
    /// Queued worker commands need separate receipts before they qualify.
    pub struct Routes<'a, K> {
        pub owner: K,
        pub context: Context,
        pub nav: &'a mut Navigation,
    }

    impl<K: Copy + Eq> Host<K> for Routes<'_, K> {
        fn context(&self, _: K) -> Context {
            self.context
        }
        fn supports(&self, owner: K, target: Target) -> bool {
            owner == self.owner && self.nav.page() == Page::Work && target == Target::Menu(MenuIntent::Workspaces)
        }
        fn invoke(&mut self, owner: K, target: Target) -> Receipt {
            if self.supports(owner, target)
                && self.nav.apply(ControlIntent::OpenPresets, |_| Availability::Unavailable("No panel requested"))
            {
                Receipt::Applied
            } else {
                Receipt::Refused
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use crate::{command_palette_model as p, studio_menu as menu};
        use std::num::NonZeroU64;
        #[test]
        fn single_typed_menu_route_opens_the_real_workspace_chooser_once() -> Result<(), &'static str> {
            let mut nav = Navigation::default();
            let mut routes = Routes { owner: 3, context: Context::default(), nav: &mut nav };
            let ctx = menu::Context {
                owner: 3,
                revision: NonZeroU64::MIN,
                active_window: true,
                document_open: true,
                ready: true,
                observed: None,
            };
            let mut gate = menu::MenuGate::new(NonZeroU64::MIN);
            let snapshot =
                gate.publish(ctx, menu::NativeCapability::StoredOnly, false, &routes).map_err(|_| "publish")?;
            let mut tickets = p::CATALOG.iter().filter_map(|c| snapshot.row(c.id)?.ticket());
            let ticket = tickets.next().ok_or("missing workspace action")?;
            assert_eq!(ticket.id().as_str(), "workspace.layouts");
            assert!(tickets.next().is_none());
            assert_eq!(routes.invoke(2, Target::Menu(MenuIntent::Workspaces)), Receipt::Refused);
            assert_eq!(gate.dispatch(ticket, ctx, &mut routes), Ok(Receipt::Applied));
            assert_eq!(routes.nav.page(), Page::Chooser);
            assert!(gate.dispatch(ticket, ctx, &mut routes).is_err());
            Ok(())
        }

        #[test]
        fn committed_query_keeps_disabled_targets_inert_and_checks_row_revision() -> Result<(), &'static str> {
            use crate::command_palette_view as view;
            let mut nav = Navigation::default();
            let mut routes = Routes { owner: 7, context: Context::default(), nav: &mut nav };
            let ready = p::Readiness {
                canvas_shown: true,
                input_quiescent: true,
                commands_drained: true,
                no_other_modal_or_mode: true,
                no_held_or_dragging_input: true,
                no_plugin_key_capture: true,
            };
            let mut model = p::Palette::default();
            let ticket = model.open(7, ready, p::Focus::Canvas).map_err(|_| "open")?;
            let epoch = OwnerEpoch(NonZeroU64::MAX);
            let stamp = view::stamp(7, ticket, epoch, NonZeroU64::MIN);
            let initial = view::Presentation::capture(
                &model,
                &routes,
                stamp,
                view::Geometry::for_body(640, 480),
                view::SearchEditor::Ready,
            )
            .map_err(|_| "initial view")?;
            let stale = initial.rows().iter().find(|r| r.available.is_ok()).ok_or("no route")?.ticket();
            assert_eq!(initial.available_count(), 1);
            let query = initial.edit_query("workspace layouts").map_err(|_| "edit")?;
            let view::Action::EditQuery(text) = query.action() else { return Err("wrong action") };
            model.set_query(7, ticket, text, p::Focus::Search).map_err(|_| "query")?;
            assert_eq!(
                model.handle(7, ticket, ready, p::Focus::Row(stale), &[p::Event::Click(stale)], &mut routes),
                p::Outcome::Refused(p::Reject::Stale)
            );
            assert_eq!(
                model.handle(7, ticket, ready, p::Focus::Search, &[p::Event::Enter { repeated: true }], &mut routes),
                p::Outcome::NoAction
            );
            assert_eq!(
                model.handle(7, ticket, ready, p::Focus::Search, &[p::Event::Enter { repeated: false }], &mut routes),
                p::Outcome::Invoked(Receipt::Applied)
            );
            assert_eq!(routes.nav.page(), Page::Chooser);
            model.release(7, ticket).map_err(|_| "release")?;
            assert!(!model.shields_canvas());
            Ok(())
        }
    }
}

/// Only the exact post-refusal review and an unrecoverable failed bind
/// may replace the ordinary keep-editing path with a separate decision.
pub fn failed_bind_review<K: Eq>(reviewed: K, fresh: Option<K>, canvas_error: bool, fatal_unbound: bool) -> bool {
    fresh == Some(reviewed) && canvas_error && fatal_unbound
}

#[cfg(test)]
mod failed_bind_tests {
    use super::*;
    #[test]
    fn review_must_still_be_current_and_abandonment_needs_its_own_answer() -> Result<(), &'static str> {
        assert!(!failed_bind_review(42, None, true, true));
        assert!(!failed_bind_review(42, Some(43), true, true));
        assert!(!failed_bind_review(42, Some(42), false, true));
        assert!(!failed_bind_review(42, Some(42), true, false));
        assert!(failed_bind_review(42, Some(42), true, true));
        let mut first = Abandonment::default();
        let permission = first.ask().ok_or("missing initial answer")?;
        let mut failed = Abandonment::default();
        let warning = failed.ask().ok_or("missing new warning")?;
        assert!(!failed.answer(&permission, Some(1), true));
        assert!(!failed.answer(&warning, Some(0), true));
        Ok(())
    }
}

/// Produce an update only when the visible whole-second count changes.
/// None on input always ends this wait, even on a refused receipt.
#[derive(Default)]
pub struct WaitElapsed(Option<u64>);

impl WaitElapsed {
    pub fn update(&mut self, elapsed: Option<std::time::Duration>) -> Option<Option<u64>> {
        let next = elapsed.map(|d| d.as_secs()).filter(|s| *s > 0);
        if next == self.0 {
            return None;
        }
        self.0 = next;
        Some(next)
    }
}

#[cfg(test)]
mod waiting_tests {
    use super::WaitElapsed;
    use std::time::Duration;

    #[test]
    fn only_elapsed_changes_are_reported_until_the_actual_receipt() {
        let mut wait = WaitElapsed::default();
        assert_eq!(wait.update(None), None);
        assert_eq!(wait.update(Some(Duration::from_millis(999))), None);
        assert_eq!(wait.update(Some(Duration::from_secs(1))), Some(Some(1)));
        assert_eq!(wait.update(Some(Duration::from_millis(1999))), None);
        assert_eq!(wait.update(Some(Duration::from_secs(86400))), Some(Some(86400)));
        assert_eq!(wait.update(None), Some(None));
        assert_eq!(wait.update(None), None);
    }
}

/// A read-only pair can be exposed only alongside its real canvas.
/// The scientific workspace can collapse its secondary colour inspector.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct StudyDock {
    pub inspector: Option<Panel>,
    pub science: bool,
}
impl StudyDock {
    /// The chooser replaces the canvas. Only describe how to reach the
    /// corresponding dock, never grant a drawer access to a study ticket.
    pub fn drawer_reason(shell: ShellLayout, plan: LayoutPlan, panel: Panel) -> &'static str {
        use crate::layout::Placement;
        if matches!(plan.placement(panel), Placement::Left | Placement::Right) {
            return "This study uses the dock beside the canvas";
        }
        let requested = match shell.layout {
            Layout::Studio => shell.inspector.panel() == panel,
            Layout::Colour => panel == Panel::Colour,
            Layout::BrushMaterial | Layout::Texture3d => panel == Panel::Brush,
            Layout::ScientificStudy => matches!(panel, Panel::Colour | Panel::ScientificStudy),
            _ => false,
        };
        if !requested {
            "Choose the corresponding workspace layout"
        } else if plan.canvas_height < 400 {
            "Enlarge this window to show the study beside the canvas"
        } else {
            "Widen this window to show the study beside the canvas"
        }
    }

    pub fn measured(plan: LayoutPlan, page: Page) -> Option<Self> {
        if page != Page::Work || plan.canvas_width == 0 || plan.canvas_height == 0 {
            return None;
        }
        let shown =
            |panel| matches!(plan.placement(panel), crate::layout::Placement::Left | crate::layout::Placement::Right);
        let inspector = match (shown(Panel::Colour), shown(Panel::Brush)) {
            (true, true) => return None,
            (true, false) => Some(Panel::Colour),
            (false, true) => Some(Panel::Brush),
            (false, false) => None,
        };
        let science = shown(Panel::ScientificStudy);
        (science || inspector.is_some()).then_some(Self { inspector, science })
    }
    pub fn panels(self) -> impl Iterator<Item = Panel> {
        self.inspector.into_iter().chain(self.science.then_some(Panel::ScientificStudy))
    }
}

#[cfg(test)]
mod study_dock_tests {
    use super::*;
    #[test]
    fn only_the_actual_visible_study_docks_are_mounted() {
        let expected = |layout, inspector, width| {
            let plan = ShellLayout { layout, inspector }.plan(width, 800);
            StudyDock::measured(plan, Page::Work).into_iter().flat_map(StudyDock::panels).collect::<Vec<_>>()
        };
        assert_eq!(expected(Layout::Studio, Inspector::Colour, 1400), [Panel::Colour]);
        assert_eq!(expected(Layout::BrushMaterial, Inspector::Layers, 1400), [Panel::Brush]);
        assert_eq!(expected(Layout::ScientificStudy, Inspector::Layers, 1400), [Panel::Colour, Panel::ScientificStudy]);
        assert_eq!(expected(Layout::ScientificStudy, Inspector::Layers, 1100), [Panel::ScientificStudy]);
        assert!(expected(Layout::ScientificStudy, Inspector::Layers, 700).is_empty());
        assert!(expected(Layout::Canvas, Inspector::Brush, 2000).is_empty());
    }
    #[test]
    fn chooser_explains_collapsed_primary_and_secondary_studies() {
        for layout in Layout::ALL {
            for inspector in Inspector::ALL {
                let shell = ShellLayout { layout, inspector };
                let wide = shell.plan(1700, 900);
                for panel in [Panel::Colour, Panel::Brush, Panel::ScientificStudy] {
                    let requested =
                        StudyDock::measured(wide, Page::Work).is_some_and(|d| d.panels().any(|p| p == panel));
                    let reason = |width, height| StudyDock::drawer_reason(shell, shell.plan(width, height), panel);
                    assert_eq!(reason(700, 900).starts_with("Widen"), requested);
                    assert_eq!(reason(1700, 350).starts_with("Enlarge"), requested);
                    assert_eq!(reason(1700, 900).starts_with("This study"), requested);
                }
            }
        }
        let shell = ShellLayout { layout: Layout::ScientificStudy, inspector: Inspector::Colour };
        let plan = shell.plan(1100, 900);
        assert!(StudyDock::drawer_reason(shell, plan, Panel::Colour).starts_with("Widen"));
        assert!(StudyDock::drawer_reason(shell, plan, Panel::ScientificStudy).starts_with("This study"));
    }
    #[test]
    fn modal_and_full_screen_drawer_cannot_authorize_reads() {
        let plan = ShellLayout { layout: Layout::ScientificStudy, inspector: Inspector::Colour }.plan(1700, 900);
        assert!(StudyDock::measured(plan, Page::Chooser).is_none());
        assert!(StudyDock::measured(plan, Page::Drawer(Panel::Colour)).is_none());
    }
}

/// A property render can supply one measurement. Missing, repeated or
/// superseded readings must never move another frame's scroll position.
pub struct PropertyReading<T>(std::cell::Cell<Option<Result<T, ()>>>);
impl<T> Default for PropertyReading<T> {
    fn default() -> Self {
        Self(std::cell::Cell::new(None))
    }
}
impl<T> PropertyReading<T> {
    pub fn record(&self, value: T) {
        let first = self.0.take().is_none();
        self.0.set(Some(if first { Ok(value) } else { Err(()) }));
    }
    pub fn finish(&self) -> Option<T> {
        self.0.replace(Some(Err(())))?.ok()
    }
}

/// Rectangles are measured [top, height] in the same window coordinates.
/// The focus target may be wholly outside the effective outer viewport.
pub fn property_scroll_y([top, height]: [f32; 2], [row, extent]: [f32; 2], offset: f32, max: f32) -> Option<f32> {
    let bottom = top + height;
    let end = row + extent;
    if ![top, height, bottom, row, extent, end, offset, max].into_iter().all(f32::is_finite)
        || bottom <= top
        || end <= row
        || max < 0.
        || !(-max..=0.).contains(&offset)
    {
        return None;
    }
    let delta = if row < top || extent > height {
        top - row
    } else if end > bottom {
        bottom - end
    } else {
        return None;
    };
    let next = offset + delta;
    if !next.is_finite() {
        return None;
    }
    let next = next.clamp(-max, 0.);
    (next != offset).then_some(next)
}

#[cfg(test)]
mod property_reveal_tests {
    use super::{PropertyReading, property_scroll_y as scroll};

    #[test]
    fn late_missing_and_duplicate_readings_cannot_move_a_later_frame() {
        let old = PropertyReading::default();
        assert_eq!(old.finish(), None);
        old.record(4);
        assert_eq!(old.finish(), None);
        let current = PropertyReading::default();
        current.record(5);
        current.record(6);
        current.record(7);
        assert_eq!(current.finish(), None);
        let next = PropertyReading::default();
        next.record(8);
        assert_eq!(next.finish(), Some(8));
        assert_eq!(next.finish(), None);
    }

    #[test]
    fn inner_choice_already_shifted_by_the_child_needs_only_outer_overflow() {
        let view = [10., 160.];
        assert_eq!(scroll(view, [296., 44.], -80., 300.), Some(-250.));
        assert_eq!(scroll(view, [126., 44.], -250., 300.), None);
        assert_eq!(scroll(view, [-10.5, 44.], -250., 300.), Some(-229.5));
        assert_eq!(scroll(view, [10., 44.], -229.5, 300.), None);
    }

    #[test]
    fn clipped_viewport_oversized_row_and_both_limits() {
        assert_eq!(scroll([21., 24.], [40., 44.], -11., 60.), Some(-30.));
        assert_eq!(scroll([21., 24.], [21., 44.], -30., 60.), None);
        assert_eq!(scroll([21., 24.], [82., 20.], -11., 30.), Some(-30.));
        assert_eq!(scroll([21., 24.], [82., 20.], -30., 30.), None);
        assert_eq!(scroll([21., 24.], [-12., 20.], -11., 30.), Some(0.));
    }

    #[test]
    fn invalid_measurements_and_stale_scroll_ranges_are_rejected() {
        for value in [0., -1., f32::INFINITY, f32::NAN] {
            assert_eq!(scroll([0., value], [100., 44.], 0., 50.), None);
            assert_eq!(scroll([0., 70.], [100., value], 0., 50.), None);
        }
        assert_eq!(scroll([0., 70.], [100., 44.], -60., 50.), None);
        assert_eq!(scroll([0., 70.], [100., 44.], 0., f32::NAN), None);
        assert_eq!(scroll([0., 70.], [100., 44.], 0., -20.), None);
    }
}

/// Only a native Composite holding this panel's current local admission
/// can exercise these already-supported property navigation keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpacityCommand {
    Decrease,
    Increase,
    Minimum,
    Maximum,
}

pub fn opacity_key(key: &str, modified: bool, text: bool, held: bool) -> Option<OpacityCommand> {
    if modified || text || held {
        return None;
    }
    Some(match key {
        "left" | "down" => OpacityCommand::Decrease,
        "right" | "up" => OpacityCommand::Increase,
        "home" => OpacityCommand::Minimum,
        "end" => OpacityCommand::Maximum,
        _ => return None,
    })
}

#[cfg(test)]
mod layer_key_tests {
    use super::*;
    #[test]
    fn only_unmodified_single_navigation_presses_address_opacity() {
        use OpacityCommand::*;
        for (key, action) in [
            ("left", Decrease),
            ("down", Decrease),
            ("right", Increase),
            ("up", Increase),
            ("home", Minimum),
            ("end", Maximum),
        ] {
            assert_eq!(opacity_key(key, false, false, false), Some(action));
            for (modified, text, held) in [(true, false, false), (false, true, false), (false, false, true)] {
                assert_eq!(opacity_key(key, modified, text, held), None);
            }
        }
        for key in ["enter", "escape", "space", "r", "tab", "a", ""] {
            assert_eq!(opacity_key(key, false, false, false), None);
        }
    }
}

/// Only an admitted observation from the same projection can distinguish
/// an inactive tool from a tool whose current state is unknown.
pub fn mode_toggle(admission: Option<crate::studio_toolbar::Admission>, row: &ToolbarRow) -> Option<bool> {
    use crate::studio_status::Tool;
    let admission = admission?;
    let current = admission.observed?;
    let intent = row.availability.ok()?;
    if !admission.ready
        || admission.expected != Some(current.stamp)
        || intent.stamp != current.stamp
        || intent.action != row.action
        || !matches!(row.action, ToolbarAction::Paint | ToolbarAction::Erase | ToolbarAction::Smudge)
        || !matches!(current.tool, Some(Tool::Paint | Tool::Erase | Tool::Smudge))
    {
        return None;
    }
    let active = row.action.selected(current.tool);
    (row.selected == active).then_some(active)
}

#[cfg(test)]
mod toolbar_observations {
    use super::{ToolbarAction, mode_toggle};
    use crate::{
        command_palette_model as palette,
        studio_status::{StatusStamp, Tool},
        studio_toolbar::{Admission, ToolbarHost, ToolbarObservation},
    };

    struct Availability(bool);
    impl palette::Host<u8> for Availability {
        fn context(&self, _: u8) -> palette::Context {
            palette::Context { can_undo: true, can_redo: true, ..Default::default() }
        }
        fn supports(&self, _: u8, _: palette::Target) -> bool {
            self.0
        }
        fn invoke(&mut self, _: u8, _: palette::Target) -> palette::Receipt {
            palette::Receipt::Refused
        }
    }
    impl ToolbarHost<u8> for Availability {
        fn supports_smudge(&self, _: u8) -> bool {
            self.0
        }
    }

    #[test]
    fn only_matching_ready_observations_distinguish_on_off_and_unknown() {
        let stamp = StatusStamp { generation: 1, sequence: 8 };
        let sample =
            |tool| Admission { expected: Some(stamp), observed: Some(ToolbarObservation { stamp, tool }), ready: true };
        let live = sample(Some(Tool::Erase));
        let missing = Admission { expected: None, observed: None, ready: false };
        let stale = StatusStamp { sequence: 9, ..stamp };
        for row in live.rows(1, &Availability(true)) {
            let expected = match row.action {
                ToolbarAction::Erase => Some(true),
                ToolbarAction::Paint | ToolbarAction::Smudge => Some(false),
                _ => None,
            };
            assert_eq!(mode_toggle(Some(live), &row), expected);
            assert_eq!(mode_toggle(None, &row), None);
            assert_eq!(mode_toggle(Some(live), &live.row(row.action, 1, &Availability(false))), None);
            for admission in [
                missing,
                Admission { expected: None, ..live },
                Admission { observed: None, ..live },
                Admission { expected: Some(stale), ..live },
                Admission { ready: false, ..live },
                sample(None),
                sample(Some(Tool::HostMode("Other"))),
            ] {
                assert_eq!(mode_toggle(Some(admission), &row), None);
                let projected = admission.row(row.action, 1, &Availability(true));
                assert_eq!(mode_toggle(Some(admission), &projected), None);
            }
        }
        let paint = live.row(ToolbarAction::Paint, 1, &Availability(true));
        let newer = Admission {
            expected: Some(stale),
            observed: Some(ToolbarObservation { stamp: stale, tool: Some(Tool::Erase) }),
            ready: true,
        };
        assert_eq!(mode_toggle(Some(newer), &paint), None);
    }
}

/// A decision about an already stopped driver. Its settled observation
/// is the retained failure, never a successful document drain.
pub mod failure {
    use super::{Abandonment, OwnerEpoch};
    use crate::decision_dialog::{
        ActionText, Availability, CallerActions, Choice, Dialog, Presentation, Request, Review, Specification, Text,
    };
    use std::rc::Rc;

    #[derive(Clone, PartialEq, Eq)]
    struct Failure {
        owner: OwnerEpoch,
        refused_close: bool,
    }

    pub struct Decision {
        original: Rc<()>,
        dialog: Dialog<Failure>,
        view: Presentation,
    }

    fn review(owner: OwnerEpoch, refused_close: bool) -> Review<Failure> {
        Review { stamp: Failure { owner, refused_close }, dirty: false, settled: true }
    }

    impl Decision {
        pub fn open(guard: &mut Abandonment, owner: OwnerEpoch, refused_close: bool) -> Option<Self> {
            let (title, detail) = if refused_close {
                (
                    "Abandon this canvas after the core refused close?",
                    "Canvas initialization failed. Menrva could not close the artwork safely. Unsaved changes may be lost.",
                )
            } else {
                (
                    "Close after document worker failure?",
                    "Menrva could not verify that work finished. Unsaved changes may be lost.",
                )
            };
            let spec = Specification::caller(
                Text { title: title.into(), detail: detail.into(), pending: "Reviewing your choice".into() },
                CallerActions {
                    cancel: ActionText {
                        label: "Keep window open".into(),
                        detail: "Leave this session in place.".into(),
                    },
                    proceed: ActionText {
                        label: "Close and abandon changes".into(),
                        detail: "Unsaved work may be lost.".into(),
                    },
                    destructive: true,
                },
                Availability::Enabled,
            )
            .ok()?;
            let mut dialog = Dialog::default();
            dialog.open(owner, review(owner, refused_close), spec).ok()?;
            let view = dialog.presentation()?;
            let original = guard.ask()?;
            Some(Self { original, dialog, view })
        }

        pub fn view(&self) -> &Presentation {
            &self.view
        }

        pub fn revoke(self, guard: &mut Abandonment) {
            guard.answer(&self.original, None, false);
        }

        /// None rejects stale callbacks without spending the current choice.
        /// Only the original failure's explicit Continue can authorize exit.
        pub fn resolve(
            &mut self,
            guard: &mut Abandonment,
            owner: OwnerEpoch,
            refused_close: bool,
            request: Request,
            idle: bool,
        ) -> Option<bool> {
            if !guard.pending.as_ref().is_some_and(|pending| Rc::ptr_eq(pending, &self.original)) {
                return None;
            }
            let now = review(owner, refused_close);
            let receipt = self.dialog.respond(request, &now).ok()?;
            let (ticket, _, choice) = receipt.redeem(&now).ok()?.into_parts();
            let answer = if ticket == self.view.ticket() && choice == Choice::Continue { 1 } else { 0 };
            Some(guard.answer(&self.original, Some(answer), idle))
        }
    }
}

#[cfg(test)]
mod failure_dialog_tests {
    use super::{Abandonment, OwnerEpoch, failure::Decision};
    use crate::native_focus::test_registry::{Registry, Route};
    use crate::{
        decision_dialog::{Choice, Input, Request},
        focus_accessibility::{Key, KeyDown, Modifiers, Scope},
    };
    use std::num::NonZeroU64;
    type Check = Result<(), &'static str>;

    fn request(dialog: &Decision, choice: Choice) -> Result<Request, &'static str> {
        let view = dialog.view();
        let row = view.buttons().iter().find(|b| b.choice == choice).ok_or("no button")?;
        Ok(view.request(Input::Activate(row.id)))
    }

    #[test]
    fn refusal_requires_its_own_current_failure_and_a_single_fresh_answer() -> Check {
        let first = OwnerEpoch(NonZeroU64::MIN);
        let next = OwnerEpoch(NonZeroU64::MAX);
        let mut guard = Abandonment::default();
        let mut old = Decision::open(&mut guard, first, false).ok_or("initial")?;
        let stale = request(&old, Choice::Continue)?;
        assert!(Decision::open(&mut guard, next, true).is_none());
        assert_eq!(old.resolve(&mut guard, first, false, request(&old, Choice::Cancel)?, true), Some(false));
        let mut dialog = Decision::open(&mut guard, next, true).ok_or("reopen")?;
        let action = request(&dialog, Choice::Continue)?;
        assert_eq!(dialog.resolve(&mut guard, next, true, stale, true), None);
        assert_eq!(dialog.resolve(&mut guard, first, true, action, true), None);
        assert_eq!(dialog.resolve(&mut guard, next, false, action, true), None);
        let mut other = Abandonment::default();
        let unrelated = other.ask().ok_or("other")?;
        assert_eq!(dialog.resolve(&mut other, next, true, action, true), None);
        assert!(!other.answer(&unrelated, None, true));
        assert_eq!(dialog.resolve(&mut guard, next, true, action, false), Some(false));
        assert_eq!(dialog.resolve(&mut guard, next, true, action, true), None);
        Ok(())
    }

    #[test]
    fn cancel_is_initial_tab_is_trapped_and_escape_keeps_the_session() -> Check {
        let owner = OwnerEpoch(NonZeroU64::MAX);
        let mut guard = Abandonment::default();
        let mut dialog = Decision::open(&mut guard, owner, true).ok_or("open")?;
        let view = dialog.view();
        let keep = view.initial_focus().ok_or("missing Cancel")?;
        let force = view.buttons().iter().find(|b| b.destructive).ok_or("force")?.id;
        let mut registry = Registry::default();
        let down =
            |key| KeyDown { key, modifiers: Modifiers::default(), held: false, composing: false, shortcut: None };
        registry.open_modal(registry.stamp(), owner, Some(keep));
        registry.replace_frame(1, view.controls(), |c| c.id).map_err(|_| "frame")?;
        assert_eq!(registry.scope(), Scope::Modal(owner));
        assert_eq!(registry.focused(), Some(keep));
        let stamp = registry.stamp();
        assert_eq!(registry.key_up(stamp, Some(&keep), "enter", Key::Enter, Modifiers::default()), Route::Consume);
        for (from, to) in [(keep, force), (force, keep)] {
            assert_eq!(registry.key_down(stamp, Some(&from), "tab", down(Key::Tab), false), Route::Focus(Some(to)));
        }
        let reverse = KeyDown { modifiers: Modifiers { shift: true, other: false }, ..down(Key::Tab) };
        assert_eq!(registry.key_down(stamp, Some(&keep), "tab", reverse, false), Route::Focus(Some(force)));
        assert_eq!(registry.key_down(stamp, Some(&force), "enter", down(Key::Enter), false), Route::Consume);
        registry.set_active(false);
        registry.set_active(true);
        let stamp = registry.stamp();
        assert_eq!(registry.key_up(stamp, Some(&force), "enter", Key::Enter, Modifiers::default()), Route::Consume);
        let Route::Dismiss(target) = registry.key_down(stamp, Some(&force), "escape", down(Key::Escape), false) else {
            return Err("escape");
        };
        let request = view.request(Input::Dismiss(target));
        assert_eq!(dialog.resolve(&mut guard, owner, true, request, true), Some(false));
        registry.close_modal(registry.stamp(), target);
        assert_eq!(registry.scope(), Scope::Workspace);
        Ok(())
    }

    #[test]
    fn fresh_explicit_failure_action_is_the_only_exit_and_is_spent_before_return() -> Check {
        for refused in [true, false] {
            let owner = OwnerEpoch(NonZeroU64::MIN);
            let mut guard = Abandonment::default();
            let mut dialog = Decision::open(&mut guard, owner, refused).ok_or("open")?;
            let view = dialog.view();
            let button = view.buttons().iter().find(|b| b.destructive).ok_or("destructive action")?;
            assert_eq!(button.choice, Choice::Continue);
            let mut focus = Registry::default();
            focus.open_modal(focus.stamp(), owner, view.initial_focus());
            focus.replace_frame(1, view.controls(), |c| c.id).map_err(|_| "frame")?;
            let stamp = focus.stamp();
            let action = focus.pointer_or_assistive(stamp, button.id, crate::focus_accessibility::Origin::Assistive);
            let Route::Activate(ticket) = action else { return Err("assistive activation") };
            let id = focus.redeem_observed(ticket, Some(&button.id)).ok_or("missing focus")?;
            assert!(focus.redeem_observed(ticket, Some(&button.id)).is_none());
            let request = view.request(Input::Activate(id));
            assert_eq!(dialog.resolve(&mut guard, owner, refused, request, true), Some(true));
            assert_eq!(dialog.resolve(&mut guard, owner, refused, request, true), None);
        }
        Ok(())
    }

    #[test]
    fn a_held_enter_cannot_cross_into_the_modal_and_fresh_enter_keeps_the_window() -> Check {
        let shell = OwnerEpoch(NonZeroU64::MIN);
        let owner = OwnerEpoch(NonZeroU64::MAX);
        let launcher = super::button(super::back(shell), Scope::Workspace, "Back", 1);
        let mut registry = Registry::default();
        registry.replace_frame(1, vec![launcher.clone()], |c| c.id).map_err(|_| "workspace")?;
        let enter =
            KeyDown { key: Key::Enter, modifiers: Modifiers::default(), held: false, composing: false, shortcut: None };
        let initial = registry.stamp();
        assert_eq!(registry.key_down(initial, Some(&launcher.id), "enter", enter, false), Route::Consume);
        let mut guard = Abandonment::default();
        let mut dialog = Decision::open(&mut guard, owner, false).ok_or("open")?;
        let view = dialog.view();
        let keep = view.initial_focus().ok_or("no safe initial")?;
        registry.open_modal(initial, owner, Some(keep));
        let mut controls = view.controls();
        controls.push(launcher.clone());
        registry.replace_frame(2, controls, |c| c.id).map_err(|_| "modal")?;
        assert!(registry.binding(launcher.id).is_none());
        let stamp = registry.stamp();
        assert_eq!(
            registry.key_up(initial, Some(&launcher.id), "enter", Key::Enter, Modifiers::default()),
            Route::Consume
        );
        assert_eq!(registry.key_up(stamp, Some(&keep), "enter", Key::Enter, Modifiers::default()), Route::Consume);
        assert_eq!(registry.key_down(stamp, Some(&keep), "enter", enter, false), Route::Consume);
        let Route::Activate(ticket) = registry.key_up(stamp, Some(&keep), "enter", Key::Enter, Modifiers::default())
        else {
            return Err("no initial activation");
        };
        let id = registry.redeem_observed(ticket, Some(&keep)).ok_or("unfocused")?;
        let request = view.request(Input::Activate(id));
        assert_eq!(dialog.resolve(&mut guard, owner, false, request, true), Some(false));
        registry.close_modal(registry.stamp(), owner);
        assert_eq!(registry.focused(), Some(launcher.id));
        Ok(())
    }
}

/// A key is meaningful only in this pane's original, current Browse page.
/// Visible ordinals are for direct child scrolling, never artwork authority.
#[cfg(all(feature = "native-viewport", unix))]
pub mod browse {
    use super::{Control, FocusId, OwnerEpoch, Role, Scope};
    use crate::gallery_view::browse::{BrowseKey, BrowseRoster};

    pub struct Item {
        pub key: BrowseKey,
        pub control: Control,
        pub selected: Option<bool>,
        pub description: Option<String>,
    }

    pub struct Projection {
        pub owner: OwnerEpoch,
        pub roster: BrowseRoster,
        pub items: Vec<Item>,
        last_id: u64,
    }

    impl Projection {
        pub fn new(roster: BrowseRoster, owner: OwnerEpoch, previous: Option<&Self>) -> Option<Self> {
            if !roster.same_live_page(&roster) {
                return None;
            }
            let previous = previous.filter(|p| {
                p.owner == owner && p.roster.same_live_page(&roster) && p.roster.single_flow() == roster.single_flow()
            });
            let mut last_id = previous.map_or(0, |p| p.last_id);
            let mut items: Vec<Item> = Vec::new();
            let mut add = |key: BrowseKey, label: &str, selected: Option<bool>, description: Option<&str>| {
                if label.trim().is_empty() || items.iter().any(|item| item.key == key) {
                    return None;
                }
                let id = match previous.and_then(|p| p.find(&key)) {
                    Some(old) => old.control.id,
                    None => {
                        last_id = last_id.checked_add(1)?;
                        FocusId { owner, control: last_id }
                    }
                };
                let control = Control {
                    id,
                    scope: Scope::Workspace,
                    role: Role::Button,
                    label_key: match &key {
                        BrowseKey::Control(id) => id,
                        BrowseKey::Artwork(_) => "gallery-artwork",
                    },
                    label: label.to_owned(),
                    tab_order: 100_u32.checked_add(u32::try_from(items.len()).ok()?)?,
                    visible: true,
                    enabled: true,
                };
                items.push(Item { key, control, selected, description: description.map(str::to_owned) });
                Some(())
            };
            for b in roster.tools() {
                add(BrowseKey::Control(b.id), b.label, None, b.hint)?;
            }
            for row in roster.rows() {
                add(BrowseKey::Artwork(row.id.clone()), &row.title, Some(row.selected), Some(&row.description))?;
            }
            for b in roster.pager() {
                add(BrowseKey::Control(b.id), b.label, None, b.hint)?;
            }
            Some(Self { owner, roster, items, last_id })
        }

        pub fn find(&self, key: &BrowseKey) -> Option<&Item> {
            self.items.iter().find(|i| &i.key == key)
        }
        pub fn focused(&self, focus: Option<FocusId>) -> Option<&Item> {
            self.items.iter().find(|i| Some(i.control.id) == focus)
        }
        pub fn selected(&self) -> Option<&Item> {
            self.items.iter().find(|i| i.selected == Some(true))
        }
        pub fn adjacent(&self, id: FocusId, up: bool) -> Option<FocusId> {
            let mut rows = self.items.iter().filter(|item| item.selected.is_some()).peekable();
            let mut before = id;
            while let Some(item) = rows.next() {
                if item.control.id == id {
                    return Some(if up { before } else { rows.peek().map_or(id, |next| next.control.id) });
                }
                before = item.control.id;
            }
            None
        }
        pub fn lists(&self) -> [Vec<Option<FocusId>>; 3] {
            let mut tools = vec![None];
            let mut rows = Vec::new();
            let mut pager = Vec::new();
            if self.roster.count_label().is_some() {
                pager.push(None);
            }
            for (i, item) in self.items.iter().enumerate() {
                let child = Some(item.control.id);
                if item.selected.is_some() {
                    rows.push(child);
                } else if i < self.roster.tools().len() {
                    tools.push(child);
                } else {
                    pager.push(child);
                }
            }
            [tools, rows, pager]
        }
    }
}
