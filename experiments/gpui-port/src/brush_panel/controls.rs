use super::*;
use crate::brush_panel::{BrushPanel, OILS, TextureRole, WetBristle, WetPigment, WetSettings};
use menrva_core::{BrushInfo, BrushSetInfo};
use std::sync::Arc;

/// Assemble off the paint path. Retain the library Arc until its owner changes.
pub struct BrushReadout {
    panel: BrushPanel,
    sets: Arc<[BrushSetInfo]>,
    selected: Option<(usize, usize)>,
    studio_name: Option<String>,
    shape: Vec<String>,
    grain: Vec<String>,
}

impl BrushReadout {
    pub fn new(panel: &BrushPanel, sets: Arc<[BrushSetInfo]>) -> Self {
        let (shape, grain) = if panel.studio.as_ref().is_some_and(|s| s.editable) {
            (TextureRole::Shape.choices(), TextureRole::Grain.choices())
        } else {
            (Vec::new(), Vec::new())
        };
        // Resolve once from the detached edition. Studio may still own A after the tool switches to C.
        let selected = selected_preset(&sets, &panel.current);
        let studio_name = panel.studio.as_ref().and_then(|s| unique_brush_name(&sets, s.brush_id)).map(str::to_owned);
        Self { panel: panel.clone(), sets, selected, studio_name, shape, grain }
    }
}

fn unique_brush_name(sets: &[BrushSetInfo], id: u64) -> Option<&str> {
    if id == 0 {
        return None;
    }
    let mut matches = sets.iter().flat_map(|set| &set.brushes).filter(|brush| brush.id == id);
    let name = matches.next()?.name.as_str();
    (matches.next().is_none() && !name.trim().is_empty()).then_some(name)
}

// The tool and library are separate reads. Only mark an unambiguous match in this edition.
// A set's remembered choice can belong to a different tool.
fn selected_preset(sets: &[BrushSetInfo], current: &BrushInfo) -> Option<(usize, usize)> {
    let page = usize::try_from(current.set).ok()?;
    let row = usize::try_from(current.index).ok()?;
    let set = sets.get(page)?;
    if set.id == 0 || set.brushes.get(row)? != current {
        return None;
    }
    unique_brush_name(sets, current.id)?;
    Some((page, row))
}

fn shown_page(browsed: Option<usize>, selected: Option<(usize, usize)>, count: usize) -> Option<usize> {
    browsed
        .filter(|&p| p < count)
        .or_else(|| selected.map(|(p, _)| p).filter(|&p| p < count))
        .or_else(|| (count > 0).then_some(0))
}

fn tool_heading(current: &BrushInfo, selected_set: Option<&BrushSetInfo>) -> String {
    let name = if current.name.trim().is_empty() { "Name unavailable" } else { &current.name };
    let id = if current.id == 0 { String::new() } else { format!(" · ID {}", current.id) };
    match selected_set {
        Some(set) => format!("Selected tool brush · {name}{id}\nSet · {}", set.name),
        None => format!("Tool brush · {name}{id}\nLibrary match unavailable"),
    }
}

fn owner_heading(id: &'static str, text: String) -> Stateful<Div> {
    div().id(id).role(Role::Label).aria_label(text.clone()).min_w_0().flex_shrink_0().child(text)
}

impl Inspector {
    fn brush_choice(
        &self,
        id: impl Into<String>,
        kind: &str,
        label: &str,
        action: BrushIntent,
        selected: bool,
        cx: &Buttons<'_, '_, Self>,
    ) -> Stateful<Div> {
        let name = if selected { format!("{kind} · {label} · selected") } else { format!("{kind} · {label}") };
        #[cfg(feature = "native-viewport")]
        if self.preview_only {
            let text = if selected { format!("✓ {label}") } else { label.to_owned() };
            return self.named_button(id, text, name, action, cx);
        }
        self.named_button(id, label, name, action, cx).aria_selected(selected).bg(rgb(if selected {
            CRIMSON
        } else {
            PANEL
        }))
    }

    pub(super) fn brush(&self, v: &BrushReadout, cx: &Buttons<'_, '_, Self>) -> (Div, Div) {
        let p = &v.panel;
        let selected_set = v.selected.and_then(|(page, _)| v.sets.get(page));
        let mut body = stack()
            .child(owner_heading("brush-selected-tool", tool_heading(&p.current, selected_set)))
            .child(self.note(format!("{:?} · nominal diameter {:.1} canvas px", p.tool, p.diameter)))
            .child(self.note("Size uses a nonlinear scale. Actual stroke width can vary."));
        if p.oil.is_some() || p.wet.is_some() {
            body = body.child(self.note("Ordinary brush dynamics are inactive in this material mode."));
        }
        let mut footer = stack();
        if let Some(studio) = &p.studio {
            let name = v.studio_name.as_deref().unwrap_or("Name unavailable");
            let part = if studio.second { "Secondary" } else { "Primary" };
            body = body
                .child(owner_heading("brush-studio-owner", format!("Studio brush · {name} · ID {}", studio.brush_id)))
                .child(self.note(format!("{part} · working masks · white paints")));
            for (role, group, texture, choices) in [
                (TextureRole::Shape, Group::Shape, &studio.shape, &v.shape),
                (TextureRole::Grain, Group::Grain, &studio.grain, &v.grain),
            ] {
                body = body.child(self.fold(group, cx)).child(self.note(texture.label()));
                if self.group == Some(group) && studio.editable {
                    body = body.child(self.sources(role, choices, cx));
                }
            }
            if studio.editable {
                footer = footer
                    .child(self.note("Library sources only. Image import and procedural editing unavailable."))
                    .child(
                        row()
                            .child(self.button("cancel-studio", "Cancel", BrushIntent::CancelStudio, cx))
                            .child(self.commit_button("keep-studio", "Keep changes", BrushIntent::KeepStudio, cx)),
                    );
            } else {
                footer = footer.child(self.note("Another editor owns this Studio session."));
            }
            return (body, footer);
        }

        body = body
            .child(self.slider("brush-size", "Size control", p.size, BrushIntent::Size, cx))
            .child(self.slider("brush-opacity", "Opacity control", p.opacity, BrushIntent::Opacity, cx))
            .child(self.fold(Group::Library, cx));
        if self.group == Some(Group::Library) {
            body = body.child(self.library(v, cx));
        }
        body = body.child(self.fold(Group::Dynamics, cx));
        if self.group == Some(Group::Dynamics) {
            let usage = "The stored setting applies only when finger pressure is enabled. Live finger pressure is unavailable here.";
            body = body.child(self.note(usage).id("brush-finger-usage").role(Role::Label).aria_label(usage)).child(
                self.slider(
                    "brush-finger-pressure",
                    "Stored finger pressure",
                    p.pressure,
                    BrushIntent::FingerPressure,
                    cx,
                ),
            );
        }
        if p.current.id != 0 {
            body = body.child(self.button("open-studio", "Edit shape and grain", BrushIntent::BeginStudio, cx));
        } else {
            body = body.child(self.note("No editable library brush."));
        }
        let oil = p.oil.map_or("Off", |s| s.label());
        let wet = match (&p.wet_label, p.wet) {
            (Some(label), _) => label.as_str(),
            (None, None) => "Off",
            (None, Some(_)) if p.spectral => "Wet material · slot unavailable",
            (None, Some(_)) => "Unknown material",
        };
        body = body.child(self.fold(Group::Oil, cx)).child(self.note(oil));
        if self.group == Some(Group::Oil) {
            if p.canvas_ready && !p.spectral {
                let mut bank = row();
                for preset in OILS {
                    let selected = p.oil == Some(preset);
                    bank = bank.child(self.brush_choice(
                        preset.label(),
                        "Oil preset",
                        preset.label(),
                        BrushIntent::LiveOil(Some(preset)),
                        selected,
                        cx,
                    ));
                }
                body = body.child(self.note("Virtual relief. Enabling replaces active Wet Material.")).child(bank);
            } else {
                body = body.child(
                    self.note("Live Oil requires a ready canvas without prepared, bound or unresolved material."),
                );
            }
            if p.oil.is_some() {
                body = body.child(self.button("oil-off", "Exit live oil", BrushIntent::LiveOil(None), cx));
            }
        }
        body = body.child(self.fold(Group::Wet, cx)).child(self.note(wet));
        if self.group == Some(Group::Wet) {
            body = body.child(self.wet(p, cx));
        }
        if let Some(receipt) = &p.receipt {
            footer = footer.child(self.note(format!(
                "Last wet stroke · {} px\nIn {} · returned {}\nPicked {} · deposited {}",
                receipt.pixels, receipt.introduced, receipt.returned, receipt.picked, receipt.deposited
            )));
        }
        (body, footer)
    }

    fn slider(
        &self,
        key: &'static str,
        title: &str,
        value: f32,
        make: fn(f32) -> BrushIntent,
        cx: &Buttons<'_, '_, Self>,
    ) -> Div {
        let mut actions = row();
        for amount in [-10_i16, -1, 1, 10] {
            let next = (value + f32::from(amount) / 100.).clamp(0., 1.);
            if value != next {
                actions = actions.child(self.named_button(
                    format!("{key}-{amount}"),
                    format!("{amount:+}"),
                    format!("{title} to {:.1} percent", next * 100.),
                    make(next),
                    cx,
                ));
            }
        }
        let current = format!("{title}  {:.1}%", value * 100.);
        stack().child(self.note(current.clone()).id(key).role(Role::Label).aria_label(current)).child(actions)
    }

    fn library(&self, v: &BrushReadout, cx: &Buttons<'_, '_, Self>) -> Div {
        let Some(page) = shown_page(self.library_page, v.selected, v.sets.len()) else {
            return stack().child(owner_heading("brush-browsed-set", "The brush library is unavailable.".into()));
        };
        let Some(set) = v.sets.get(page) else { return self.note("Brush set unavailable.") };
        let mut nav = row();
        if page > 0 {
            nav = nav.child(self.button("library-prev", "Previous set", Action::LibraryPage(page - 1), cx));
        }
        if page + 1 < v.sets.len() {
            nav = nav.child(self.button("library-next", "Next set", Action::LibraryPage(page + 1), cx));
        }
        let title = format!("Browsing · {} · set {} of {}", set.name, page + 1, v.sets.len());
        let mut list = stack().child(nav).child(owner_heading("brush-browsed-set", title));
        for (index, brush) in set.brushes.iter().enumerate() {
            if brush.id == 0 {
                let text = format!("{} · inactive", brush.name);
                list = list.child(
                    self.note(text.clone())
                        .id(format!("brush-inactive-{page}-{index}"))
                        .role(Role::Label)
                        .aria_label(text),
                );
                continue;
            }
            let selected = v.selected == Some((page, index));
            list = list.child(self.brush_choice(
                format!("brush-{}", brush.id),
                "Brush",
                &brush.name,
                BrushIntent::Select(brush.id),
                selected,
                cx,
            ));
        }
        list
    }

    fn sources(&self, role: TextureRole, choices: &[String], cx: &Buttons<'_, '_, Self>) -> Div {
        const COUNT: usize = 6;
        if choices.is_empty() {
            return self.note("No library sources available.");
        }
        let page = self.texture_page.min((choices.len() - 1) / COUNT);
        let mut panel = stack();
        for (index, label) in choices.iter().enumerate().skip(page * COUNT).take(COUNT) {
            let Ok(code) = u32::try_from(index) else { continue };
            panel = panel.child(self.named_button(
                format!("{}-{code}", role.label()),
                label.clone(),
                format!("{} · {label}", role.label()),
                BrushIntent::Source(role, code),
                cx,
            ));
        }
        let mut nav = row();
        if page > 0 {
            nav = nav.child(self.button("texture-prev", "Previous", Action::Textures(page - 1), cx));
        }
        if page + 1 < choices.len().div_ceil(COUNT) {
            nav = nav.child(self.button("texture-next", "Next", Action::Textures(page + 1), cx));
        }
        panel.child(nav)
    }

    fn wet(&self, p: &BrushPanel, cx: &Buttons<'_, '_, Self>) -> Div {
        let mut panel = stack().child(self.note("Finite virtual stock per stroke. Amounts are model units."));
        if p.spectral {
            panel = panel.child(self.note("Science Studio is read-only. Slot and aging edits are unavailable here."));
        } else if !p.canvas_ready {
            panel = panel.child(self.note("Wet contact requires an attached canvas."));
        } else if let Some(s) = p.wet {
            panel = panel.child(self.note(format!(
                "{} · {} bristles · {} contact",
                s.material.label(),
                s.bristle.label(),
                if s.continuous_contact { "continuous" } else { "discrete" }
            )));
            let mut pigments = row();
            for material in WetPigment::ALL {
                let selected = s.material == material;
                pigments = pigments.child(self.brush_choice(
                    format!("wet-{}", material.label()),
                    "Material",
                    material.label(),
                    BrushIntent::Wet(Some(WetSettings { material, ..s })),
                    selected,
                    cx,
                ));
            }
            let mut tips = row();
            for bristle in WetBristle::ALL {
                let selected = s.bristle == bristle;
                tips = tips.child(self.brush_choice(
                    format!("tip-{}", bristle.label()),
                    "Bristles",
                    bristle.label(),
                    BrushIntent::Wet(Some(WetSettings { bristle, ..s })),
                    selected,
                    cx,
                ));
            }
            panel = panel
                .child(pigments)
                .child(tips)
                .child(self.note(format!("Stroke load {} · binder {}/1024", s.stroke_load, s.binder_share)));
            let mut edits = row();
            for change in [-64_i16, 64] {
                let binder_share = s.binder_share.saturating_add_signed(change).min(1024);
                if binder_share != s.binder_share {
                    edits = edits.child(self.named_button(
                        format!("binder-{change}"),
                        format!("Binder {change:+}"),
                        format!("Binder to {binder_share} of 1024"),
                        BrushIntent::Wet(Some(WetSettings { binder_share, ..s })),
                        cx,
                    ));
                }
            }
            panel = panel.child(edits);
        } else {
            panel = panel.child(self.note("Enabling replaces active live oil.")).child(self.button(
                "wet-start",
                "Start Wet Material",
                BrushIntent::Wet(Some(WetSettings::default())),
                cx,
            ));
        }
        if p.wet.is_some() {
            panel = panel.child(self.button("wet-exit", "Exit Wet Material", BrushIntent::Wet(None), cx));
        }
        panel.child(self.note(if p.native_paper {
            "Paper contact available."
        } else {
            "No native paper contact available."
        }))
    }
}

#[cfg(test)]
mod brush_identity_tests {
    use super::{BrushSetInfo, selected_preset, shown_page, tool_heading, unique_brush_name};
    use menrva_core::BrushInfo;

    fn library(id: u64, name: &str) -> BrushSetInfo {
        BrushSetInfo {
            name: "Set".into(),
            brushes: vec![BrushInfo { set: 0, index: 0, id, name: name.into() }],
            icon: 0,
            chosen: Some(0),
            id: 8,
        }
    }

    #[test]
    fn opening_follows_the_tool_even_with_duplicate_names_and_other_remembered_choices() {
        let current = BrushInfo { set: 1, index: 1, id: 27, name: "Ink".into() };
        let mut second = library(22, "Ink");
        second.name = "Drawing".into();
        second.id = 9;
        second.brushes = vec![BrushInfo { set: 1, index: 0, id: 22, name: "Ink".into() }, current.clone()];
        let sets = [library(17, "Ink"), second];
        let selected = selected_preset(&sets, &current);
        assert_eq!(selected, Some((1, 1)));
        assert_eq!(shown_page(None, selected, sets.len()), Some(1));
        assert_eq!(shown_page(Some(0), selected, sets.len()), Some(0));
        assert_eq!(shown_page(Some(2), selected, sets.len()), Some(1));
        assert_eq!(selected_preset(&sets, &current), selected);
        let heading = tool_heading(&current, selected.and_then(|(page, _)| sets.get(page)));
        assert_eq!(heading, "Selected tool brush · Ink · ID 27\nSet · Drawing");
    }

    #[test]
    fn conflicting_or_inactive_editions_cannot_claim_selection() {
        let current = BrushInfo { set: 0, index: 0, id: 17, name: "A".into() };
        let mut inactive = library(17, "A");
        inactive.id = 0;
        for sets in [
            vec![],
            vec![inactive],
            vec![library(27, "A")],
            vec![library(17, "Renamed")],
            vec![library(17, "A"), library(17, "B")],
            vec![library(27, "B"), library(17, "A")],
        ] {
            assert_eq!(selected_preset(&sets, &current), None);
        }
        let missing = BrushInfo { id: 0, ..current.clone() };
        assert_eq!(selected_preset(&[library(0, "A")], &missing), None);
        assert_eq!(tool_heading(&missing, None), "Tool brush · A\nLibrary match unavailable");
        assert_eq!(tool_heading(&current, None), "Tool brush · A · ID 17\nLibrary match unavailable");
        assert_eq!(shown_page(None, None, 0), None);
        assert_eq!(shown_page(None, None, 2), Some(0));
    }

    #[test]
    fn studio_follows_its_own_id_across_selection_rename_and_reorder() {
        let mut brushes = library(17, "A");
        assert_eq!(unique_brush_name(&[brushes.clone()], 17), Some("A"));
        brushes.brushes.insert(0, BrushInfo { set: 0, index: 0, id: 27, name: "C".into() });
        if let Some(a) = brushes.brushes.get_mut(1) {
            a.name = "Renamed A".into();
            a.index = 1;
        }
        let sets = [brushes];
        assert_eq!(unique_brush_name(&sets, 17), Some("Renamed A"));
        assert_eq!(unique_brush_name(&sets, 27), Some("C"));
    }

    #[test]
    fn missing_inactive_blank_or_ambiguous_studio_names_stay_unavailable() {
        assert_eq!(unique_brush_name(&[], 17), None);
        assert_eq!(unique_brush_name(&[library(0, "Unused")], 0), None);
        assert_eq!(unique_brush_name(&[library(27, "C")], 17), None);
        assert_eq!(unique_brush_name(&[library(17, "  ")], 17), None);
        assert_eq!(unique_brush_name(&[library(17, "A"), library(17, "B")], 17), None);
    }
}

#[cfg(test)]
#[test]
fn owner_headings_are_named_inert_labels_across_renames() {
    use gpui::accesskit::{Action as AccessibleAction, Node};
    for (id, name) in [
        ("brush-selected-tool", "Selected tool brush · C · ID 27\nSet · Drawing"),
        ("brush-selected-tool", "Tool brush · A\nLibrary match unavailable"),
        ("brush-browsed-set", "Browsing · Ink · set 1 of 2"),
        ("brush-studio-owner", "Studio brush · A · ID 17"),
        ("brush-studio-owner", "Studio brush · Renamed A · ID 17"),
        ("brush-studio-owner", "Studio brush · Name unavailable · ID 17"),
    ] {
        let heading = owner_heading(id, name.into());
        assert_eq!(gpui::Element::id(&heading), Some(id.into()));
        assert_eq!(gpui::Element::a11y_role(&heading), Some(Role::Label));
        let mut node = Node::new(Role::Label);
        gpui::Element::write_a11y_info(&heading, &mut node);
        assert_eq!(node.label(), Some(name));
        assert!(!node.supports_action(AccessibleAction::Click));
        assert!(!node.supports_action(AccessibleAction::Focus));
    }
}
