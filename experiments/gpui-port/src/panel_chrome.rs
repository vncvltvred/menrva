//! Shared shell-only panel presentation. Actual controls, document commands,
//! focus lifecycle and content accessibility remain with their owners.

use crate::{
    layout::{Panel, Placement},
    workspace_controls::{Availability, Choice},
};

/// Theme tokens are injected by the shell. Accent is used for focus/state,
/// not as a substitute for readable text or as an artwork colour transform.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PanelTokens {
    pub surface: u32,
    pub recessed: u32,
    pub divider: u32,
    pub text: u32,
    pub secondary: u32,
    pub focus: u32,
    pub error: u32,
}

impl PanelTokens {
    /// Matches the experiment's charcoal/quiet crimson shell and warm ink.
    /// Teal is a focus outline, not a second content colour scheme.
    pub const DARK: Self = Self {
        surface: 0x222124,
        recessed: 0x19181a,
        divider: 0x343136,
        text: 0xece7e2,
        secondary: 0xbbb2b5,
        focus: 0x50b8aa,
        error: 0xf09b9f,
    };
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    /// Owner's secondary UI settings, never primary document operations.
    Options,
    Advanced,
    Diagnostics,
    References,
}

impl Section {
    pub const ALL: [Self; 4] = [Self::Options, Self::Advanced, Self::Diagnostics, Self::References];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Options => "Options",
            Self::Advanced => "Advanced",
            Self::Diagnostics => "Diagnostics",
            Self::References => "References",
        }
    }

    pub const fn key(self) -> &'static str {
        match self {
            Self::Options => "options",
            Self::Advanced => "advanced",
            Self::Diagnostics => "diagnostics",
            Self::References => "references",
        }
    }
}

/// Only optional disclosure state, scoped to the current shell session.
/// Panel switches, layout switches, width and document selection do not
/// change it. No preference I/O or artwork reference is held here.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct DisclosureState {
    expanded: [u8; Panel::ALL.len()],
}

impl DisclosureState {
    const fn mask(section: Section) -> u8 {
        match section {
            Section::Options => 1,
            Section::Advanced => 2,
            Section::Diagnostics => 4,
            Section::References => 8,
        }
    }

    pub fn expanded(&self, panel: Panel, section: Section) -> bool {
        self.expanded
            .iter()
            .zip(Panel::ALL)
            .find(|(_, p)| *p == panel)
            .is_some_and(|(flags, _)| flags & Self::mask(section) != 0)
    }

    pub fn set_expanded(&mut self, panel: Panel, section: Section, expanded: bool) {
        if let Some((flags, _)) = self.expanded.iter_mut().zip(Panel::ALL).find(|(_, p)| *p == panel) {
            if expanded {
                *flags |= Self::mask(section);
            } else {
                *flags &= !Self::mask(section);
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanelIntent<A> {
    SetExpanded { panel: Panel, section: Section, expanded: bool },
    Contextual { panel: Panel, action: A },
    DismissDrawer(Panel),
}

/// Owner-defined action identity, label and availability. Identity must be
/// stable and unique inside its panel; do not use translated titles as IDs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContextAction<A> {
    pub key: &'static str,
    pub label: &'static str,
    pub availability: Availability,
    pub action: A,
}

impl<A: Copy> ContextAction<A> {
    pub fn intent(self, panel: Panel) -> Option<PanelIntent<A>> {
        match self.availability {
            Availability::Available => Some(PanelIntent::Contextual { panel, action: self.action }),
            Availability::Unavailable(_) => None,
        }
    }
}

pub fn disclosure_intent<A>(panel: Panel, section: Section, currently_expanded: bool) -> PanelIntent<A> {
    PanelIntent::SetExpanded { panel, section, expanded: !currently_expanded }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanelMode {
    Dock,
    Drawer,
}

impl PanelMode {
    /// A rail is a separate tool owner, not a panel content frame.
    pub const fn from_placement(placement: Placement) -> Option<Self> {
        match placement {
            Placement::Rail => None,
            Placement::Left | Placement::Right | Placement::Bottom => Some(Self::Dock),
            Placement::Drawer => Some(Self::Drawer),
        }
    }

    pub fn dismiss_intent<A>(self, panel: Panel) -> Option<PanelIntent<A>> {
        (self == Self::Drawer).then_some(PanelIntent::DismissDrawer(panel))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanelNotice {
    Info(&'static str),
    Error(&'static str),
    Unavailable(&'static str),
}

impl PanelNotice {
    pub const fn text(self) -> &'static str {
        match self {
            Self::Info(message) | Self::Error(message) | Self::Unavailable(message) => message,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Info(_) => "Information",
            Self::Error(_) => "Error",
            Self::Unavailable(_) => "Unavailable",
        }
    }

    pub const fn blocks_content(self) -> bool {
        matches!(self, Self::Unavailable(_))
    }
}

/// Bounds in logical points. Controls stack when a header cannot fit title
/// plus existing actions; an impossibly tiny area must use outer discovery,
/// not miniature or clipped target rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PanelGeometry {
    pub width: u32,
    pub stacked: bool,
    pub targets_fit: bool,
}

impl PanelGeometry {
    pub const TARGET: u32 = 44;

    pub fn new(width: u32, action_count: usize) -> Self {
        // One header row has 128 points for title, 96 per textual action,
        // plus a narrow gap and margins. Longer translations may still wrap.
        let action_width = u32::try_from(action_count).unwrap_or(u32::MAX).saturating_mul(96);
        Self { width, stacked: width < 160_u32.saturating_add(action_width), targets_fit: width >= Self::TARGET }
    }
}

fn panel_id(panel: Panel, suffix: &str) -> String {
    format!("{}-{}", Choice::Feature(panel).id(), suffix)
}

pub fn section_id(panel: Panel, section: Section) -> String {
    panel_id(panel, section.key())
}

// --- Native presentation, compiled by the GPUI experiment ---
pub mod native {
    use super::*;
    use gpui::{Context, Role, Window, div, prelude::*, px, rgb};
    use std::rc::Rc;

    pub type Dispatch<T, A> = Rc<dyn Fn(&mut T, PanelIntent<A>, &mut Window, &mut Context<T>)>;

    #[derive(Debug, Clone, Copy)]
    pub struct Presentation {
        pub panel: Panel,
        pub mode: PanelMode,
        pub geometry: PanelGeometry,
        pub tokens: PanelTokens,
    }

    /// Explicit caller-owned actions only. Availability captured for render
    /// must be rechecked against live controller state when dispatched.
    fn action_button<T: 'static, A: Copy + 'static>(
        panel: Panel,
        action: ContextAction<A>,
        tokens: PanelTokens,
        dispatch: Dispatch<T, A>,
        cx: &Context<T>,
    ) -> impl IntoElement {
        let id = panel_id(panel, &format!("action-{}", action.key));
        let intent = action.intent(panel);
        let description = match action.availability {
            Availability::Available => None,
            Availability::Unavailable(reason) => Some(format!("Unavailable: {reason}")),
        };
        let mut button = div()
            .id(id.clone())
            .role(Role::Button)
            .accessibility_id(id)
            .aria_label(action.label)
            .min_h(px(PanelGeometry::TARGET as f32))
            .min_w(px(PanelGeometry::TARGET as f32))
            .flex()
            .flex_col()
            .justify_center()
            .px_2()
            .py_1()
            .rounded_md()
            .text_sm()
            .bg(rgb(tokens.recessed))
            .text_color(rgb(if intent.is_some() { tokens.text } else { tokens.secondary }))
            .child(action.label);
        if let Some(description) = description {
            button = button.aria_description(description.clone()).child(div().text_xs().child(description));
        }
        if let Some(intent) = intent {
            button = button
                .cursor_pointer()
                .on_click(cx.listener(move |view, _, window, cx| dispatch(view, intent, window, cx)));
        }
        button
    }

    pub fn header<T: 'static, A: Copy + 'static>(
        presentation: Presentation,
        actions: &[ContextAction<A>],
        dispatch: Dispatch<T, A>,
        cx: &Context<T>,
    ) -> impl IntoElement {
        let Presentation { panel, mode, geometry, tokens } = presentation;
        let mut group = div().flex().gap_1().min_w_0();
        if geometry.stacked {
            group = group.flex_col();
        }
        if geometry.targets_fit {
            for &action in actions {
                group = group.child(action_button(panel, action, tokens, Rc::clone(&dispatch), cx));
            }
            if let Some(intent) = mode.dismiss_intent(panel) {
                let id = panel_id(panel, "dismiss");
                group = group.child(
                    div()
                        .id(id.clone())
                        .role(Role::Button)
                        .accessibility_id(id)
                        .aria_label(format!("Close {}", panel.label()))
                        .min_h(px(PanelGeometry::TARGET as f32))
                        .min_w(px(PanelGeometry::TARGET as f32))
                        .px_2()
                        .py_1()
                        .flex()
                        .items_center()
                        .rounded_md()
                        .text_sm()
                        .text_color(rgb(tokens.text))
                        .cursor_pointer()
                        .on_click(cx.listener(move |view, _, window, cx| dispatch(view, intent, window, cx)))
                        .child("Close"),
                );
            }
        }
        if !geometry.targets_fit && (!actions.is_empty() || mode == PanelMode::Drawer) {
            group =
                group.child(div().text_xs().text_color(rgb(tokens.secondary)).child("Widen panel to access controls"));
        }
        let header = div()
            .id(panel_id(panel, "header"))
            .role(Role::Group)
            .accessibility_id(panel_id(panel, "header"))
            .aria_label(panel.label())
            .min_w_0()
            .flex()
            .gap_2()
            .p_2()
            .border_b_1()
            .border_color(rgb(tokens.divider))
            .child(div().flex_1().min_w_0().text_color(rgb(tokens.text)).text_sm().child(panel.label()))
            .child(group);
        if geometry.stacked { header.flex_col() } else { header.items_center() }
    }

    pub fn notice(panel: Panel, notice: PanelNotice, tokens: PanelTokens) -> impl IntoElement {
        div()
            .id(panel_id(panel, "notice"))
            .role(Role::Status)
            .accessibility_id(panel_id(panel, "notice"))
            .aria_label(notice.label())
            .aria_description(notice.text())
            .flex()
            .flex_col()
            .gap_1()
            .p_2()
            .text_color(rgb(if matches!(notice, PanelNotice::Error(_)) { tokens.error } else { tokens.secondary }))
            .child(div().text_sm().child(notice.label()))
            .child(div().text_xs().child(notice.text()))
    }

    /// Owner constructs content only when expanded; its controls remain in
    /// the owner's view. This is optional grouping, never for primary actions.
    pub fn section<T: 'static, A: Copy + 'static>(
        presentation: Presentation,
        section: Section,
        expanded: bool,
        content: impl FnOnce() -> gpui::AnyElement,
        dispatch: Dispatch<T, A>,
        cx: &Context<T>,
    ) -> impl IntoElement {
        let Presentation { panel, geometry, tokens, .. } = presentation;
        let id = section_id(panel, section);
        let mut toggle = div()
            .id(id.clone())
            .role(Role::Button)
            .accessibility_id(id)
            .aria_expanded(expanded)
            .aria_label(format!("{}: {}", panel.label(), section.label()))
            .min_h(px(PanelGeometry::TARGET as f32))
            .min_w_0()
            .flex()
            .items_center()
            .justify_between()
            .gap_2()
            .px_2()
            .py_1()
            .text_sm()
            .text_color(rgb(tokens.text))
            .child(section.label())
            .child(div().text_xs().text_color(rgb(tokens.secondary)).child(if expanded { "Hide" } else { "Show" }));
        if geometry.targets_fit {
            let intent = disclosure_intent(panel, section, expanded);
            toggle = toggle
                .cursor_pointer()
                .on_click(cx.listener(move |view, _, window, cx| dispatch(view, intent, window, cx)));
        }
        let mut group = div().min_w_0().flex().flex_col().border_t_1().border_color(rgb(tokens.divider)).child(toggle);
        if expanded {
            group = group.child(content());
        }
        group
    }

    /// Common frame; no separate card around every ordinary control. For an
    /// unavailable panel content isn't constructed, and its reason is visible.
    /// The native owner supplies a bounded scroll region for this frame.
    pub fn frame<T: 'static, A: Copy + 'static>(
        presentation: Presentation,
        actions: &[ContextAction<A>],
        message: Option<PanelNotice>,
        content: impl FnOnce() -> gpui::AnyElement,
        dispatch: Dispatch<T, A>,
        cx: &Context<T>,
    ) -> impl IntoElement {
        let Presentation { panel, tokens, .. } = presentation;
        let mut frame = div()
            .id(panel_id(panel, "frame"))
            .role(Role::Group)
            .accessibility_id(panel_id(panel, "frame"))
            .aria_label(panel.label())
            .min_w_0()
            .min_h_0()
            .w_full()
            .flex()
            .flex_col()
            .bg(rgb(tokens.surface))
            .child(header(presentation, actions, dispatch, cx));
        if let Some(message) = message {
            frame = frame.child(notice(panel, message, tokens));
        }
        if !message.is_some_and(PanelNotice::blocks_content) {
            frame = frame.child(content());
        }
        frame
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_panel_section_retains_its_own_disclosure_and_stable_id() {
        let mut ids = std::collections::BTreeSet::new();
        let mut state = DisclosureState::default();
        for panel in Panel::ALL {
            for section in Section::ALL {
                assert!(!state.expanded(panel, section));
                assert!(ids.insert(section_id(panel, section)));
                assert!(!section.label().is_empty());
                state.set_expanded(panel, section, true);
                state.set_expanded(panel, section, true);
            }
        }
        assert_eq!(ids.len(), Panel::ALL.len() * Section::ALL.len());
        state.set_expanded(Panel::Layers, Section::Advanced, false);
        for panel in Panel::ALL {
            for section in Section::ALL {
                assert_eq!(state.expanded(panel, section), (panel, section) != (Panel::Layers, Section::Advanced));
            }
        }
        let mut reverse = DisclosureState::default();
        for panel in Panel::ALL.into_iter().rev() {
            for section in Section::ALL.into_iter().rev() {
                reverse.set_expanded(panel, section, true);
            }
        }
        reverse.set_expanded(Panel::Layers, Section::Advanced, false);
        assert_eq!(state, reverse);
    }

    #[test]
    fn disclosure_expansion_is_an_explicit_idempotent_intent() {
        let mut state = DisclosureState::default();
        let panel = Panel::ScientificStudy;
        let section = Section::Diagnostics;
        let intent = disclosure_intent::<u8>(panel, section, state.expanded(panel, section));
        assert_eq!(intent, PanelIntent::SetExpanded { panel, section, expanded: true });
        assert!(!state.expanded(panel, section));
        if let PanelIntent::SetExpanded { panel, section, expanded } = intent {
            state.set_expanded(panel, section, expanded);
            state.set_expanded(panel, section, expanded);
        }
        assert!(state.expanded(panel, section));
        assert_eq!(
            disclosure_intent::<u8>(panel, section, true),
            PanelIntent::SetExpanded { panel, section, expanded: false }
        );
    }

    #[test]
    fn typed_context_intents_refuse_unavailable_actions_and_dock_dismissal() {
        let action =
            ContextAction { key: "refresh", label: "Refresh", availability: Availability::Available, action: 7 };
        assert_eq!(
            action.intent(Panel::Reference),
            Some(PanelIntent::Contextual { panel: Panel::Reference, action: 7 })
        );
        let unavailable = ContextAction { availability: Availability::Unavailable("No reference loaded"), ..action };
        assert_eq!(unavailable.intent(Panel::Reference), None);
        for placement in [Placement::Left, Placement::Right, Placement::Bottom] {
            assert_eq!(PanelMode::from_placement(placement), Some(PanelMode::Dock));
        }
        assert_eq!(PanelMode::from_placement(Placement::Rail), None);
        assert_eq!(PanelMode::from_placement(Placement::Drawer), Some(PanelMode::Drawer));
        assert_eq!(PanelMode::Dock.dismiss_intent::<u8>(Panel::Brush), None);
        assert_eq!(
            PanelMode::Drawer.dismiss_intent::<u8>(Panel::Brush),
            Some(PanelIntent::DismissDrawer(Panel::Brush))
        );
    }

    #[test]
    fn compact_geometry_retains_safe_target_budget_without_overflow() {
        for width in [0, 1, 43, 44, 159, 160, 255, 256, 351, 352, 480, u32::MAX] {
            for count in [0, 1, 2, 3, usize::MAX] {
                let plan = PanelGeometry::new(width, count);
                assert_eq!(plan.width, width);
                assert_eq!(plan.targets_fit, width >= PanelGeometry::TARGET);
                assert_eq!(plan, PanelGeometry::new(width, count));
            }
        }
        assert!(PanelGeometry::new(255, 1).stacked);
        assert!(!PanelGeometry::new(256, 1).stacked);
        assert!(PanelGeometry::new(351, 2).stacked);
        assert!(!PanelGeometry::new(352, 2).stacked);
    }

    #[test]
    fn unavailable_status_blocks_only_content_and_explains_reason() {
        let unavailable = PanelNotice::Unavailable("Model document required");
        assert!(unavailable.blocks_content());
        assert_eq!(unavailable.label(), "Unavailable");
        assert_eq!(unavailable.text(), "Model document required");
        assert!(!PanelNotice::Info("Ready").blocks_content());
        assert!(!PanelNotice::Error("Failed to save").blocks_content());
        assert_eq!(PanelNotice::Error("Failed to save").label(), "Error");
        assert_eq!(PanelTokens::DARK.surface, 0x222124);
    }
}
