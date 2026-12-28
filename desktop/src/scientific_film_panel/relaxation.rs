//! Detached finite ramp and stress-relaxation comparison.
use egui::{Color32, Rect, Sense, Shape, Stroke, Ui, pos2, vec2};
use menrva_core::{
    paint_film_lab::relaxation::{self as lab, Comparison, Error, Input},
    tr,
};
use std::fmt::Write;

const CURVES: [Color32; 2] = [Color32::from_rgb(93, 166, 174), Color32::from_rgb(210, 144, 90)];
#[cfg(test)]
#[derive(Default)]
struct Hits {
    fields: [Option<egui::Id>; 6],
    evaluate: Option<Rect>,
    copy: Option<Rect>,
}
pub(super) struct RelaxationPanel {
    draft: Input,
    evaluated: Comparison,
    notice: Option<Error>,
    #[cfg(test)]
    hits: Hits,
}
impl Default for RelaxationPanel {
    fn default() -> Self {
        let draft = Input::default();
        Self {
            draft,
            evaluated: lab::compare(draft).expect("bounded finite-ramp relaxation example"), // i18n: literal — invariant.
            notice: None,
            #[cfg(test)]
            hits: Hits::default(),
        }
    }
}
impl RelaxationPanel {
    #[cfg(test)]
    pub(super) fn evidence(&self) -> Comparison {
        self.evaluated
    }
    fn evaluate(&mut self) {
        match lab::compare(self.draft) {
            Ok(c) => {
                self.evaluated = c;
                self.notice = None;
            }
            Err(e) => self.notice = Some(e),
        }
    }
    fn receipt(&self) -> String {
        let c = &self.evaluated;
        let i = c.input;
        let mut s = String::new();
        writeln!(&mut s, "menrva_virtual_finite_ramp_relaxation_v1").unwrap();
        writeln!(&mut s, "scope\tinitially_relaxed_fixed_condition_standard_linear_solid_not_real_time_or_specimen")
            .unwrap();
        writeln!(&mut s, "final_tensile_microstrain\t{}", i.strain).unwrap();
        writeln!(&mut s, "equilibrium_transient_modulus_q1024\t{}\t{}", i.equilibrium, i.transient).unwrap();
        writeln!(&mut s, "ramp_a_b_q1024_reference_time\t{}\t{}", i.ramp[0], i.ramp[1]).unwrap();
        writeln!(&mut s, "common_hold_q1024_reference_time\t{}", i.hold).unwrap();
        writeln!(&mut s, "transient_branch_active\t{}", i.transient != 0).unwrap();
        writeln!(&mut s, "ideal_step_peak\t{}\nequilibrium_tensile_stress\t{}", c.instant_peak, c.equilibrium_stress)
            .unwrap();
        writeln!(&mut s,"history\tramp_end_stress\thold_end_stress\texternal_ramp_work\tstored_ramp\tloss_ramp\tstored_hold\tloss_hold").unwrap();
        for (j, r) in c.histories.iter().enumerate() {
            let name = ["A", "B"][j];
            writeln!(
                &mut s,
                "{name}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                r.ramp_end.stress, r.hold_end.stress, r.work, r.stored_ramp, r.loss_ramp, r.stored_hold, r.loss_hold
            )
            .unwrap();
        }
        writeln!(&mut s, "history\tphase\ttime_in_reference_units\ttensile_strain\tnormalized_tensile_stress").unwrap();
        for (j, r) in c.histories.iter().enumerate() {
            let name = ["A", "B"][j];
            for (n, p) in r.samples.iter().enumerate() {
                let phase = if n < lab::SEGMENTS {
                    "ramp"
                } else if n == lab::SEGMENTS {
                    "joint"
                } else {
                    "hold"
                };
                writeln!(&mut s, "{name}\t{phase}\t{}\t{}\t{}", p.time, p.strain, p.stress).unwrap();
            }
        }
        s
    }
    pub(super) fn show(&mut self, ui: &mut Ui) {
        ui.strong(tr("Finite-rate tension · held-strain relaxation"));
        ui.small(tr("Two initially relaxed copies of a hypothetical film are stretched to exactly the same small tensile strain at different constant rates, then held for the same duration. In a one-mode standard linear solid the transient branch can already relax during the ramp; a sudden strain step is not the same loading history."));
        ui.separator();
        ui.strong(tr("Declared virtual conditions (draft)"));
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Final tensile strain (microstrain)"));
            let _v = ui.add(egui::DragValue::new(&mut self.draft.strain).range(0..=lab::MAX_STRAIN));
            #[cfg(test)]
            {
                self.hits.fields[0] = Some(_v.id);
            }
        });
        ui.horizontal_wrapped(|ui| {
            for (_n, (label, value)) in [
                (tr("Equilibrium modulus (per 1024 reference)"), &mut self.draft.equilibrium),
                (tr("Transient modulus (per 1024 reference)"), &mut self.draft.transient),
            ]
            .into_iter()
            .enumerate()
            {
                ui.label(label);
                let _v = ui.add(egui::DragValue::new(value).range(0..=lab::MAX_MODULUS));
                #[cfg(test)]
                {
                    self.hits.fields[_n + 1] = Some(_v.id);
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            for (n, label) in
                [tr("Ramp A duration (per 1024 reference times)"), tr("Ramp B duration (per 1024 reference times)")]
                    .into_iter()
                    .enumerate()
            {
                ui.label(label);
                let _v = ui.add(egui::DragValue::new(&mut self.draft.ramp[n]).range(0..=lab::MAX_DURATION));
                #[cfg(test)]
                {
                    self.hits.fields[n + 3] = Some(_v.id);
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Common hold duration (per 1024 reference times)"));
            let _hold = ui.add(egui::DragValue::new(&mut self.draft.hold).range(0..=lab::MAX_DURATION));
            #[cfg(test)]
            {
                self.hits.fields[5] = Some(_hold.id);
            }
        });
        ui.small(tr("One time unit is the declared transient relaxation time, with no conversion to seconds or days. When the transient modulus is zero, the time reference has no material meaning. This virtual window restricts tensile strain to one percent, equilibrium modulus to 1/16–64 and transient modulus to 0–64, ramps to 1/16–16 and hold to 0–16 reference times. Positive moduli do not establish the actual linear range of a real material."));
        ui.horizontal_wrapped(|ui| {
            if ui.button(tr("Illustrative relaxation example")).clicked() {
                self.draft = Input::default();
            }
            if ui.button(tr("Exchange ramp durations")).clicked() {
                self.draft.ramp.swap(0, 1);
            }
            if ui.button(tr("Pure elastic control")).clicked() {
                self.draft.transient = 0;
            }
            let run = ui.button(tr("Evaluate finite-ramp comparison"));
            #[cfg(test)]
            {
                self.hits.evaluate = Some(run.rect);
            }
            if run.clicked() {
                self.evaluate();
            }
        });
        if let Some(e) = self.notice {
            let why = match e {
                Error::Strain => tr("Final tensile strain outside declared small-strain range"),
                Error::Modulus => tr("Virtual modulus outside declared range"),
                Error::Time => tr("At least one duration is outside the declared finite-ramp range"),
                Error::Ledger => tr("Virtual stress or mechanical-energy ledger check failed"),
            };
            ui.colored_label(
                ui.visuals().warn_fg_color,
                format!("{}: {why}", tr("Evaluated relaxation comparison unchanged")),
            );
        }
        if self.draft != self.evaluated.input {
            ui.small(tr("Draft changed; curves and Copy retain the last admitted history until Evaluate succeeds."));
        }
        ui.separator();
        ui.strong(tr("Evaluated source conditions (frozen)"));
        let c = &self.evaluated;
        let i = c.input;
        ui.monospace(format!(
            "{} {} · {} {} / {} (Q10) · {} {} / {} (Q10) · {} {} (Q10)",
            tr("Tensile microstrain"),
            i.strain,
            tr("Equilibrium / transient moduli"),
            i.equilibrium,
            i.transient,
            tr("Ramp A / B"),
            i.ramp[0],
            i.ramp[1],
            tr("Common hold"),
            i.hold
        ));
        number(ui, tr("Ideal sudden-step peak (comparison bound, not actual ramp)"), c.instant_peak);
        number(ui, tr("Equilibrium tensile stress (infinite hold limit)"), c.equilibrium_stress);
        ui.small(tr("Shared linear stress and elapsed-time axes; each coloured point marks the beginning of its own hold. Curves contain 32 analytic intervals per phase and end at their actual admitted durations. The horizontal reference is the common equilibrium stress, not a claimed observed plateau."));
        diagram(ui, c);
        for (j, name) in [tr("Evaluated finite ramp A"), tr("Evaluated finite ramp B")].into_iter().enumerate() {
            let r = &c.histories[j];
            ui.separator();
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(vec2(17., 7.), Sense::hover());
                ui.painter().rect_filled(rect, 1., CURVES[j]);
                ui.strong(name);
            });
            number(ui, tr("Ramp end · normalized tensile stress"), r.ramp_end.stress);
            number(ui, tr("Hold end · normalized tensile stress"), r.hold_end.stress);
            number(ui, tr("Ramp external work density (normalized)"), r.work);
            number(ui, tr("Elastic energy at ramp end (normalized)"), r.stored_ramp);
            number(ui, tr("Dissipated during ramp (normalized)"), r.loss_ramp);
            number(ui, tr("Elastic energy remaining at hold end (normalized)"), r.stored_hold);
            number(ui, tr("Additional dissipation during hold (normalized)"), r.loss_hold);
        }
        if i.strain == 0 {
            ui.small(tr("Zero applied strain gives exactly zero stress, stored energy, work and dissipation."));
        } else if i.transient == 0 {
            ui.small(tr("Pure elastic control: no transient branch or dissipated energy. Ramp and hold end stresses are identical for both histories, even when the loading rates differ."));
        } else if i.ramp[0] == i.ramp[1] {
            ui.small(tr("Both entered histories are identical, so their curves coincide."));
        } else {
            ui.small(tr("The longer ramp gives a smaller peak and smaller stress after the same hold, because more of the transient stress relaxes during loading. Held strain does no mechanical work; the decay of stored branch energy is dissipated in this virtual model."));
        }
        if i.hold == 0 {
            ui.small(tr(
                "Zero hold duration: ramp and hold end are the same state, with exactly zero hold dissipation.",
            ));
        }
        let copy = ui.button(tr("Copy evaluated relaxation comparison (TSV)"));
        #[cfg(test)]
        {
            self.hits.copy = Some(copy.rect);
        }
        if copy.clicked() {
            ui.ctx().copy_text(self.receipt());
        }
        ui.small(tr("This is a fixed-condition one-mode linear model, not a measured paint response or relaxation spectrum. Stress and mechanical energy density share an unassigned reference modulus. No actual hours, curing chemistry, viscosity measurement, creep under fixed load, unloading, temperature, moisture, crack risk, treatment suitability, or painting operation is calculated."));
        ui.hyperlink_to(
            tr("Lin et al. · finite loading rate and standard linear solid (primary model)"),
            "https://doi.org/10.3390/polym14102124",
        );
        ui.hyperlink_to(
            tr("Hagan · measured stress relaxation of artists' materials"),
            "https://www.getty.edu/publications/conserving-canvas/i-history/2/",
        );
    }
}
fn number(ui: &mut Ui, label: &str, v: f64) {
    ui.monospace(format!("{label} · {v:.6e}"));
}
fn diagram(ui: &mut Ui, c: &Comparison) {
    let (outer, _) = ui.allocate_exact_size(vec2(ui.available_width().clamp(0., 600.), 180.), Sense::hover());
    let r = outer.shrink(8.);
    if !r.is_positive() {
        return;
    }
    let max_time = c.histories[0].hold_end.time.max(c.histories[1].hold_end.time);
    let max_stress = if c.instant_peak > 0. { c.instant_peak } else { 1. };
    let point = |time: f64, stress: f64| {
        pos2(r.left() + (time / max_time) as f32 * r.width(), r.bottom() - (stress / max_stress) as f32 * r.height())
    };
    let p = ui.painter().with_clip_rect(outer);
    let reference = ui.visuals().widgets.noninteractive.fg_stroke;
    p.line_segment([r.left_top(), r.left_bottom()], reference);
    p.line_segment([point(0., 0.), point(max_time, 0.)], reference);
    p.line_segment(
        [point(0., c.equilibrium_stress), point(max_time, c.equilibrium_stress)],
        Stroke::new(1., ui.visuals().weak_text_color()),
    );
    for (j, h) in c.histories.iter().enumerate() {
        let points = h.samples.iter().map(|s| point(s.time, s.stress)).collect::<Vec<_>>();
        p.add(Shape::line(points, Stroke::new(2., CURVES[j])));
        p.circle_filled(point(h.ramp_end.time, h.ramp_end.stress), 3., CURVES[j]);
    }
    ui.monospace(format!(
        "{} 0 – {:.6} · {} 0 – {:.6e}",
        tr("Elapsed reference time"),
        max_time,
        tr("Normalized stress"),
        max_stress
    ));
    if c.instant_peak == 0. {
        ui.small(tr("Zero stress control: unit-height plot scale for legibility."));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_finite_ramp_actual_curves_copy_refusal_and_elastic_control() {
        use egui::{
            Event, FullOutput, Modifiers, OutputCommand, PointerButton, Pos2, RawInput,
            accesskit::{Action, ActionData, ActionRequest, TreeId},
        };
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1100., 2400.));
        let mut p = RelaxationPanel::default();
        let mut time = 0.;
        let mut frame = |p: &mut RelaxationPanel, events| {
            time += 1. / 60.;
            let mut out = ctx
                .run_ui(RawInput { screen_rect: Some(screen), time: Some(time), events, ..Default::default() }, |ui| {
                    p.show(ui)
                });
            out.textures_delta.clear();
            out
        };
        let click = |p: &mut RelaxationPanel,
                     at: Pos2,
                     frame: &mut dyn FnMut(&mut RelaxationPanel, Vec<Event>) -> FullOutput| {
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
        let set = |p: &mut RelaxationPanel,
                   field: usize,
                   value: u32,
                   frame: &mut dyn FnMut(&mut RelaxationPanel, Vec<Event>) -> FullOutput| {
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
        let evaluate = |p: &mut RelaxationPanel,
                        frame: &mut dyn FnMut(&mut RelaxationPanel, Vec<Event>) -> FullOutput| {
            let at = p.hits.evaluate.unwrap().center();
            click(p, at, frame)
        };
        let copy = |p: &mut RelaxationPanel, frame: &mut dyn FnMut(&mut RelaxationPanel, Vec<Event>) -> FullOutput| {
            let at = p.hits.copy.unwrap().center();
            click(p, at, frame)
                .platform_output
                .commands
                .into_iter()
                .find_map(|cmd| match cmd {
                    OutputCommand::CopyText(t) => Some(t),
                    _ => None,
                })
                .expect("actual relaxation ledger clipboard")
        };
        let initial_frame = frame(&mut p, vec![]);
        // Real rendered path points, not a screenshot or a fabricated curve.
        let paths: Vec<_> = initial_frame
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                Shape::Path(path) if path.points.len() == lab::SAMPLES => Some(path),
                _ => None,
            })
            .collect();
        assert_eq!(paths.len(), 2);
        assert!(paths[0].points[lab::SEGMENTS].x < paths[1].points[lab::SEGMENTS].x);
        assert!(paths[0].points[lab::SEGMENTS].y < paths[1].points[lab::SEGMENTS].y);
        assert!(paths[0].points[lab::SEGMENTS].y < paths[0].points[2 * lab::SEGMENTS].y);
        let initial = p.evaluated;
        let receipt = copy(&mut p, &mut frame);
        assert!(receipt.contains("ramp_a_b_q1024_reference_time\t128\t4096\n"));
        assert!(receipt.contains("common_hold_q1024_reference_time\t2048\n"));
        assert!(receipt.contains("A\tjoint\t0.125\t0.005\t"));
        assert!(receipt.contains("B\tjoint\t4\t0.005\t"));
        let row = receipt.lines().find(|l| l.starts_with("A\t") && l.split('\t').count() == 8).unwrap();
        let actual: f64 = row.split('\t').nth(1).unwrap().parse().unwrap();
        assert_eq!(actual.to_bits(), initial.histories[0].ramp_end.stress.to_bits());
        assert!((actual - 0.07640148675939421).abs() < 1e-15);
        set(&mut p, 3, lab::MIN_RAMP - 1, &mut frame);
        assert_eq!(copy(&mut p, &mut frame), receipt);
        evaluate(&mut p, &mut frame);
        assert_eq!(p.notice, Some(Error::Time));
        assert_eq!(p.evaluated, initial);
        assert_eq!(copy(&mut p, &mut frame), receipt);
        set(&mut p, 3, lab::MIN_RAMP, &mut frame);
        set(&mut p, 5, 0, &mut frame);
        evaluate(&mut p, &mut frame);
        assert!(p.notice.is_none());
        assert!(copy(&mut p, &mut frame).contains("ramp_a_b_q1024_reference_time\t64\t4096\n"));
        assert_eq!(p.evaluated.histories[0].ramp_end, p.evaluated.histories[0].hold_end);
        assert_eq!(p.evaluated.histories[0].loss_hold, 0.);
        set(&mut p, 2, 0, &mut frame);
        set(&mut p, 5, 2 * lab::Q, &mut frame);
        evaluate(&mut p, &mut frame);
        assert!(copy(&mut p, &mut frame).contains("transient_branch_active\tfalse\n"));
        assert!(p.evaluated.histories.iter().all(|r| r.ramp_end.stress == p.evaluated.equilibrium_stress
            && r.stored_hold == r.work
            && r.loss_ramp == 0.
            && r.loss_hold == 0.));
        set(&mut p, 0, 0, &mut frame);
        evaluate(&mut p, &mut frame);
        assert!(copy(&mut p, &mut frame).contains("A\t0\t0\t0\t0\t0\t0\t0\n"));
    }
}
