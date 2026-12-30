//! Static comparison of opening-mode drive for an *already long* channel
//! crack. No prediction of initiation, actual drying, geometry changes or
//! edits to any retained material.
use egui::Ui;
use menrva_core::{
    paint_film_lab::channel_energy::{self as lab, Comparison, Criterion, Input, Ratio},
    tr,
};
use std::fmt::Write;

#[cfg(test)]
#[derive(Default)]
struct Hits {
    fields: [Option<egui::Id>; 5],
    evaluate: Option<egui::Rect>,
    copy: Option<egui::Rect>,
}
pub(super) struct ChannelEnergyPanel {
    draft: Input,
    evaluated: Option<Comparison>,
    notice: Option<lab::Error>,
    #[cfg(test)]
    hits: Hits,
}
impl Default for ChannelEnergyPanel {
    fn default() -> Self {
        let mut panel = Self {
            draft: Input::default(),
            evaluated: None,
            notice: None,
            #[cfg(test)]
            hits: Hits::default(),
        };
        panel.evaluate();
        panel
    }
}
impl ChannelEnergyPanel {
    #[cfg(test)]
    pub(super) fn evidence(&self) -> Option<Comparison> {
        self.evaluated
    }
    fn evaluate(&mut self) {
        match lab::compare(self.draft) {
            Ok(result) => {
                self.evaluated = Some(result);
                self.notice = None;
            }
            Err(err) => self.notice = Some(err),
        }
    }
    fn receipt(c: Comparison) -> Result<String, std::fmt::Error> {
        let i = c.input;
        let mut s = String::new();
        // Stable unlocalized exact schema with source units and assumptions.
        writeln!(&mut s, "menrva_virtual_matched_channel_opening_v1")?;
        writeln!(&mut s, "scope\talready_long_isolated_channel_elastic_match_perfect_bond")?;
        writeln!(&mut s, "geometry_coefficient_approximation\t{}/{}", lab::Z_NUM, lab::Z_DEN)?;
        writeln!(&mut s, "modulus_q1024\t{}", i.modulus)?;
        writeln!(&mut s, "signed_stress_over_modulus_bp10000\t{}", i.stress_ratio)?;
        writeln!(&mut s, "resistance_per_million\t{}", i.resistance)?;
        let critical_h = c.critical_thickness.map_or_else(|| "none".to_owned(), |h| h.to_string());
        writeln!(&mut s, "critical_thickness_normalized\t{critical_h}")?;
        writeln!(
            &mut s,
            "row\tthickness_q1024\tdriving_energy_normalized\tdriving_over_resistance\tcriterion\tcritical_tensile_stress_over_modulus_squared"
        )?;
        for (index, row) in c.rows.into_iter().enumerate() {
            let (g, relative, criterion) = row.opening.map_or_else(
                || ("none".into(), "none".into(), "compression_outside_opening_model"),
                |o| {
                    (
                        o.driving_energy.to_string(),
                        o.driving_to_resistance.to_string(),
                        match o.criterion {
                            Criterion::Below => "below",
                            Criterion::Equal => "equal",
                            Criterion::Above => "above",
                        },
                    )
                },
            );
            writeln!(
                &mut s,
                "{}\t{}\t{g}\t{relative}\t{criterion}\t{}",
                index + 1,
                row.thickness,
                row.critical_tension_squared
            )?;
        }
        Ok(s)
    }
    pub(super) fn show(&mut self, ui: &mut Ui) {
        ui.strong(tr("Existing channel crack · elastic driving energy"));
        ui.small(tr("Drying contraction can create stress when movement is restrained. This separate thought experiment asks whether a pre-existing long through-film opening crack has enough steady-state elastic driving energy to match a declared resistance. It cannot predict a new crack."));
        ui.small(tr("An isolated straight channel is already long compared with film thickness. The film and thick ideal substrate are isotropic, linearly elastic, elastically matched and remain perfectly bonded; the crack is confined to the film."));
        ui.separator();
        ui.strong(tr("Declared virtual inputs (draft)"));
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Plane-strain modulus (per 1024 reference modulus)"));
            let _e = ui.add(egui::DragValue::new(&mut self.draft.modulus).range(0..=lab::MAX_MODULUS));
            ui.label(tr("Signed residual stress / modulus (basis points)"));
            let _r = ui.add(
                egui::DragValue::new(&mut self.draft.stress_ratio)
                    .range(-lab::MAX_STRESS_RATIO..=lab::MAX_STRESS_RATIO),
            );
            #[cfg(test)]
            {
                self.hits.fields[0] = Some(_e.id);
                self.hits.fields[1] = Some(_r.id);
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Fracture resistance (millionths of reference energy/area)"));
            let _gamma = ui.add(egui::DragValue::new(&mut self.draft.resistance).range(0..=lab::MAX_RESISTANCE));
            #[cfg(test)]
            {
                self.hits.fields[2] = Some(_gamma.id);
            }
        });
        ui.horizontal_wrapped(|ui| {
            for ((_slot, label), thickness) in [
                (3, tr("Film A thickness (per 1024 reference length)")),
                (4, tr("Film B thickness (per 1024 reference length)")),
            ]
            .into_iter()
            .zip(&mut self.draft.thickness)
            {
                ui.label(label);
                let _h = ui.add(egui::DragValue::new(thickness).range(0..=lab::MAX_THICKNESS));
                #[cfg(test)]
                {
                    self.hits.fields[_slot] = Some(_h.id);
                }
            }
        });
        ui.small(tr("Modulus and both thicknesses must be positive and at least 1/16 of their references. Resistance must be positive. No physical reference length or modulus is assigned. Signed stress/modulus from −5% to +5% is declared independently of contraction; tensile is positive."));
        ui.horizontal_wrapped(|ui| {
            if ui.button(tr("Illustrative threshold example")).clicked() {
                self.draft = Input::default();
            }
            let evaluate = ui.button(tr("Evaluate two virtual films"));
            #[cfg(test)]
            {
                self.hits.evaluate = Some(evaluate.rect);
            }
            if evaluate.clicked() {
                self.evaluate();
            }
        });
        if let Some(err) = self.notice {
            let reason = match err {
                lab::Error::Modulus => tr("Normalized plane-strain modulus is outside 1/16..64"),
                lab::Error::Thickness => tr("Each normalized film thickness must be in 1/16..16"),
                lab::Error::Stress => tr("Signed stress/modulus ratio must be in −500..500 basis points"),
                lab::Error::Resistance => tr("Normalized fracture resistance must be positive and at most 64"),
            };
            ui.colored_label(
                ui.visuals().warn_fg_color,
                format!("{}: {reason}", tr("Evaluated channel comparison unchanged")),
            );
        }
        let Some(c) = self.evaluated else { return };
        if self.draft != c.input {
            ui.small(tr("Draft changed; the following comparison and Copy retain the last admitted inputs until Evaluate succeeds."));
        }
        ui.separator();
        ui.strong(tr("Evaluated virtual inputs (frozen)"));
        let i = c.input;
        ui.monospace(format!(
            "{} {}/1024 · {} {}/10000 · {} {}/1000000",
            tr("Modulus"),
            i.modulus,
            tr("Signed stress / modulus"),
            i.stress_ratio,
            tr("Resistance"),
            i.resistance
        ));
        ui.small(tr("The elastically matched geometric coefficient uses the published approximation 1.976. Equality is exact within that fixed virtual decimal model, not a physical certainty."));
        ui.monospace(format!("{} {}/{} · G = Z Ē r² h", tr("Normalized coefficient Z"), lab::Z_NUM, lab::Z_DEN)); // i18n: literal — mathematical symbols.
        let gamma = f64::from(i.resistance) / f64::from(lab::RESISTANCE_SCALE);
        let common = c.rows.iter().filter_map(|r| r.opening.map(|o| o.driving_energy.value())).fold(gamma, f64::max);
        if i.stress_ratio >= 0 {
            ui.label(format!("{} {gamma:.6e}", tr("Normalized declared resistance")));
            ui.add(egui::ProgressBar::new((gamma / common) as f32).desired_width(200.));
            ui.small(tr(
                "All energy bars use the same scale: maximum of the two admitted drives and the declared resistance.",
            ));
        } else {
            ui.small(tr("Compression is outside this opening-mode comparison. A positive fracture driving energy is not inferred by squaring the negative stress."));
        }
        for (label, row) in [tr("Film A"), tr("Film B")].into_iter().zip(c.rows) {
            ui.separator();
            ui.strong(label);
            ui.monospace(format!("{} {}/1024", tr("Evaluated thickness"), row.thickness));
            if let Some(o) = row.opening {
                ui.monospace(format!(
                    "{} {:.6e} · {} {}",
                    tr("Normalized driving energy"),
                    o.driving_energy.value(),
                    tr("Drive / resistance (exact model ratio)"),
                    o.driving_to_resistance
                ));
                ui.add(egui::ProgressBar::new((o.driving_energy.value() / common) as f32).desired_width(200.));
                let explanation = match o.criterion {
                    Criterion::Below => tr("Below declared resistance for this assumed opening channel"),
                    Criterion::Equal => tr("Exactly equal to declared resistance in the virtual model"),
                    Criterion::Above => tr("Above declared resistance for this assumed opening channel"),
                };
                ui.label(explanation);
            } else {
                ui.label(tr("Opening drive not applicable under compression"));
            }
            let critical_ratio = row.critical_tension_squared.value().sqrt();
            ui.monospace(format!(
                "{} {:.6e}",
                tr("Alternative positive tensile stress / modulus at equality"),
                critical_ratio
            ));
            if row.critical_tension_above_limit() {
                ui.small(tr("This equality lies above the admitted stress range; no such tensile load is evaluated."));
            }
        }
        ui.separator();
        if let Some(h) = c.critical_thickness {
            ratio(ui, tr("Alternative normalized thickness at equality"), h);
            if c.critical_thickness_outside_limit() {
                ui.small(tr("This equality lies outside the admitted thickness range; it is an algebraic alternative, not an evaluated film."));
            }
        } else if i.stress_ratio == 0 {
            ui.small(tr("At zero stress the opening drive is zero and no finite thickness gives equality to positive resistance."));
        } else {
            ui.small(tr("No opening-mode thickness equality is calculated for current compressive loading."));
        }
        let copy = ui.button(tr("Copy evaluated channel comparison (TSV)"));
        #[cfg(test)]
        {
            self.hits.copy = Some(copy.rect);
        }
        if copy.clicked() {
            match Self::receipt(c) {
                Ok(text) => ui.ctx().copy_text(text),
                Err(error) => {
                    ui.colored_label(ui.visuals().error_fg_color, error.to_string());
                }
            }
        }
        ui.small(tr("Neither threshold predicts the first flaw, crack spacing, path, speed, branching, delamination, buckling or actual failure. No result is connected to the painting, preferred free strain, curing chemistry, material time, brush, pigment or transport."));
        ui.hyperlink_to(
            tr("Mei, Pang and Huang · channel energy equation (primary source)"),
            "https://doi.org/10.1007/s10704-008-9205-7",
        );
    }
}
fn ratio(ui: &mut Ui, label: &str, value: Ratio) {
    ui.monospace(format!("{label} · {value} ≈ {:.6e}", value.value()));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_channel_energy_comparison_exact_threshold_and_loaded_refusal() {
        use egui::{
            Event, FullOutput, Modifiers, OutputCommand, PointerButton, Pos2, RawInput, Rect,
            accesskit::{Action, ActionData, ActionRequest, TreeId},
            vec2,
        };
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1100., 1600.));
        let mut p = ChannelEnergyPanel::default();
        let mut time = 0.;
        let mut frame = |p: &mut ChannelEnergyPanel, events| {
            time += 1. / 60.;
            let mut out = ctx
                .run_ui(RawInput { screen_rect: Some(screen), time: Some(time), events, ..Default::default() }, |ui| {
                    p.show(ui)
                });
            out.textures_delta.clear();
            out
        };
        let click = |p: &mut ChannelEnergyPanel,
                     at: Pos2,
                     frame: &mut dyn FnMut(&mut ChannelEnergyPanel, Vec<Event>) -> FullOutput| {
            assert!(screen.contains(at));
            let pointer = |pressed| {
                vec![
                    Event::PointerMoved(at),
                    Event::PointerButton {
                        pos: at,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    },
                ]
            };
            let _ = frame(p, pointer(true));
            let out = frame(p, pointer(false));
            let _ = frame(p, vec![]);
            out
        };
        let set = |p: &mut ChannelEnergyPanel,
                   field: usize,
                   value: i32,
                   frame: &mut dyn FnMut(&mut ChannelEnergyPanel, Vec<Event>) -> FullOutput| {
            let id = p.hits.fields[field].unwrap();
            let _ = frame(
                p,
                vec![Event::AccessKitActionRequest(ActionRequest {
                    action: Action::SetValue,
                    target_tree: TreeId::ROOT,
                    target_node: id.accesskit_id(),
                    data: Some(ActionData::NumericValue(f64::from(value))),
                })],
            );
            let _ = frame(p, vec![]);
        };
        let evaluate =
            |p: &mut ChannelEnergyPanel, frame: &mut dyn FnMut(&mut ChannelEnergyPanel, Vec<Event>) -> FullOutput| {
                let at = p.hits.evaluate.unwrap().center();
                click(p, at, frame)
            };
        let copy = |p: &mut ChannelEnergyPanel,
                    frame: &mut dyn FnMut(&mut ChannelEnergyPanel, Vec<Event>) -> FullOutput| {
            let at = p.hits.copy.unwrap().center();
            click(p, at, frame)
                .platform_output
                .commands
                .into_iter()
                .find_map(|cmd| match cmd {
                    OutputCommand::CopyText(t) => Some(t),
                    _ => None,
                })
                .expect("actual evaluated channel clipboard")
        };
        let _ = frame(&mut p, vec![]);
        let initial = copy(&mut p, &mut frame);
        assert!(initial.contains("critical_thickness_normalized\t2/1\n"));
        assert!(initial.contains("1\t1024\t247/25000\t1/2\tbelow\t1/800\n"));
        assert!(initial.contains("2\t4096\t247/6250\t2/1\tabove\t1/3200\n"));
        let old = p.evaluated;
        set(&mut p, 4, 2048, &mut frame);
        assert_eq!(p.draft.thickness[1], 2048);
        assert_eq!(p.evaluated, old);
        assert_eq!(copy(&mut p, &mut frame), initial);
        evaluate(&mut p, &mut frame);
        assert_eq!(p.evaluated.and_then(|c| c.rows[1].opening).map(|o| o.criterion), Some(Criterion::Equal));
        let at = copy(&mut p, &mut frame);
        assert!(at.contains("2\t2048\t247/12500\t1/1\tequal\t1/1600\n"));
        let same = p.evaluated;
        set(&mut p, 2, 0, &mut frame);
        evaluate(&mut p, &mut frame);
        assert_eq!(p.notice, Some(lab::Error::Resistance));
        assert_eq!(p.evaluated, same);
        assert_eq!(copy(&mut p, &mut frame), at);
        set(&mut p, 2, 19760, &mut frame);
        set(&mut p, 1, -250, &mut frame);
        evaluate(&mut p, &mut frame);
        assert_eq!(p.evaluated.map(|c| c.input.stress_ratio), Some(-250));
        assert!(p.evaluated.is_some_and(|c| c.rows.iter().all(|r| r.opening.is_none())));
        let compression = copy(&mut p, &mut frame);
        assert!(compression.contains("critical_thickness_normalized\tnone\n"));
        assert!(compression.contains("2\t2048\tnone\tnone\tcompression_outside_opening_model\t1/1600\n"));
        set(&mut p, 1, 0, &mut frame);
        evaluate(&mut p, &mut frame);
        let zero = copy(&mut p, &mut frame);
        assert!(zero.contains("2\t2048\t0/1\t0/1\tbelow\t1/1600\n"));
        assert!(zero.contains("critical_thickness_normalized\tnone\n"));
        set(&mut p, 1, 125, &mut frame);
        evaluate(&mut p, &mut frame);
        let quartered = copy(&mut p, &mut frame);
        assert!(quartered.contains("critical_thickness_normalized\t8/1\n"));
        assert!(quartered.contains("2\t2048\t247/50000\t1/4\tbelow\t1/1600\n"));
    }
}
