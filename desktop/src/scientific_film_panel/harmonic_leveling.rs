//! Detached small-amplitude periodic thin-film leveling comparison.
use egui::{Color32, Rect, Sense, Shape, Stroke, Ui, pos2, vec2};
use menrva_core::{
    paint_film_lab::harmonic_leveling::{self as lab, Comparison, Error, Input},
    tr,
};
use std::fmt::Write;

const INITIAL: Color32 = Color32::from_gray(153);
const COLORS: [Color32; 2] = [Color32::from_rgb(93, 166, 174), Color32::from_rgb(210, 144, 90)];
#[cfg(test)]
#[derive(Default)]
struct Hits {
    fields: [Option<egui::Id>; 6],
    evaluate: Option<Rect>,
    copy: Option<Rect>,
}
pub(super) struct HarmonicLevelingPanel {
    draft: Input,
    evaluated: Comparison,
    notice: Option<Error>,
    #[cfg(test)]
    hits: Hits,
}
impl Default for HarmonicLevelingPanel {
    fn default() -> Self {
        let draft = Input::default();
        Self {
            draft,
            evaluated: lab::compare(draft).expect("bounded harmonic leveling example"), // i18n: literal — invariant.
            notice: None,
            #[cfg(test)]
            hits: Hits::default(),
        }
    }
}
impl HarmonicLevelingPanel {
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
        writeln!(&mut s, "menrva_virtual_linear_harmonic_leveling_v1").unwrap();
        writeln!(&mut s, "scope\tperiodic_supported_newtonian_small_wave_no_real_time_or_paint").unwrap();
        writeln!(&mut s, "period_over_mean_thickness\t{}", lab::PERIOD_OVER_MEAN_THICKNESS).unwrap();
        writeln!(&mut s, "harmonic_a_b\t{}\t{}", i.modes[0].wave, i.modes[1].wave).unwrap();
        writeln!(&mut s, "signed_amplitude_a_b_millionths_of_mean\t{}\t{}", i.modes[0].amplitude, i.modes[1].amplitude)
            .unwrap();
        writeln!(
            &mut s,
            "normal_gravity_to_capillary_base_ratio_q1024\t{}\nnormalized_duration_q65536\t{}",
            i.gravity, i.duration
        )
        .unwrap();
        writeln!(&mut s, "initial_mean_normalized_thickness\t1\ninitial_rms_deviation\t{}", c.rms_initial).unwrap();
        writeln!(&mut s,"condition\tgravity_q1024\tmean_normalized_thickness\trms_deviation\tinitial_excess_energy\tremaining_excess_energy\tdissipated_excess_energy").unwrap();
        for (j, h) in c.histories.iter().enumerate() {
            let name = ["capillary_only", "capillary_plus_normal_gravity"][j];
            writeln!(
                &mut s,
                "{name}\t{}\t1\t{}\t{}\t{}\t{}",
                h.gravity, h.rms_remaining, h.energy_initial, h.energy_remaining, h.loss
            )
            .unwrap();
        }
        writeln!(&mut s,"condition\tmode\tdecay_rate_ratio\texponent_ratio\tremaining_amplitude_factor\tsigned_relative_amplitude\tinitial_excess_energy\tremaining_excess_energy\tdissipated_excess_energy").unwrap();
        for (j, h) in c.histories.iter().enumerate() {
            let name = ["capillary_only", "capillary_plus_normal_gravity"][j];
            for (k, m) in h.modes.iter().enumerate() {
                writeln!(
                    &mut s,
                    "{name}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                    ["A", "B"][k],
                    m.rate,
                    m.exponent,
                    m.factor,
                    m.amplitude,
                    m.energy_initial,
                    m.energy_remaining,
                    m.loss
                )
                .unwrap();
            }
        }
        writeln!(&mut s,"position_over_period\tinitial_relative_height_deviation\tcapillary_control_deviation\tcapillary_plus_normal_gravity_deviation").unwrap();
        for k in 0..lab::POINTS {
            writeln!(
                &mut s,
                "{}\t{}\t{}\t{}",
                k as f64 / (lab::POINTS - 1) as f64,
                c.initial_points[k],
                c.histories[0].points[k],
                c.histories[1].points[k]
            )
            .unwrap();
        }
        s
    }
    pub(super) fn show(&mut self, ui: &mut Ui) {
        ui.strong(tr("Harmonic leveling · capillarity and normal gravity"));
        ui.small(tr("Two distinct small sinusoidal height modes on a hypothetical periodic, horizontal, supported Newtonian liquid film have different leveling rates. The separate capillary-only control isolates the additional stabilizing effect of hydrostatic normal gravity. Shorter wavelengths respond more strongly to capillary curvature. This is the linear long-wave limit, not the live wet paint solver or an actual drying time."));
        ui.separator();
        ui.strong(tr("Declared virtual conditions (draft)"));
        for (j, name) in [tr("Initial cosine mode A"), tr("Initial cosine mode B")].into_iter().enumerate() {
            ui.horizontal_wrapped(|ui| {
                ui.strong(name);
                ui.label(tr("Integer waves in one period"));
                let _k = ui.add(egui::DragValue::new(&mut self.draft.modes[j].wave).range(0..=lab::MAX_MODE));
                ui.label(tr("Signed amplitude (millionths of mean thickness)"));
                let _a = ui.add(
                    egui::DragValue::new(&mut self.draft.modes[j].amplitude)
                        .range(-lab::MAX_AMPLITUDE..=lab::MAX_AMPLITUDE),
                );
                #[cfg(test)]
                {
                    self.hits.fields[2 * j] = Some(_k.id);
                    self.hits.fields[2 * j + 1] = Some(_a.id);
                }
            });
        }
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Normal gravity / fundamental capillary ratio (per 1024)"));
            let _g = ui.add(egui::DragValue::new(&mut self.draft.gravity).range(0..=lab::MAX_GRAVITY));
            ui.label(tr("Normalized duration (per 65536)"));
            let _t = ui.add(egui::DragValue::new(&mut self.draft.duration).range(0..=lab::MAX_TIME));
            #[cfg(test)]
            {
                self.hits.fields[4] = Some(_g.id);
                self.hits.fields[5] = Some(_t.id);
            }
        });
        ui.small(tr("The common periodic span is 512 mean thicknesses. Use two different harmonics from 1 to 8, with total absolute authored amplitudes at most five percent of mean thickness. Both phases are cosine modes with signed coefficient. The normal gravity ratio is 0–16; duration is 0–4 fundamental capillary time units, not seconds. At either mode, rate × duration must stay at or below 48 so a very small but nonzero analytic mode remains numerically represented."));
        ui.small(tr("Mean film thickness, viscosity and surface tension are constant, inertialess no-slip support and stress-free surface. There is no incline-driven sideways drift, evaporation, contact line, material stratification, yield, slip, surface-tension gradient or chemical change. These small-geometry and time limits are numerical study bounds, not measured paint validity."));
        ui.horizontal_wrapped(|ui| {
            if ui.button(tr("Illustrative harmonic example")).clicked() {
                self.draft = Input::default();
            }
            if ui.button(tr("Reverse both initial amplitudes")).clicked() {
                for m in &mut self.draft.modes {
                    m.amplitude = -m.amplitude;
                }
            }
            if ui.button(tr("Capillary-only draft")).clicked() {
                self.draft.gravity = 0;
            }
            let run = ui.button(tr("Evaluate harmonic leveling"));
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
                Error::Mode => tr("Use two valid, distinct integer spatial harmonics"),
                Error::Amplitude => tr("Combined absolute amplitude exceeds five percent of mean thickness"),
                Error::Controls => tr("Virtual normal gravity or normalized duration outside range"),
                Error::Exponent => tr("At least one mode exceeds the bounded decay exponent; shorten duration"),
                Error::Ledger => tr("Periodic height or normalized mechanical-energy check failed"),
            };
            ui.colored_label(
                ui.visuals().warn_fg_color,
                format!("{}: {why}", tr("Evaluated harmonic leveling unchanged")),
            );
        }
        if self.draft != self.evaluated.input {
            ui.small(tr("Draft changed; profiles, mode coefficients and Copy retain the last admitted conditions until Evaluate succeeds."));
        }
        ui.separator();
        ui.strong(tr("Evaluated source conditions (frozen)"));
        let c = &self.evaluated;
        let i = c.input;
        ui.monospace(format!(
            "{} {} / {} · {} {} / {} · {} {}/1024 · {} {}/65536",
            tr("Harmonics A / B"),
            i.modes[0].wave,
            i.modes[1].wave,
            tr("Signed amplitude millionths A / B"),
            i.modes[0].amplitude,
            i.modes[1].amplitude,
            tr("Normal gravity ratio"),
            i.gravity,
            tr("Normalized duration"),
            i.duration
        ));
        number(ui, tr("Initial RMS height deviation relative to mean"), c.rms_initial);
        ui.small(tr("The diagram shows signed height deviation divided by mean film thickness, not absolute thickness. All three curves share the same magnified vertical deviation scale and one periodic spatial interval. The mean is the middle line. Very small residual coefficients may not be visibly separated on this common plot; exact numeric values remain below."));
        profile_diagram(ui, c);
        ui.horizontal_wrapped(|ui| {
            for (name, color) in [
                (tr("Initial profile"), INITIAL),
                (tr("Capillary-only control"), COLORS[0]),
                (tr("Capillary and normal gravity"), COLORS[1]),
            ] {
                let (rect, _) = ui.allocate_exact_size(vec2(17., 7.), Sense::hover());
                ui.painter().rect_filled(rect, 1., color);
                ui.label(name);
            }
        });
        for (j, name) in [tr("Capillary-only control"), tr("Capillary and normal gravity")].into_iter().enumerate() {
            let h = &c.histories[j];
            ui.separator();
            ui.strong(name);
            number(ui, tr("RMS height deviation relative to mean"), h.rms_remaining);
            for (k, m) in h.modes.iter().enumerate() {
                ui.label([tr("Mode A"), tr("Mode B")][k]);
                ratio(ui, tr("Normalized decay rate"), m.rate);
                ratio(ui, tr("Normalized rate × duration"), m.exponent);
                number(ui, tr("Remaining amplitude factor"), m.factor);
                number(ui, tr("Signed relative amplitude remaining"), m.amplitude);
            }
            // Each comparison has its own stabilizing potential and starting
            // energy; do not label the two absolute energies as equal.
            ui.small(tr("Mechanical excess energy in this condition, normalized per area by the same capillary reference. The normal-gravity condition includes hydrostatic potential energy absent from the capillary-only control; their initial energies therefore need not coincide."));
            number(ui, tr("Initial excess energy"), h.energy_initial);
            number(ui, tr("Remaining excess energy"), h.energy_remaining);
            number(ui, tr("Dissipated excess energy"), h.loss);
        }
        ui.small(tr("The linear periodic zero mode never changes; normalized mean thickness is exactly one. Distinct integer harmonics make the amplitude-squared energy and RMS integrals independent of phase cross terms. Shorter waves have a capillary rate proportional to harmonic number to the fourth power; normal gravity adds a rate proportional to its square."));
        ui.small(tr("Periodic sample phases are reduced on the integer grid: exact quarter-cycle cosine nodes are zero, so they do not conceal another small surviving mode."));
        if i.gravity == 0 {
            ui.small(tr("Zero normal gravity: both evaluated histories coincide."));
        }
        if i.duration == 0 {
            ui.small(tr("Zero normalized duration: both profiles retain the initial amplitudes and dissipated excess energy is zero."));
        }
        if i.modes.iter().all(|m| m.amplitude == 0) {
            ui.small(tr("Flat control: both profiles and all excess energies are exactly zero."));
        }
        let copy = ui.button(tr("Copy evaluated harmonic profiles (TSV)"));
        #[cfg(test)]
        {
            self.hits.copy = Some(copy.rect);
        }
        if copy.clicked() {
            ui.ctx().copy_text(self.receipt());
        }
        ui.small(tr("A real oil ridge may be large, non-Newtonian, evaporating, curing or supported on absorbent paper, so this linear Newtonian prediction has a deliberately narrow scope. No material property, physical leveling time, drying chemistry, color, gloss, actual brushmark or painting operation is inferred."));
        ui.hyperlink_to(
            tr("Bosma et al. · coating leveling and normal gravity"),
            "https://doi.org/10.1016/j.porgcoat.2005.08.008",
        );
        ui.hyperlink_to(
            tr("Gilormini and Teyssèdre · small sinusoidal leveling and finite-amplitude limits"),
            "https://doi.org/10.1098/rspa.2013.0457",
        );
        ui.hyperlink_to(
            tr("McGraw et al. · capillary leveling and energy dissipation"),
            "https://doi.org/10.1103/PhysRevLett.109.128303",
        );
    }
}
fn ratio(ui: &mut Ui, label: &str, r: lab::Ratio) {
    ui.monospace(format!("{label} · {r} ≈ {:.6e}", r.value()));
}
fn number(ui: &mut Ui, label: &str, v: f64) {
    ui.monospace(format!("{label} · {v:.6e}"));
}
fn profile_diagram(ui: &mut Ui, c: &Comparison) {
    let max = c.input.modes.iter().map(|m| f64::from(m.amplitude).abs() / f64::from(lab::AMP_SCALE)).sum::<f64>();
    let scale = if max > 0. { max } else { 1. };
    let (outer, _) = ui.allocate_exact_size(vec2(ui.available_width().clamp(0., 600.), 176.), Sense::hover());
    let r = outer.shrink(8.);
    if !r.is_positive() {
        return;
    }
    let p = ui.painter().with_clip_rect(outer);
    let y = |v: f64| r.center().y - (v / scale) as f32 * r.height() / 2.;
    p.line_segment([pos2(r.left(), y(0.)), pos2(r.right(), y(0.))], ui.visuals().widgets.noninteractive.fg_stroke);
    for (samples, color) in
        [(&c.initial_points, INITIAL), (&c.histories[0].points, COLORS[0]), (&c.histories[1].points, COLORS[1])]
    {
        let points = samples
            .iter()
            .enumerate()
            .map(|(k, v)| pos2(r.left() + k as f32 / (lab::POINTS - 1) as f32 * r.width(), y(*v)))
            .collect::<Vec<_>>();
        p.add(Shape::line(points, Stroke::new(2., color)));
    }
    ui.monospace(format!("{} 0 – 1 · {} ±{scale:.6e}", tr("Position / period"), tr("Relative deviation scale")));
    if max == 0. {
        ui.small(tr("Flat control: unit-height plot scale for legibility."));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_harmonic_profiles_exact_boundary_and_refused_draft() {
        use egui::{
            Event, FullOutput, Modifiers, OutputCommand, PointerButton, Pos2, RawInput,
            accesskit::{Action, ActionData, ActionRequest, TreeId},
        };
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1100., 2600.));
        let mut p = HarmonicLevelingPanel::default();
        let mut time = 0.;
        let mut frame = |p: &mut HarmonicLevelingPanel, events| {
            time += 1. / 60.;
            let mut out = ctx
                .run_ui(RawInput { screen_rect: Some(screen), time: Some(time), events, ..Default::default() }, |ui| {
                    p.show(ui)
                });
            out.textures_delta.clear();
            out
        };
        let click = |p: &mut HarmonicLevelingPanel,
                     at: Pos2,
                     frame: &mut dyn FnMut(&mut HarmonicLevelingPanel, Vec<Event>) -> FullOutput| {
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
        let set = |p: &mut HarmonicLevelingPanel,
                   field: usize,
                   value: i32,
                   frame: &mut dyn FnMut(&mut HarmonicLevelingPanel, Vec<Event>) -> FullOutput| {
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
            |p: &mut HarmonicLevelingPanel,
             frame: &mut dyn FnMut(&mut HarmonicLevelingPanel, Vec<Event>) -> FullOutput| {
                let at = p.hits.evaluate.unwrap().center();
                click(p, at, frame)
            };
        let copy = |p: &mut HarmonicLevelingPanel,
                    frame: &mut dyn FnMut(&mut HarmonicLevelingPanel, Vec<Event>) -> FullOutput| {
            let at = p.hits.copy.unwrap().center();
            click(p, at, frame)
                .platform_output
                .commands
                .into_iter()
                .find_map(|cmd| match cmd {
                    OutputCommand::CopyText(t) => Some(t),
                    _ => None,
                })
                .expect("actual harmonic leveling clipboard")
        };
        fn paths(out: &FullOutput) -> Vec<&egui::epaint::PathShape> {
            out.shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    Shape::Path(p) if p.points.len() == lab::POINTS => Some(p),
                    _ => None,
                })
                .collect()
        }
        let out = frame(&mut p, vec![]);
        let lines = paths(&out);
        assert_eq!(lines.len(), 3);
        assert!(lines[0].points[0].y < lines[1].points[0].y && lines[1].points[0].y < lines[2].points[0].y);
        assert!(
            lines
                .iter()
                .all(|p| p.points[0].x < p.points[lab::POINTS - 1].x && p.points[0].y == p.points[lab::POINTS - 1].y)
        );
        let initial = p.evaluated;
        let receipt = copy(&mut p, &mut frame);
        assert!(receipt.contains("harmonic_a_b\t1\t4\n"));
        assert!(receipt.contains("capillary_plus_normal_gravity\tB\t272/1\t17/4\t"));
        let mode = receipt.lines().find(|l| l.starts_with("capillary_plus_normal_gravity\tB\t")).unwrap();
        let amplitude: f64 = mode.split('\t').nth(5).unwrap().parse().unwrap();
        assert_eq!(amplitude.to_bits(), initial.histories[1].modes[1].amplitude.to_bits());
        assert!((amplitude - 0.00035660584772498138).abs() < 1e-16);
        set(&mut p, 2, 1, &mut frame);
        assert_eq!(copy(&mut p, &mut frame), receipt);
        evaluate(&mut p, &mut frame);
        assert_eq!(p.notice, Some(Error::Mode));
        assert_eq!(p.evaluated, initial);
        assert_eq!(copy(&mut p, &mut frame), receipt);
        set(&mut p, 2, 4, &mut frame);
        set(&mut p, 1, -25_001, &mut frame);
        evaluate(&mut p, &mut frame);
        assert_eq!(p.notice, Some(Error::Amplitude));
        assert_eq!(copy(&mut p, &mut frame), receipt);
        set(&mut p, 1, -25_000, &mut frame);
        set(&mut p, 4, 0, &mut frame);
        set(&mut p, 5, 12_288, &mut frame);
        evaluate(&mut p, &mut frame);
        assert!(p.notice.is_none());
        let edge = copy(&mut p, &mut frame);
        assert!(edge.contains("capillary_only\tB\t256/1\t48/1\t"));
        assert_eq!(p.evaluated.histories[0], p.evaluated.histories[1]);
        let admitted = p.evaluated;
        assert!(admitted.histories[0].modes[1].amplitude > 0.);
        set(&mut p, 5, 12_289, &mut frame);
        evaluate(&mut p, &mut frame);
        assert_eq!(p.notice, Some(Error::Exponent));
        assert_eq!(p.evaluated, admitted);
        assert_eq!(copy(&mut p, &mut frame), edge);
        set(&mut p, 5, 0, &mut frame);
        evaluate(&mut p, &mut frame);
        assert!(p.notice.is_none());
        let out = frame(&mut p, vec![]);
        let lines = paths(&out);
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0].points, lines[1].points);
        assert_eq!(lines[1].points, lines[2].points);
        assert!(p.evaluated.histories.iter().all(|h| h.loss == 0.));

        // Actual controls produce the capillary exponent boundary where
        // an approximate quarter-cycle node previously concealed the
        // very small second mode in both the graph data and TSV.
        set(&mut p, 1, 25_000, &mut frame);
        set(&mut p, 2, 8, &mut frame);
        set(&mut p, 3, 25_000, &mut frame);
        set(&mut p, 4, 0, &mut frame);
        set(&mut p, 5, 768, &mut frame);
        evaluate(&mut p, &mut frame);
        assert!(p.notice.is_none());
        let positive = p.evaluated;
        let remaining = positive.histories[0].modes[1].amplitude;
        assert!(remaining > 0. && (remaining - 3.5629102068523375e-23).abs() < 5e-35);
        let sampled = |text: &str| {
            let mut rows = text.lines().skip_while(|l| !l.starts_with("position_over_period\t"));
            let _ = rows.next().expect("actual evaluated sample output");
            rows.map(|line| {
                let mut f = line.split('\t').map(|v| v.parse::<f64>().unwrap());
                let row: [f64; 4] = std::array::from_fn(|_| f.next().unwrap());
                assert!(f.next().is_none());
                row
            })
            .collect::<Vec<_>>()
        };
        let text = copy(&mut p, &mut frame);
        let rows = sampled(&text);
        assert_eq!(rows.len(), lab::POINTS);
        for (j, row) in rows.iter().enumerate() {
            assert_eq!(row[0], j as f64 / (lab::POINTS - 1) as f64);
            assert_eq!(row[1].to_bits(), positive.initial_points[j].to_bits());
            assert_eq!(row[2].to_bits(), positive.histories[0].points[j].to_bits());
            assert_eq!(row[3].to_bits(), positive.histories[1].points[j].to_bits());
        }
        for j in [32, 96] {
            assert_eq!(rows[j][2].to_bits(), remaining.to_bits());
            assert_eq!(rows[j][3].to_bits(), remaining.to_bits());
        }
        assert_eq!(rows[0][2].to_bits(), rows[128][2].to_bits());
        set(&mut p, 1, -25_000, &mut frame);
        set(&mut p, 3, -25_000, &mut frame);
        evaluate(&mut p, &mut frame);
        let negative = p.evaluated;
        assert_eq!(negative.histories[0].points, positive.histories[0].points.map(|p| -p));
        assert_eq!(negative.histories[0].energy_remaining, positive.histories[0].energy_remaining);
        assert_eq!(negative.histories[0].loss, positive.histories[0].loss);
        let neg_text = copy(&mut p, &mut frame);
        let rows = sampled(&neg_text);
        for j in [32, 96] {
            assert_eq!(rows[j][2].to_bits(), (-remaining).to_bits());
        }
        set(&mut p, 5, 769, &mut frame);
        evaluate(&mut p, &mut frame);
        assert_eq!(p.notice, Some(Error::Exponent));
        assert_eq!(p.evaluated, negative);
        assert_eq!(copy(&mut p, &mut frame), neg_text);
        eprintln!("NATIVE HARMONIC INTEGER PHASE EXACT SMALL SIGNED TSV AND REFUSED DRAFT EXECUTED");
    }
}
