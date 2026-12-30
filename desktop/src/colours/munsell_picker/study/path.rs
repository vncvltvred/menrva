//! Original path and area study; uses exact source IDs, not book plates.
use crate::colours::{of_hex, srgb};
use egui::{Color32, Sense, Ui, vec2};
use menrva_core::{
    Palettes,
    munsell::{
        chips, notation,
        path::{Kind, Spec, Step, compose, inverse_area, study_receipt},
    },
};

pub(super) struct PathState {
    kind: Kind,
    steps: u8,
    travel: i8,
    value: i8,
    chroma: i8,
    displayable: bool,
    cache: Option<(Spec, Option<Vec<Step>>)>,
    receipt: Option<String>,
    area: bool,
    a: usize,
    b: usize,
    fraction: u8,
    #[cfg(test)]
    save_rect: Option<egui::Rect>,
}
impl Default for PathState {
    fn default() -> Self {
        Self {
            kind: Kind::Flat,
            steps: 8,
            travel: 12,
            value: 6,
            chroma: 2,
            displayable: false,
            cache: None,
            receipt: None,
            area: false,
            a: 0,
            b: 1,
            fraction: 50,
            #[cfg(test)]
            save_rect: None,
        }
    }
}
impl PathState {
    fn refresh(&mut self, anchor: usize) {
        let spec = Spec {
            anchor,
            kind: self.kind,
            steps: self.steps,
            hue_travel: self.travel,
            value: self.value,
            chroma: self.chroma,
            displayable: self.displayable,
        };
        if self.cache.as_ref().is_none_or(|(old, _)| *old != spec) {
            self.cache = Some((spec, compose(spec)));
            self.receipt = None;
        }
    }
    pub(super) fn show(&mut self, ui: &mut Ui, anchor: usize, palettes: &Palettes) {
        ui.label("Compose paths from the selected atlas reference. Coordinate ranking uses chart steps (2.5 H, 1 V, 2 C), not ΔE. Neutral requests match only neutrals; chromatic requests only chromatic chips.");
        ui.horizontal_wrapped(|ui| {
            for k in [Kind::Flat, Kind::Cylindrical, Kind::Conical, Kind::Circuit] {
                if ui.selectable_value(&mut self.kind, k, k.label()).changed() && k == Kind::Circuit {
                    self.travel = 40;
                    self.value = 1;
                    self.chroma = 2;
                }
            }
        });
        ui.add(egui::Slider::new(&mut self.steps, 3..=24).text("Steps"));
        if self.kind == Kind::Circuit {
            ui.horizontal(|ui| {
                ui.selectable_value(&mut self.travel, 40, "Forward");
                ui.selectable_value(&mut self.travel, -40, "Reverse");
            });
            ui.label("Closed full turn. V/C controls are signed excursions from start.");
            ui.add(egui::Slider::new(&mut self.value, -10..=10).text("V excursion"));
            ui.add(egui::Slider::new(&mut self.chroma, -38..=38).text("C excursion"));
        } else {
            ui.add(egui::Slider::new(&mut self.travel, -40..=40).text("Hue travel (page steps)"));
            if self.kind != Kind::Flat {
                ui.add(egui::Slider::new(&mut self.value, 0..=10).text("End V"));
            }
            if self.kind != Kind::Cylindrical {
                ui.add(egui::Slider::new(&mut self.chroma, 0..=38).text("End C"));
            }
        }
        ui.checkbox(&mut self.displayable, "Constrain chosen references to sRGB");
        self.refresh(anchor);
        let Some((spec, Some(steps))) = self.cache.as_ref() else {
            ui.label("No valid path: choose a chromatic anchor, nonzero hue travel and V/C within the atlas bounds.");
            return;
        };
        let atlas = chips();
        let Some(last) = steps.len().checked_sub(1) else { return };
        let resolve = |s: &Step| atlas.get(s.selected).zip(atlas.get(s.nearest));
        let Some(can_save) = steps.iter().try_fold(true, |ok, s| {
            let (chosen, _) = resolve(s)?;
            Some(ok && chosen.in_gamut)
        }) else {
            ui.label(menrva_core::tr("Target unavailable"));
            return;
        };
        if ui.button("Copy path coordinates").clicked() {
            let mut report = study_receipt(*spec, steps);
            report.push_str("Requested H(0–100) | V | C\tchosen\tΔH | ΔV | ΔC\tnearest overall\n");
            for s in steps {
                let Some((chosen, nearest)) = resolve(s) else { return };
                report.push_str(&format!(
                    "{:?} | {:.3} | {:.3}\t{}\t{:?} | {:+.3} | {:+.3}\t{}\n",
                    s.requested.hue,
                    s.requested.value,
                    s.requested.chroma,
                    notation(chosen),
                    s.hue_delta,
                    s.value_delta,
                    s.chroma_delta,
                    notation(nearest)
                ));
            }
            ui.ctx().copy_text(report);
        }
        let save = ui.add_enabled(can_save, egui::Button::new("Save ordered native palette"));
        #[cfg(test)]
        {
            self.save_rect = Some(save.rect);
        }
        if save.clicked() {
            self.receipt = palettes.add_munsell_path(*spec).map(|r| {
                if let Some(message) = r.persistence_notice() {
                    message.to_owned()
                } else if r.added {
                    "Saved order and source notation in the palette note.".into()
                } else {
                    "This exact path is already in palettes.".into()
                }
            });
        }
        if !can_save {
            ui.label("Some targets are outside sRGB. Choose sRGB-constrained references explicitly before exporting (no silent clipping or omitted steps).");
        }
        if let Some(r) = &self.receipt {
            ui.label(r);
        }
        ui.checkbox(&mut self.area, "Area and accent composition study");
        if self.area {
            self.a = self.a.min(last);
            self.b = self.b.min(last);
            ui.add(egui::Slider::new(&mut self.a, 0..=last).text("A step (zero-based)"));
            ui.add(egui::Slider::new(&mut self.b, 0..=last).text("B step (zero-based)"));
            let Some((a, b)) = steps.get(self.a).zip(steps.get(self.b)) else { return };
            let Some((left, right)) = atlas.get(a.selected).zip(atlas.get(b.selected)) else { return };
            ui.label(format!("A {} · B {}", notation(left), notation(right)));
            if !left.in_gamut || !right.in_gamut {
                ui.label("Area plate contains clipped display previews.");
            }
            ui.add(egui::Slider::new(&mut self.fraction, 0..=100).text("A %"));
            ui.label(format!("A {}% · B {}%", self.fraction, 100 - self.fraction));
            let plate = |ui: &mut Ui, p: f64| {
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width().max(80.), 26.), Sense::hover());
                let x = r.left() + r.width() * p as f32 / 100.;
                let l = egui::Rect::from_min_max(r.min, egui::pos2(x, r.bottom()));
                let rr = egui::Rect::from_min_max(egui::pos2(x, r.top()), r.max);
                ui.painter().rect_filled(l, 0, srgb(of_hex(left.rgb)));
                ui.painter().rect_filled(rr, 0, srgb(of_hex(right.rgb)));
            };
            ui.label("Equal areas");
            plate(ui, 50.);
            ui.label("Your proportions");
            plate(ui, f64::from(self.fraction));
            if let Some(p) = inverse_area(a.selected, b.selected) {
                ui.label(format!("Historical inverse V×C heuristic: A {p:.2}% · B {:.2}%", 100. - p));
                plate(ui, p);
            } else {
                ui.label("Inverse V×C unavailable for neutral or zero nominal weight.");
            }
            ui.label("Compare emphasis, dominance and contrast. Historical composition exercise only: not a beauty criterion or optical law.");
        }
        for (n, s) in steps.iter().enumerate() {
            let Some((c, nearest)) = resolve(s) else { return };
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(24., 24.), Sense::hover());
                ui.painter().rect_filled(r, 2, srgb(of_hex(c.rgb)));
                if !c.in_gamut {
                    ui.painter().line_segment([r.left_top(), r.right_bottom()], egui::Stroke::new(2., Color32::BLACK));
                }
                ui.label(format!(
                    "{} · {}{}{}",
                    n + 1,
                    notation(c),
                    if s.exact { " (exact)" } else { " (nearest chart)" },
                    if s.repeated { " · repeat" } else { "" }
                ));
            });
            if !c.in_gamut {
                ui.label("Outside sRGB; clipped preview.");
            }
            let h = s.requested.hue.map_or("N".into(), |h| format!("{h:.2}"));
            let dh = s.hue_delta.map_or("n/a".into(), |h| format!("{h:+.2}"));
            ui.label(format!(
                "Request H {h} V {:.2} C {:.2}\nΔH {dh} ΔV {:+.2} ΔC {:+.2}",
                s.requested.value, s.requested.chroma, s.value_delta, s.chroma_delta
            ));
            if s.selected != s.nearest {
                ui.label(format!("Unconstrained nearest: {}", notation(nearest)));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_path_panel_explicit_save_preserves_repeat_indices() {
        let file = std::env::temp_dir().join(format!("procraft-path-panel-{}.json", std::process::id()));
        let _ = std::fs::remove_file(&file);
        let palettes = Palettes::open(file.to_string_lossy().into_owned());
        let before = palettes.list();
        let default = palettes.default_palette();
        let anchor = menrva_core::munsell::lookup_notation("5R 5/2").unwrap();
        let mut state = PathState { steps: 24, travel: 1, chroma: 2, displayable: true, ..Default::default() };
        let ctx = egui::Context::default();
        let frame = |s: &mut PathState, events: Vec<egui::Event>| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(720., 1200.))),
                    events,
                    ..Default::default()
                },
                |ui| s.show(ui, anchor, palettes.as_ref()),
            );
            output.textures_delta.clear();
        };
        frame(&mut state, vec![]);
        frame(&mut state, vec![]);
        let p = state.save_rect.unwrap().center();
        let expected = state.cache.as_ref().unwrap().1.as_ref().unwrap();
        assert!(expected.iter().any(|p| p.repeated));
        let colors: Vec<u32> = expected.iter().map(|p| chips()[p.selected].rgb).collect();
        assert_eq!(palettes.list(), before);
        for pressed in [true, false] {
            frame(
                &mut state,
                vec![
                    egui::Event::PointerMoved(p),
                    egui::Event::PointerButton {
                        pos: p,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            );
        }
        let saved = palettes.list();
        assert_eq!(saved.len(), before.len() + 1);
        assert_eq!(saved.last().unwrap().colors.iter().flatten().copied().collect::<Vec<_>>(), colors);
        assert_eq!(palettes.default_palette(), default);
        let draft = palettes.note_draft((saved.len() - 1) as u32).unwrap();
        assert!(draft.note().contains("[repeat]"));
        let _ = std::fs::remove_file(file);
    }
}
