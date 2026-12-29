use super::*;
use crate::brush_panel::{BrushPanel, OILS, TextureRole, WetBristle, WetPigment, WetSettings};
use menrva_core::BrushSetInfo;
use std::sync::Arc;

/// Assemble off the paint path. Retain the library Arc until its owner changes.
pub struct BrushReadout {
    panel: BrushPanel,
    sets: Arc<[BrushSetInfo]>,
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
        Self { panel: panel.clone(), sets, shape, grain }
    }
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
        let mut body = stack()
            .child(p.current.name.clone())
            .child(self.note(format!("Current tool · {:?} · {:.1} canvas px", p.tool, p.diameter)));
        let mut footer = stack();
        if let Some(studio) = &p.studio {
            body = body.child(self.note(if studio.second {
                "Studio · secondary brush"
            } else {
                "Studio · primary brush"
            }));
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
            .child(self.slider("Size", p.size, BrushIntent::Size, cx))
            .child(self.slider("Opacity", p.opacity, BrushIntent::Opacity, cx))
            .child(self.fold(Group::Library, cx));
        if self.group == Some(Group::Library) {
            body = body.child(self.library(v, cx));
        }
        body = body.child(self.fold(Group::Dynamics, cx));
        if self.group == Some(Group::Dynamics) {
            body = body
                .child(self.note("Only used when finger pressure is enabled. Pen input stays independent."))
                .child(self.slider("Finger pressure", p.pressure, BrushIntent::FingerPressure, cx));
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

    fn slider(&self, title: &str, value: f32, make: fn(f32) -> BrushIntent, cx: &Buttons<'_, '_, Self>) -> Div {
        let mut actions = row();
        for amount in [-10_i16, -1, 1, 10] {
            let next = (value + f32::from(amount) / 100.).clamp(0., 1.);
            if value != next {
                actions = actions.child(self.named_button(
                    format!("{title}-{amount}"),
                    format!("{amount:+}"),
                    format!("{title} to {:.1} percent", next * 100.),
                    make(next),
                    cx,
                ));
            }
        }
        stack().child(self.note(format!("{title}  {:.1}%", value * 100.))).child(actions)
    }

    fn library(&self, v: &BrushReadout, cx: &Buttons<'_, '_, Self>) -> Div {
        if v.sets.is_empty() {
            return self.note("The brush library is unavailable.");
        }
        let page = self.library_page.min(v.sets.len() - 1);
        let Some(set) = v.sets.get(page) else { return self.note("Brush set unavailable.") };
        let mut nav = row();
        if page > 0 {
            nav = nav.child(self.button("library-prev", "Previous set", Action::LibraryPage(page - 1), cx));
        }
        if page + 1 < v.sets.len() {
            nav = nav.child(self.button("library-next", "Next set", Action::LibraryPage(page + 1), cx));
        }
        let mut list = stack().child(nav).child(self.note(set.name.clone()));
        for brush in &set.brushes {
            if brush.id == 0 {
                list = list.child(self.note(format!("{} · inactive", brush.name)));
                continue;
            }
            let selected = brush.id == v.panel.current.id;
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
