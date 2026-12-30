//! Focus identities and intent admission for the existing workspace chooser.

use crate::{
    focus_accessibility::{Control, FocusId, OwnerEpoch, Role, Scope},
    layout::{Layout, Panel},
    workspace_controls::{Availability, Choice, ControlIntent, WorkspaceChooser, activation},
};

pub fn workspace_trigger_id(owner: OwnerEpoch, presets: bool) -> FocusId {
    FocusId { owner, control: if presets { 1 } else { 2 } }
}

/// Stable numbers are explicit catalog identities, not the current row index.
pub fn workspace_choice_id(owner: OwnerEpoch, choice: Choice) -> FocusId {
    let control = match choice {
        Choice::Preset(layout) => match layout {
            Layout::Studio => 101,
            Layout::Canvas => 102,
            Layout::Colour => 103,
            Layout::BrushMaterial => 104,
            Layout::LayersComposite => 105,
            Layout::ReferencePerspective => 106,
            Layout::Animation => 107,
            Layout::TypeGraphic => 108,
            Layout::Texture3d => 109,
            Layout::ScientificStudy => 110,
        },
        Choice::Feature(panel) => match panel {
            Panel::Tools => 201,
            Panel::Layers => 202,
            Panel::Colour => 203,
            Panel::Brush => 204,
            Panel::Actions => 205,
            Panel::Adjustments => 206,
            Panel::Reference => 207,
            Panel::Guides => 208,
            Panel::Animation => 209,
            Panel::TextGraphic => 210,
            Panel::ModelTexture => 211,
            Panel::ScientificStudy => 212,
            Panel::PaletteHistory => 213,
            Panel::Library => 214,
            Panel::Files => 215,
            Panel::Settings => 216,
        },
    };
    FocusId { owner, control }
}

pub fn workspace_triggers(
    owner: OwnerEpoch,
    presets_label: String,
    features_label: String,
    tab_order: u32,
) -> [Control; 2] {
    [
        Control {
            id: workspace_trigger_id(owner, true),
            scope: Scope::Workspace,
            role: Role::Button,
            label_key: "Workspace",
            label: presets_label,
            tab_order,
            visible: true,
            enabled: true,
        },
        Control {
            id: workspace_trigger_id(owner, false),
            scope: Scope::Workspace,
            role: Role::Button,
            label_key: "Features",
            label: features_label,
            tab_order: tab_order.saturating_add(1),
            visible: true,
            enabled: true,
        },
    ]
}

pub fn workspace_choices(
    owner: OwnerEpoch,
    chooser: WorkspaceChooser,
    translate: impl Fn(&'static str) -> String,
    availability: impl Fn(Panel) -> Availability,
) -> Vec<Control> {
    chooser
        .choices()
        .into_iter()
        .enumerate()
        .map(|(order, choice)| {
            let enabled = match choice {
                Choice::Preset(_) => true,
                Choice::Feature(panel) => availability(panel) == Availability::Available,
            };
            Control {
                id: workspace_choice_id(owner, choice),
                scope: Scope::Modal(owner),
                role: Role::Button,
                label_key: choice.label(),
                label: translate(choice.label()),
                tab_order: u32::try_from(order).unwrap_or(u32::MAX),
                visible: true,
                enabled,
            }
        })
        .collect()
}

/// Convert an admitted, redeemed activation into the existing workspace chooser
/// intent only after rechecking the current chooser and feature availability.
pub fn workspace_intent(
    id: FocusId,
    workspace_owner: OwnerEpoch,
    modal_owner: Option<OwnerEpoch>,
    chooser: WorkspaceChooser,
    availability: impl Fn(Panel) -> Availability,
) -> Option<ControlIntent> {
    if modal_owner.is_none() {
        if id == workspace_trigger_id(workspace_owner, true) {
            return Some(ControlIntent::OpenPresets);
        }
        if id == workspace_trigger_id(workspace_owner, false) {
            return Some(ControlIntent::OpenFeatures);
        }
    }
    let owner = modal_owner?;
    let choice = chooser.choices().into_iter().find(|choice| id == workspace_choice_id(owner, *choice))?;
    activation(choice, availability)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{collections::BTreeSet, num::NonZeroU64};

    const WORKSPACE: OwnerEpoch = OwnerEpoch(NonZeroU64::MIN);
    const MODAL: OwnerEpoch = OwnerEpoch(NonZeroU64::MIN.saturating_add(1));
    const REPLACEMENT: OwnerEpoch = OwnerEpoch(NonZeroU64::MIN.saturating_add(2));

    #[test]
    fn stable_catalog_focus_ids_are_unique_across_all_28_controls() {
        let ids: BTreeSet<_> = Layout::ALL
            .into_iter()
            .map(|l| workspace_choice_id(WORKSPACE, Choice::Preset(l)))
            .chain(Panel::ALL.into_iter().map(|p| workspace_choice_id(WORKSPACE, Choice::Feature(p))))
            .chain([workspace_trigger_id(WORKSPACE, true), workspace_trigger_id(WORKSPACE, false)])
            .collect();
        assert_eq!(ids.len(), 28);
        for layout in Layout::ALL {
            let choice = Choice::Preset(layout);
            assert_ne!(workspace_choice_id(MODAL, choice), workspace_choice_id(REPLACEMENT, choice));
        }
    }

    #[test]
    fn presets_and_feature_discovery_label_translation_and_disabled_state() {
        let mut chooser = WorkspaceChooser::default();
        chooser.open_presets(Layout::Canvas);
        let controls = workspace_choices(MODAL, chooser, |s| format!("tr({s})"), |_| Availability::Available);
        assert_eq!(controls.len(), 10);
        assert!(controls.iter().all(|c| c.scope == Scope::Modal(MODAL) && c.enabled && c.label.starts_with("tr(")));
        chooser.open_features(None);
        let controls = workspace_choices(MODAL, chooser, str::to_owned, |p| {
            if p == Panel::Tools { Availability::Available } else { Availability::Unavailable("Not mounted") }
        });
        assert_eq!(controls.len(), 16);
        assert_eq!(controls.iter().filter(|c| c.enabled).count(), 1);
        assert!(controls.iter().all(|c| c.visible && !c.label.is_empty()));
        let triggers = workspace_triggers(WORKSPACE, "Workspace: Studio".into(), "Features".into(), 4);
        assert_eq!(triggers.map(|c| c.tab_order), [4, 5]);
    }

    #[test]
    fn admitted_chooser_intents_validate_scope_catalog_and_live_availability() {
        let mut chooser = WorkspaceChooser::default();
        assert_eq!(
            workspace_intent(workspace_trigger_id(WORKSPACE, true), WORKSPACE, None, chooser, |_| {
                Availability::Available
            }),
            Some(ControlIntent::OpenPresets)
        );
        assert_eq!(
            workspace_intent(workspace_trigger_id(WORKSPACE, false), WORKSPACE, None, chooser, |_| {
                Availability::Available
            }),
            Some(ControlIntent::OpenFeatures)
        );
        chooser.open_features(Some(Panel::Animation));
        let id = workspace_choice_id(MODAL, Choice::Feature(Panel::Animation));
        assert_eq!(
            workspace_intent(id, WORKSPACE, Some(MODAL), chooser, |_| Availability::Available),
            Some(ControlIntent::RevealFeature(Panel::Animation))
        );
        assert_eq!(
            workspace_intent(id, WORKSPACE, Some(MODAL), chooser, |_| Availability::Unavailable("No artwork")),
            None
        );
        assert_eq!(workspace_intent(id, WORKSPACE, Some(REPLACEMENT), chooser, |_| Availability::Available), None);
        assert_eq!(
            workspace_intent(workspace_trigger_id(WORKSPACE, true), WORKSPACE, Some(MODAL), chooser, |_| {
                Availability::Available
            }),
            None
        );
        chooser.open_presets(Layout::Studio);
        assert_eq!(workspace_intent(id, WORKSPACE, Some(MODAL), chooser, |_| Availability::Available), None);
        let id = workspace_choice_id(MODAL, Choice::Preset(Layout::ScientificStudy));
        assert_eq!(
            workspace_intent(id, WORKSPACE, Some(MODAL), chooser, |_| Availability::Available),
            Some(ControlIntent::SelectPreset(Layout::ScientificStudy))
        );
    }
}
