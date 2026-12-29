//! Workspace chooser state and reusable native presentation. The shell owns
//! focus, persistence, current document and actual feature controllers.

use crate::{
    layout::{Layout, Panel, Placement},
    workspace_prefs::{PrefsError, RestoreStatus, SaveOutcome},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Availability {
    Available,
    Unavailable(&'static str),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    Preset(Layout),
    Feature(Panel),
}

impl Choice {
    pub fn label(self) -> &'static str {
        match self {
            Self::Preset(layout) => layout.label(),
            Self::Feature(panel) => panel.label(),
        }
    }

    pub fn id(self) -> String {
        match self {
            Self::Preset(layout) => format!("workspace-preset-{}", layout.key()),
            Self::Feature(panel) => format!("workspace-feature-{}", panel_key(panel)),
        }
    }

    fn step(self, backwards: bool) -> Self {
        match self {
            Self::Preset(layout) => Self::Preset(layout.step(backwards)),
            Self::Feature(panel) => Self::Feature(panel.step(backwards)),
        }
    }
}

fn panel_key(panel: Panel) -> &'static str {
    match panel {
        Panel::Tools => "tools",
        Panel::Layers => "layers",
        Panel::Colour => "colour",
        Panel::Brush => "brush",
        Panel::Actions => "actions",
        Panel::Adjustments => "adjustments",
        Panel::Reference => "reference",
        Panel::Guides => "guides",
        Panel::Animation => "animation",
        Panel::TextGraphic => "text-graphic",
        Panel::ModelTexture => "model-texture",
        Panel::ScientificStudy => "scientific-study",
        Panel::PaletteHistory => "palette-history",
        Panel::Library => "library",
        Panel::Files => "files",
        Panel::Settings => "settings",
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControlIntent {
    OpenPresets,
    OpenFeatures,
    Dismiss,
    SelectPreset(Layout),
    RevealFeature(Panel),
}

/// The focused chooser's cursor is not the active preset or active feature.
/// Arrow/Tab routing belongs to the native focus owner.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WorkspaceChooser {
    pub cursor: Option<Choice>,
}

impl WorkspaceChooser {
    pub fn open_presets(&mut self, active: Layout) {
        self.cursor = Some(Choice::Preset(active));
    }

    pub fn open_features(&mut self, current: Option<Panel>) {
        self.cursor = Some(Choice::Feature(current.unwrap_or(Panel::Tools)));
    }

    pub fn dismiss(&mut self) {
        self.cursor = None;
    }

    pub fn step(&mut self, backwards: bool) {
        self.cursor = self.cursor.map(|choice| choice.step(backwards));
    }

    /// A keyboard Enter and a pointer/touch activation share this gate.
    /// Disabled destinations stay discoverable for their explanation.
    pub fn activate(self, availability: impl Fn(Panel) -> Availability) -> Option<ControlIntent> {
        self.cursor.and_then(|choice| activation(choice, availability))
    }

    pub fn choices(self) -> Vec<Choice> {
        match self.cursor {
            Some(Choice::Preset(_)) => Layout::ALL.into_iter().map(Choice::Preset).collect(),
            Some(Choice::Feature(_)) => Panel::ALL.into_iter().map(Choice::Feature).collect(),
            None => Vec::new(),
        }
    }
}

pub fn activation(choice: Choice, availability: impl Fn(Panel) -> Availability) -> Option<ControlIntent> {
    match choice {
        Choice::Preset(preset) => Some(ControlIntent::SelectPreset(preset)),
        Choice::Feature(panel) if availability(panel) == Availability::Available => {
            Some(ControlIntent::RevealFeature(panel))
        }
        Choice::Feature(_) => None,
    }
}

pub const fn placement_label(placement: Placement) -> &'static str {
    match placement {
        Placement::Rail => "Tool rail",
        Placement::Left => "Left dock",
        Placement::Right => "Right dock",
        Placement::Bottom => "Bottom deck",
        Placement::Drawer => "Open from features",
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreferenceFeedback {
    Quiet,
    NotSaved,
    DurabilityUnconfirmed,
    RestoredFallback,
    Blocked,
}

impl PreferenceFeedback {
    pub fn restored(status: Result<RestoreStatus, &PrefsError>) -> Self {
        match status {
            Ok(RestoreStatus::Fallback) => Self::RestoredFallback,
            Ok(RestoreStatus::Exact | RestoreStatus::Missing) => Self::Quiet,
            Err(_) => Self::Blocked,
        }
    }

    pub fn saved(outcome: Result<SaveOutcome, &PrefsError>) -> Self {
        match outcome {
            Ok(SaveOutcome::Synced) => Self::Quiet,
            Ok(SaveOutcome::Published) => Self::DurabilityUnconfirmed,
            Err(_) => Self::NotSaved,
        }
    }

    pub const fn text(self) -> Option<&'static str> {
        match self {
            Self::Quiet => None,
            Self::NotSaved => Some("Workspace changes not saved"),
            Self::DurabilityUnconfirmed => Some("Workspace saved; durability unconfirmed"),
            Self::RestoredFallback => Some("Unknown saved workspace setting; using a safe default"),
            Self::Blocked => Some("Saved workspace could not be read; changes remain in this session"),
        }
    }

    /// Brief visible status when the host has measured a narrow footer.
    /// The complete existing message remains the accessible label. This
    /// never changes publication state or substitutes for host error priority.
    pub const fn compact_text(self) -> Option<&'static str> {
        match self {
            Self::Quiet => None,
            Self::NotSaved => Some("Workspace not saved"),
            Self::DurabilityUnconfirmed => Some("Saved; durability unsure"),
            Self::RestoredFallback => Some("Settings fallback"),
            Self::Blocked => Some("Settings unreadable"),
        }
    }

    /// Display density is independent of the exact underlying outcome.
    pub const fn visible_text(self, compact: bool) -> Option<&'static str> {
        if compact { self.compact_text() } else { self.text() }
    }
}

/// Both triggers fit into compact chrome; the list is a separate temporary
/// surface bounded by measured available body size, never a permanent dock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ControlGeometry {
    pub compact: bool,
    pub drawer_width: u32,
    pub drawer_height: u32,
}

impl ControlGeometry {
    pub fn for_body(width: u32, height: u32) -> Self {
        Self { compact: width < 560, drawer_width: width.min(380), drawer_height: height.min(480) }
    }
}

// --- Native presentation, compiled by the GPUI experiment ---
pub mod native {
    use super::*;
    use crate::layout::LayoutPlan;
    use gpui::{Context, Role, Window, div, prelude::*, px, rgb};
    use std::rc::Rc;

    #[derive(Debug, Clone, Copy)]
    pub struct WorkspaceColours {
        pub panel: u32,
        pub edge: u32,
        pub ink: u32,
        pub muted: u32,
        pub selected: u32,
        pub cursor_edge: u32,
    }

    #[derive(Debug, Clone, Copy)]
    pub struct Presentation {
        pub active: Layout,
        pub active_feature: Option<Panel>,
        pub chooser: WorkspaceChooser,
        pub plan: LayoutPlan,
        pub geometry: ControlGeometry,
        pub colours: WorkspaceColours,
    }

    /// Shell provides a revalidation/dispatch callback. It must recheck
    /// current document availability before revealing a feature.
    pub type Dispatch<T> = Rc<dyn Fn(&mut T, ControlIntent, &mut Window, &mut Context<T>)>;

    pub fn triggers<T: 'static>(
        presentation: Presentation,
        dispatch: Dispatch<T>,
        cx: &Context<T>,
    ) -> impl IntoElement {
        let Presentation { active, chooser, geometry, colours, .. } = presentation;
        let open_presets = Rc::clone(&dispatch);
        let preset_label =
            if geometry.compact { active.label().to_owned() } else { format!("Workspace: {}", active.label()) };
        let preset_open = matches!(chooser.cursor, Some(Choice::Preset(_)));
        let features_open = matches!(chooser.cursor, Some(Choice::Feature(_)));
        let presets = div()
            .id("workspace-open-presets")
            .role(Role::Button)
            .accessibility_id("workspace-open-presets")
            .aria_label(format!("Workspace: {}", active.label()))
            .aria_expanded(preset_open)
            .min_h(px(36.0))
            .min_w_0()
            .px_2()
            .py_1()
            .rounded_md()
            .bg(rgb(colours.panel))
            .text_color(rgb(colours.ink))
            .cursor_pointer()
            .on_click(cx.listener(move |view, _, window, cx| {
                open_presets(
                    view,
                    if preset_open { ControlIntent::Dismiss } else { ControlIntent::OpenPresets },
                    window,
                    cx,
                );
            }))
            .child(div().min_w_0().text_sm().text_ellipsis().child(preset_label));
        let features = div()
            .id("workspace-open-features")
            .role(Role::Button)
            .accessibility_id("workspace-open-features")
            .aria_label("Features")
            .aria_expanded(features_open)
            .min_h(px(36.0))
            .flex_shrink_0()
            .px_2()
            .py_1()
            .rounded_md()
            .bg(rgb(colours.panel))
            .text_color(rgb(colours.ink))
            .cursor_pointer()
            .on_click(cx.listener(move |view, _, window, cx| {
                dispatch(
                    view,
                    if features_open { ControlIntent::Dismiss } else { ControlIntent::OpenFeatures },
                    window,
                    cx,
                );
            }))
            .child("Features");
        let bar = div().min_w_0().flex().gap_2().items_center().child(presets).child(features);
        if geometry.drawer_width < 220 { bar.flex_col().items_start() } else { bar }
    }

    /// Put actual save feedback in caller-owned status chrome, not over the canvas.
    pub fn feedback(status: PreferenceFeedback, colours: WorkspaceColours) -> Option<impl IntoElement> {
        feedback_with_density(status, colours, false)
    }

    /// The caller chooses compact only after resolving available footer
    /// space and competing real worker/document messages. Do not hide a
    /// failed save behind an unrelated status; retain the full semantic label.
    pub fn feedback_with_density(
        status: PreferenceFeedback,
        colours: WorkspaceColours,
        compact: bool,
    ) -> Option<impl IntoElement> {
        status.text().zip(status.visible_text(compact)).map(|(message, visible)| {
            div()
                .id("workspace-preference-feedback")
                .role(Role::Status)
                .accessibility_id("workspace-preference-feedback")
                .aria_label(message)
                .text_xs()
                .text_color(rgb(colours.ink))
                .child(visible)
        })
    }

    /// Mount only if the chooser is open, in a caller-owned overlay/menu.
    /// The shell/native focus worker must provide real focus tracking,
    /// local keyboard bindings and cursor scrolling in the containing view.
    pub fn drawer<T: 'static>(
        presentation: Presentation,
        availability: impl Fn(Panel) -> Availability,
        dispatch: Dispatch<T>,
        cx: &Context<T>,
    ) -> impl IntoElement {
        let Presentation { active, active_feature, chooser, plan, geometry, colours } = presentation;
        let mut list = div()
            .id("workspace-choice-list")
            .role(Role::ListBox)
            .accessibility_id("workspace-choice-list")
            .aria_label(if matches!(chooser.cursor, Some(Choice::Preset(_))) { "Workspaces" } else { "Features" })
            .w(px(geometry.drawer_width as f32))
            .max_h(px(geometry.drawer_height as f32))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap_1()
            .p_2()
            .rounded_md()
            .border_1()
            .border_color(rgb(colours.edge))
            .bg(rgb(colours.panel));
        for choice in chooser.choices() {
            let selected = match choice {
                Choice::Preset(preset) => preset == active,
                Choice::Feature(panel) => active_feature == Some(panel),
            };
            let highlighted = chooser.cursor == Some(choice);
            let available = match choice {
                Choice::Preset(_) => Availability::Available,
                Choice::Feature(panel) => availability(panel),
            };
            let description = match choice {
                Choice::Preset(_) if selected => "Current workspace".to_owned(),
                Choice::Preset(_) => "Switch workspace".to_owned(),
                Choice::Feature(panel) => match available {
                    Availability::Available if selected => {
                        format!("Current feature · {}", placement_label(plan.placement(panel)))
                    }
                    Availability::Available => placement_label(plan.placement(panel)).to_owned(),
                    Availability::Unavailable(reason) => format!("Unavailable: {reason}"),
                },
            };
            let intent = activation(choice, |_| available);
            let mut row = div()
                .id(choice.id())
                .role(Role::ListBoxOption)
                .accessibility_id(choice.id())
                .aria_label(choice.label())
                .aria_description(description.clone())
                .aria_selected(selected)
                .min_h(px(44.0))
                .flex_shrink_0()
                .flex()
                .flex_col()
                .px_3()
                .py_2()
                .rounded_md()
                .border_1()
                .border_color(rgb(if highlighted { colours.cursor_edge } else { colours.panel }))
                .bg(rgb(if selected { colours.selected } else { colours.panel }))
                .text_color(rgb(if intent.is_some() { colours.ink } else { colours.muted }))
                .child(div().text_sm().child(choice.label()))
                .child(div().text_xs().text_color(rgb(colours.muted)).child(description));
            if highlighted {
                row = row.aria_active_descendant();
            }
            if let Some(intent) = intent {
                let dispatch = Rc::clone(&dispatch);
                row = row
                    .cursor_pointer()
                    .on_click(cx.listener(move |view, _, window, cx| dispatch(view, intent, window, cx)));
            }
            list = list.child(row);
        }
        list
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::ShellLayout;

    #[test]
    fn ten_choices_stable_cursor_and_explicit_activation() {
        let mut chooser = WorkspaceChooser::default();
        assert_eq!(chooser.activate(|_| Availability::Available), None);
        chooser.open_presets(Layout::Canvas);
        assert_eq!(chooser.choices(), Layout::ALL.map(Choice::Preset));
        let mut ids = std::collections::BTreeSet::new();
        for _ in Layout::ALL {
            if let Some(choice) = chooser.cursor {
                assert!(ids.insert(choice.id()));
                assert_eq!(
                    chooser.activate(|_| Availability::Available),
                    activation(choice, |_| Availability::Available)
                );
            }
            chooser.step(false);
        }
        assert_eq!(chooser.cursor, Some(Choice::Preset(Layout::Canvas)));
        chooser.step(true);
        assert_eq!(chooser.cursor, Some(Choice::Preset(Layout::Studio)));
        chooser.dismiss();
        assert!(chooser.choices().is_empty());
        assert_eq!(chooser.activate(|_| Availability::Available), None);
    }

    #[test]
    fn canvas_only_feature_discovery_keeps_unavailable_explanations() {
        let mut chooser = WorkspaceChooser::default();
        chooser.open_features(Some(Panel::ModelTexture));
        assert_eq!(chooser.choices(), Panel::ALL.map(Choice::Feature));
        let plan = ShellLayout { layout: Layout::Canvas, ..ShellLayout::default() }.plan(320, 240);
        let availability = |panel| {
            if panel == Panel::Tools {
                Availability::Available
            } else {
                Availability::Unavailable("Native control not ported")
            }
        };
        let mut ids = std::collections::BTreeSet::new();
        for _ in Panel::ALL {
            if let Some(choice @ Choice::Feature(panel)) = chooser.cursor {
                assert!(ids.insert(choice.id()));
                assert_eq!(plan.placement(panel), Placement::Drawer);
                assert!(!placement_label(plan.placement(panel)).is_empty());
                assert!(!choice.label().is_empty());
                let expected = if panel == Panel::Tools { Some(ControlIntent::RevealFeature(panel)) } else { None };
                assert_eq!(chooser.activate(availability), expected);
                assert_eq!(activation(choice, availability), expected);
            }
            chooser.step(false);
        }
        assert_eq!(ids.len(), Panel::ALL.len());
        assert_eq!(chooser.cursor, Some(Choice::Feature(Panel::ModelTexture)));
        chooser.step(true);
        assert_eq!(chooser.cursor, Some(Choice::Feature(Panel::TextGraphic)));
    }

    #[test]
    fn live_availability_gate_refuses_stale_context() {
        let mut chooser = WorkspaceChooser::default();
        chooser.open_features(Some(Panel::Animation));
        assert_eq!(chooser.activate(|_| Availability::Available), Some(ControlIntent::RevealFeature(Panel::Animation)));
        assert_eq!(chooser.activate(|_| Availability::Unavailable("No document")), None);
        assert_eq!(chooser.cursor, Some(Choice::Feature(Panel::Animation)));
    }

    #[test]
    fn geometry_bounds_for_all_tiny_and_wide_surfaces() {
        for width in [0, 1, 219, 220, 320, 559, 560, 1600, u32::MAX] {
            for height in [0, 1, 240, 479, 480, 900, u32::MAX] {
                let geometry = ControlGeometry::for_body(width, height);
                assert_eq!(geometry.compact, width < 560);
                assert_eq!(geometry.drawer_width, width.min(380));
                assert_eq!(geometry.drawer_height, height.min(480));
            }
        }
    }

    #[test]
    fn compact_preference_status_never_drops_or_conflates_a_reported_outcome() {
        use PreferenceFeedback::*;
        assert_eq!(Quiet.visible_text(true), None);
        assert_eq!(Quiet.visible_text(false), None);
        let outcomes = [
            (NotSaved, "Workspace not saved", "Workspace changes not saved"),
            (DurabilityUnconfirmed, "Saved; durability unsure", "Workspace saved; durability unconfirmed"),
            (RestoredFallback, "Settings fallback", "Unknown saved workspace setting; using a safe default"),
            (Blocked, "Settings unreadable", "Saved workspace could not be read; changes remain in this session"),
        ];
        let mut unique = std::collections::BTreeSet::new();
        for (status, brief, full) in outcomes {
            assert_eq!(status.text(), Some(full));
            assert_eq!(status.visible_text(false), Some(full));
            assert_eq!(status.visible_text(true), Some(brief));
            assert!(brief.len() < full.len());
            assert!(unique.insert(brief));
        }
    }

    #[test]
    fn preference_feedback_distinguishes_read_write_and_durability() {
        let error = PrefsError::Invalid;
        assert_eq!(PreferenceFeedback::restored(Err(&error)), PreferenceFeedback::Blocked);
        assert_eq!(PreferenceFeedback::restored(Ok(RestoreStatus::Fallback)), PreferenceFeedback::RestoredFallback);
        assert_eq!(PreferenceFeedback::restored(Ok(RestoreStatus::Missing)), PreferenceFeedback::Quiet);
        assert_eq!(PreferenceFeedback::saved(Err(&error)), PreferenceFeedback::NotSaved);
        assert_eq!(PreferenceFeedback::saved(Ok(SaveOutcome::Published)), PreferenceFeedback::DurabilityUnconfirmed);
        assert_eq!(PreferenceFeedback::saved(Ok(SaveOutcome::Synced)).text(), None);
        assert!(PreferenceFeedback::NotSaved.text().is_some());
    }
}
