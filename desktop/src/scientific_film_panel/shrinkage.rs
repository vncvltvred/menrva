//! Same-film elastic restraint experiment. This private child has no
//! CanvasSession, image, file, pigment library, material or time owner.
use egui::{Color32, Rect, Sense, Stroke, Ui, pos2, vec2};
use menrva_core::{
    paint_film_lab::shrinkage::{self as lab, ComparisonInput, FrameResponse, LayerResponse, Material, Receipt},
    tr,
};

const LENGTH_MAGNIFICATION: f32 = 4.;
const FILM_KEY: Color32 = Color32::from_rgb(198, 152, 84);
const SUPPORT_KEY: Color32 = Color32::from_rgb(125, 158, 179);
const ACTUAL_KEY: Color32 = Color32::from_rgb(147, 184, 154);

#[derive(Default)]
pub(super) struct ShrinkagePanel {
    input: ComparisonInput,
    #[cfg(test)]
    targets: [Option<Rect>; 6],
}
impl ShrinkagePanel {
    #[cfg(test)]
    pub(super) fn evidence(&self) -> (ComparisonInput, Result<lab::Comparison, lab::Error>) {
        (self.input, self.input.compare())
    }
    pub(super) fn show(&mut self, ui: &mut Ui) {
        ui.strong(tr("One film, four restraints"));
        ui.small(tr("Synthetic virtual example: compare the same film as a free strip, a floating bonded pair, a pair with a compliant frame, and a pair held at an exact reference length."));
        ui.small(tr("Uniform uniaxial small-strain elastic model only. Film and backing are perfectly bonded where present. No bending, slip, fracture, chemical aging, physical time, material loss, or real-paint calibration."));
        ui.separator();
        material_controls(ui, tr("Film"), &mut self.input.film);
        material_controls(ui, tr("Backing"), &mut self.input.support);
        ui.horizontal_wrapped(|ui| {
            let stable = ui.button(tr("Stable backing"));
            #[cfg(test)]
            {
                self.targets[0] = Some(stable.rect);
            }
            if stable.clicked() {
                self.input.support.free_strain = 0.;
            }
            let match_film = ui.button(tr("Match backing to film"));
            #[cfg(test)]
            {
                self.targets[1] = Some(match_film.rect);
            }
            if match_film.clicked() {
                self.input.support.free_strain = self.input.film.free_strain;
            }
        });
        ui.small(tr("Negative preferred strain means contraction; for example −0.02 is −2% length change. Stiffness, thickness, forces and energy use virtual units, not MPa, millimeters, joules or pigment names."));
        ui.separator();
        ui.strong(tr("Frame and chosen preferred change"));
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Virtual frame spring stiffness"));
            ui.add(
                egui::DragValue::new(&mut self.input.frame_stiffness)
                    .range(0.0..=lab::MAX_FRAME_STIFFNESS)
                    .speed(0.25)
                    .max_decimals(4),
            );
            let free_spring = ui.button(tr("Set spring to zero"));
            #[cfg(test)]
            {
                self.targets[5] = Some(free_spring.rect);
            }
            if free_spring.clicked() {
                self.input.frame_stiffness = 0.;
            }
            ui.label(tr("Frame reference strain (fraction)"));
            ui.add(
                egui::DragValue::new(&mut self.input.frame_reference_strain)
                    .range(-lab::MAX_FREE_STRAIN..=lab::MAX_FREE_STRAIN)
                    .speed(0.0005)
                    .max_decimals(5),
            );
        });
        ui.add(
            egui::Slider::new(&mut self.input.fraction, 0.0..=1.)
                .text(tr("Chosen fraction of preferred film/backing changes")),
        );
        ui.small(tr("The chosen fraction scales film and backing preferred strains only. Frame reference is independent, so a nonzero frame reference can still load the model at fraction zero. This is not a clock or a curing-rate model."));
        ui.horizontal_wrapped(|ui| {
            let zero = ui.button(tr("Zero preferred change"));
            #[cfg(test)]
            {
                self.targets[2] = Some(zero.rect);
            }
            if zero.clicked() {
                self.input.fraction = 0.;
            }
            let full = ui.button(tr("Full preferred change"));
            #[cfg(test)]
            {
                self.targets[3] = Some(full.rect);
            }
            if full.clicked() {
                self.input.fraction = 1.;
            }
            let reset = ui.button(tr("Reset shrinkage example"));
            #[cfg(test)]
            {
                self.targets[4] = Some(reset.rect);
            }
            if reset.clicked() {
                self.input = ComparisonInput::default();
            }
        });
        ui.separator();
        let comparison = match self.input.compare() {
            Ok(c) => c,
            Err(e) => {
                // Never present an earlier comparison as the failed configuration.
                ui.colored_label(ui.visuals().warn_fg_color, tr(e.label()));
                return;
            }
        };
        ui.small(tr("Length diagrams use the same reference length and magnify strain differences ×4. Top: film preferred; middle: backing preferred, if present; bottom: actual shared strain. Colors are categories, not pigment. Signs and modeled numbers below carry the interpretation; hover for finer numerical details."));
        for (name, value) in [
            (tr("Free film · no backing or frame"), comparison.free_film),
            (tr("Bonded pair · no frame"), comparison.bonded),
            (tr("Bonded pair · compliant frame"), comparison.compliant),
            (tr("Bonded pair · fixed reference"), comparison.fixed),
        ] {
            comparison_row(ui, name, value);
        }
        ui.small(tr("The layer resultants and frame balancing force sum to zero within floating-point arithmetic. Stored energies are the sum of squared elastic mismatches. A fixed frame has a reaction but no modeled elastic stiffness or spring energy. No crack, failure risk, or physical-paint prediction is computed."));
        ui.small(tr("Research basis: Janas et al. (2022), shrinkage and mechanical properties of aged oil paints; Mecklenburg et al. (1994), restraint and internal stress. Parameters above are synthetic and independent of those specimens."));
        ui.hyperlink_to(tr("Janas et al. 2022 · primary study"), "https://doi.org/10.1186/s40494-022-00814-2");
        ui.hyperlink_to(
            tr("Mecklenburg et al. 1994 · primary study"),
            "https://cool.culturalheritage.org/jaic/articles/jaic33-02-007.html",
        );
    }
}
fn material_controls(ui: &mut Ui, label: &str, m: &mut Material) {
    ui.strong(label);
    ui.horizontal_wrapped(|ui| {
        ui.label(tr("Virtual stiffness"));
        ui.add(
            egui::DragValue::new(&mut m.stiffness)
                .range(lab::MIN_STIFFNESS..=lab::MAX_STIFFNESS)
                .speed(0.125)
                .max_decimals(4),
        );
        ui.label(tr("Virtual thickness"));
        ui.add(
            egui::DragValue::new(&mut m.thickness)
                .range(lab::MIN_THICKNESS..=lab::MAX_THICKNESS)
                .speed(0.0625)
                .max_decimals(4),
        );
        ui.label(tr("Preferred strain (fraction)"));
        ui.add(
            egui::DragValue::new(&mut m.free_strain)
                .range(-lab::MAX_FREE_STRAIN..=lab::MAX_FREE_STRAIN)
                .speed(0.0005)
                .max_decimals(5),
        );
    });
}
fn signed(x: f64) -> String {
    // Exact zero has no negative direction even if IEEE sign is -0;
    // nonzero magnitudes which round in this display keep their true sign
    // in the independent tension/compression label and detailed hover.
    format!("{:+.5}", if x == 0. { 0. } else { x })
}
fn strain(x: f64) -> String {
    format!("{:+.4}%", if x == 0. { 0. } else { 100. * x })
}
fn stress_name(x: f64) -> &'static str {
    if x > 0. {
        tr("Tension")
    } else if x < 0. {
        tr("Compression")
    } else {
        tr("No stress")
    }
}
fn length_diagram(ui: &mut Ui, r: Receipt) {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width().clamp(1., 420.), 42.), Sense::hover());
    let reference = rect.width() * 0.70;
    let painter = ui.painter_at(rect);
    let [film_y, support_y, actual_y] = [rect.top() + 8., rect.top() + 21., rect.top() + 34.];
    let at = |e: f64, y: f32| {
        let half = reference * (1. + LENGTH_MAGNIFICATION * e as f32) * 0.5;
        Rect::from_center_size(pos2(rect.center().x, y), vec2(2. * half, 7.))
    };
    // The original, unstrained end markers are common across comparisons
    // and remain visible even when length does not change.
    for edge in [rect.center().x - reference / 2., rect.center().x + reference / 2.] {
        painter.line_segment(
            [pos2(edge, rect.top()), pos2(edge, rect.bottom())],
            Stroke::new(1., ui.visuals().weak_text_color()),
        );
    }
    painter.rect_filled(at(r.film.material.free_strain, film_y), 1., FILM_KEY);
    if let Some(s) = r.support {
        painter.rect_filled(at(s.material.free_strain, support_y), 1., SUPPORT_KEY);
    }
    painter.rect_filled(at(r.strain, actual_y), 1., ACTUAL_KEY);
    response.on_hover_text(format!(
        "{} {:+.12e}\n{} {}\n{} {:+.12e}", // i18n: literal
        tr("Film preferred strain"),
        r.film.material.free_strain,
        tr("Backing preferred strain"),
        r.support.map_or_else(|| tr("Absent").to_owned(), |s| format!("{:+.12e}", s.material.free_strain)),
        tr("Actual shared strain"),
        r.strain
    ));
}
fn layer_response(ui: &mut Ui, label: &str, r: LayerResponse) {
    let facts = ui.label(format!(
        "{label} · {} {} · {} {} · {} {} · {} {}",
        tr("Preferred"),
        strain(r.material.free_strain),
        tr("Elastic mismatch"),
        strain(r.elastic_strain),
        stress_name(r.stress),
        signed(r.stress),
        tr("Resultant"),
        signed(r.force)
    ));
    facts.on_hover_text(format!(
        "{} {:.12e}\n{} {:.12e}\n{} {:+.12e}\n{} {:+.12e}\n{} {:+.12e}\n{} {:.12e}", // i18n: literal
        tr("Virtual stiffness"),
        r.material.stiffness,
        tr("Virtual thickness"),
        r.material.thickness,
        tr("Elastic mismatch"),
        r.elastic_strain,
        tr("Virtual stress"),
        r.stress,
        tr("Virtual resultant"),
        r.force,
        tr("Stored virtual energy"),
        r.stored_energy
    ));
}
fn comparison_row(ui: &mut Ui, label: &str, r: Receipt) {
    ui.group(|ui| {
        ui.strong(label);
        ui.label(format!("{} {}", tr("Actual shared strain"), strain(r.strain)));
        length_diagram(ui, r);
        ui.small(tr("Stress and resultant in virtual units"));
        layer_response(ui, tr("Film"), r.film);
        if let Some(s) = r.support {
            layer_response(ui, tr("Backing"), s);
        } else {
            ui.small(tr("Backing absent"));
        }
        match r.frame {
            FrameResponse::Free => {
                ui.small(tr("Frame absent"));
            }
            FrameResponse::Elastic { stiffness, reference_strain, elastic_strain, force, stored_energy } => {
                ui.label(format!(
                    "{} {} · {} {} · {} {:.5}",
                    tr("Frame reference"),
                    strain(reference_strain),
                    tr("Frame balancing force"),
                    signed(force),
                    tr("Spring stored energy"),
                    stored_energy
                ))
                .on_hover_text(format!(
                    "{} {:.12e}\n{} {:+.12e}\n{} {:+.12e}\n{} {:.12e}", // i18n: literal
                    tr("Virtual frame spring stiffness"),
                    stiffness,
                    tr("Frame elastic mismatch"),
                    elastic_strain,
                    tr("Frame balancing force"),
                    force,
                    tr("Spring stored energy"),
                    stored_energy
                ));
            }
            FrameResponse::Fixed { reference_strain, reaction } => {
                ui.label(format!(
                    "{} {} · {} {}",
                    tr("Fixed reference"),
                    strain(reference_strain),
                    tr("Frame balancing force"),
                    signed(reaction)
                ))
                .on_hover_text(format!(
                    "{} {:+.12e}\\n{} {:+.12e}", // i18n: literal
                    tr("Fixed reference"),
                    reference_strain,
                    tr("Frame balancing force"),
                    reaction
                ));
                ui.small(tr("No modeled spring energy for an exact fixed constraint"));
            }
        }
        ui.monospace(format!(
            "{} {:.8} · {} {:+.2e}",
            tr("Stored virtual energy"),
            r.stored_energy,
            tr("Force balance residual"),
            r.force_residual
        ))
        .on_hover_text(format!(
            "{} {:.16e}\n{} {:+.16e}", // i18n: literal
            tr("Stored virtual energy"),
            r.stored_energy,
            tr("Force balance residual"),
            r.force_residual
        ));
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_same_film_restraint_buttons_change_comparison_and_keep_independent_owners() {
        let mut panel = ShrinkagePanel::default();
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(940., 1800.));
        let mut time = 0.;
        let mut frame = |p: &mut ShrinkagePanel, events: Vec<egui::Event>| {
            time += 1. / 60.;
            let mut out = ctx.run_ui(
                egui::RawInput { screen_rect: Some(screen), time: Some(time), events, ..Default::default() },
                |ui| p.show(ui),
            );
            out.textures_delta.clear();
            assert!(!out.shapes.is_empty());
            out
        };
        let click =
            |p: &mut ShrinkagePanel,
             which: usize,
             frame: &mut dyn FnMut(&mut ShrinkagePanel, Vec<egui::Event>) -> egui::FullOutput| {
                frame(p, vec![]);
                let at = p.targets[which].expect("actual native shrinkage button").center();
                assert!(screen.contains(at));
                let pointer = |pressed| {
                    vec![
                        egui::Event::PointerMoved(at),
                        egui::Event::PointerButton {
                            pos: at,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: Default::default(),
                        },
                    ]
                };
                frame(p, pointer(true));
                frame(p, pointer(false));
                frame(p, vec![])
            };
        frame(&mut panel, vec![]);
        let (original, expected) = panel.evidence();
        let expected = expected.unwrap();
        assert_eq!(original, ComparisonInput::default());
        assert_eq!(expected.free_film.film.force, 0.);
        assert!(expected.bonded.film.force > 0. && expected.fixed.film.force > expected.compliant.film.force);
        click(&mut panel, 5, &mut frame); // Actual zero compliant spring
        let (unrestrained, comparison) = panel.evidence();
        assert_eq!(unrestrained, ComparisonInput { frame_stiffness: 0., ..original });
        let comparison = comparison.unwrap();
        assert_eq!(comparison.free_film, expected.free_film);
        assert_eq!(comparison.bonded, expected.bonded);
        assert_eq!(comparison.fixed, expected.fixed);
        assert_eq!(comparison.compliant.film, comparison.bonded.film);
        assert_eq!(comparison.compliant.support, comparison.bonded.support);
        assert_eq!(comparison.compliant.frame.balance_force(), 0.);
        click(&mut panel, 4, &mut frame);
        assert_eq!(panel.evidence(), (original, Ok(expected)));
        click(&mut panel, 1, &mut frame); // Actual match backing
        let (matched, comparison) = panel.evidence();
        let comparison = comparison.unwrap();
        assert_eq!(matched.film, original.film);
        assert_eq!(matched.support.free_strain, original.film.free_strain);
        assert_eq!(matched.support.stiffness, original.support.stiffness);
        assert_eq!(matched.support.thickness, original.support.thickness);
        assert_eq!(matched.frame_stiffness, original.frame_stiffness);
        assert_eq!(matched.frame_reference_strain, original.frame_reference_strain);
        assert_eq!(comparison.bonded.film.force, 0.);
        assert_eq!(comparison.bonded.stored_energy, 0.);
        assert!(comparison.compliant.film.force > 0. && comparison.fixed.film.force > 0.);
        click(&mut panel, 2, &mut frame);
        let (zero, comparison) = panel.evidence();
        assert_eq!(zero.fraction, 0.);
        let comparison = comparison.unwrap();
        for row in [comparison.free_film, comparison.bonded, comparison.compliant, comparison.fixed] {
            assert_eq!(row.stored_energy, 0.);
        }
        assert_eq!(zero, ComparisonInput { fraction: 0., ..matched });
        click(&mut panel, 3, &mut frame);
        assert_eq!(panel.evidence(), (matched, matched.compare()));
        click(&mut panel, 0, &mut frame);
        assert_eq!(panel.evidence(), (original, Ok(expected)));
        // Directly authored nonzero reference is independent of every
        // preferred-change button and remains visible at fraction zero.
        panel.input.frame_reference_strain = 0.01;
        click(&mut panel, 2, &mut frame);
        let (preloaded, result) = panel.evidence();
        assert_eq!(preloaded.frame_reference_strain, 0.01);
        let result = result.unwrap();
        assert_eq!(result.free_film.film.force, 0.);
        assert!(result.compliant.film.force > 0. && result.fixed.film.force > 0.);
        for _ in 0..3 {
            frame(&mut panel, vec![]);
        }
        assert_eq!(panel.evidence(), (preloaded, Ok(result)));
        click(&mut panel, 4, &mut frame);
        assert_eq!(panel.evidence(), (original, Ok(expected)));
    }
}
