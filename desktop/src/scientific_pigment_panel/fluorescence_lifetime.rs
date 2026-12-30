//! Authored numerical gate comparison, independent of the passive
//! mixture, visible fluorescence power budget and CIE display input.
use egui::{Color32, Rect, Sense, Stroke, Ui, pos2, vec2};
use menrva_core::{
    pigment_mixture::fluorescence_lifetime::{self as lab, Error, Input, Report},
    tr,
};
use std::fmt::Write;

const BACKGROUND: Color32 = Color32::from_gray(110);
const SIGNAL: Color32 = Color32::from_rgb(91, 175, 167);
const PREDICTED: Color32 = Color32::from_rgb(233, 177, 88);

#[cfg(test)]
#[derive(Default)]
struct Hits {
    enable: Option<Rect>,
    fields: [Option<egui::Id>; 5],
    evaluate: Option<Rect>,
    copy: Option<Rect>,
    chart: Option<Rect>,
}

pub(super) struct LifetimePanel {
    enabled: bool,
    draft: Input,
    admitted: Option<Report>,
    notice: Option<Error>,
    #[cfg(test)]
    hits: Hits,
}

impl Default for LifetimePanel {
    fn default() -> Self {
        let draft = Input::default();
        Self::with_initial(draft, lab::evaluate(draft))
    }
}
impl LifetimePanel {
    fn with_initial(draft: Input, result: Result<Report, Error>) -> Self {
        let (admitted, notice) = match result {
            Ok(report) => (Some(report), None),
            Err(error) => (None, Some(error)),
        };
        Self {
            enabled: false,
            draft,
            admitted,
            notice,
            #[cfg(test)]
            hits: Hits::default(),
        }
    }
}

impl LifetimePanel {
    fn evaluate(&mut self) {
        match lab::evaluate(self.draft) {
            Ok(report) => {
                self.admitted = Some(report);
                self.notice = None;
            }
            Err(error) => self.notice = Some(error),
        }
    }

    #[cfg(test)]
    pub(super) fn fixture_enable_rect(&self) -> Option<Rect> {
        self.hits.enable
    }
    #[cfg(test)]
    pub(super) fn fixture_report(&self) -> Report {
        self.admitted.expect("admitted test report") // i18n: literal — test diagnostic.
    }

    fn receipt(&self) -> Result<String, std::fmt::Error> {
        let r = self.admitted.ok_or(std::fmt::Error)?;
        let p = r.input;
        let [a, b, c] = r.corrected;
        let n = super::receipt_number;
        let mut s = String::new();
        writeln!(&mut s, "menrva_authored_fluorescence_gate_study_v1")?;
        writeln!(&mut s, "scope\tauthored_ideal_integrated_decay_counts_not_measured_FLIM")?;
        writeln!(
            &mut s,
            "excitation_assumption\tideal_impulse_no_overlapping_pulses\ninstrument_response\tnot_measured_or_modeled\nuncertainty\tnot_provided_or_inferred"
        )?;
        writeln!(
            &mut s,
            "software_gate_width_ps_bounds\t1\t{}\nsoftware_count_bounds\t0\t{}",
            lab::MAX_GATE_PS,
            lab::MAX_COUNT
        )?;
        writeln!(
            &mut s,
            "common_gate_width_ps\t{}\nstart_separation_ps\t{}\nbackground_count_each_gate\t{}",
            p.gate_ps, p.gate_ps, p.background
        )?;
        writeln!(&mut s, "gate\tstart_ps\tend_ps\tauthored_observed_count\tbackground_corrected_count")?;
        for (j, (observed, corrected)) in p.observed.into_iter().zip(r.corrected).enumerate() {
            writeln!(
                &mut s,
                "{}\t{}\t{}\t{}\t{}",
                j + 1,
                j as u32 * p.gate_ps,
                (j + 1) as u32 * p.gate_ps,
                observed,
                corrected
            )?;
        }
        writeln!(&mut s, "pair\texact_integrated_ratio\tratio_f64\tapparent_lifetime_ns")?;
        for (j, (((hi, lo), ratio), apparent)) in
            [(a, b), (b, c)].into_iter().zip(r.ratios).zip(r.apparent_ns).enumerate()
        {
            writeln!(&mut s, "{}-{}\t{lo}/{hi}\t{}\t{}", j + 1, j + 2, n(ratio), n(apparent))?;
        }
        writeln!(
            &mut s,
            "predicted_third_corrected_exact\t{}/{a}\npredicted_third_corrected_f64\t{}",
            r.expected_third_numerator,
            n(r.expected_third)
        )?;
        writeln!(
            &mut s,
            "observed_minus_predicted_third_corrected_exact\t{}/{a}\nobserved_minus_predicted_third_corrected_f64\t{}",
            r.residual_numerator,
            n(r.residual)
        )?;
        writeln!(&mut s, "exact_geometric_progression\t{}", r.common_ns.is_some())?;
        match r.common_ns {
            Some(t) => writeln!(&mut s, "common_ideal_lifetime_ns\t{}", n(t))?,
            None => writeln!(&mut s, "common_ideal_lifetime_ns\tundefined_exact_model_mismatch")?,
        }
        Ok(s)
    }

    pub(super) fn show(&mut self, ui: &mut Ui) {
        let enable = ui.checkbox(&mut self.enabled, tr("Explore time-gated fluorescence (authored counts)"));
        #[cfg(test)]
        {
            self.hits = Hits::default();
            self.hits.enable = Some(enable.rect);
        }
        #[cfg(not(test))]
        let _ = enable;
        if !self.enabled {
            return;
        }
        ui.small(tr("Fluorescent materials can return similar steady-state spectra yet have different emission decay dynamics. This independent numerical worksheet integrates three consecutive equal-duration detector gates after an ideal excitation impulse. It does not use the spectral mixture, current artwork, RGB or the visible fluorescence budget."));
        ui.strong(tr("Authored gate conditions (draft)"));
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Common gate duration and separation (ps)"));
            let _d = ui.add(egui::DragValue::new(&mut self.draft.gate_ps).range(0..=lab::MAX_GATE_PS));
            ui.label(tr("Identical background count per gate"));
            let _b = ui.add(egui::DragValue::new(&mut self.draft.background).range(0..=lab::MAX_COUNT));
            #[cfg(test)]
            {
                self.hits.fields[0] = Some(_d.id);
                self.hits.fields[1] = Some(_b.id);
            }
        });
        ui.horizontal_wrapped(|ui| {
            for ((_j, label), observed) in
                [(0, tr("Gate 1 observed count")), (1, tr("Gate 2 observed count")), (2, tr("Gate 3 observed count"))]
                    .into_iter()
                    .zip(&mut self.draft.observed)
            {
                ui.label(label);
                let _field = ui.add(egui::DragValue::new(observed).range(0..=lab::MAX_COUNT));
                #[cfg(test)]
                {
                    self.hits.fields[_j + 2] = Some(_field.id);
                }
            }
        });
        ui.small(tr("Bounds: gate duration 1–1,000,000 ps; at most one billion authored integer counts per gate, including background. All corrected counts must be positive and strictly decrease. Equal exposure, detector sensitivity and constant background are assumed; no physical count data are admitted."));
        ui.horizontal_wrapped(|ui| {
            if ui.button(tr("Draft exact decay example")).clicked() {
                self.draft = Input::default();
            }
            if ui.button(tr("Draft slower third gate example")).clicked() {
                self.draft = Input { observed: [105, 55, 40], ..Input::default() };
            }
            let evaluate = ui.button(tr("Evaluate authored fluorescence gates"));
            #[cfg(test)]
            {
                self.hits.evaluate = Some(evaluate.rect);
            }
            if evaluate.clicked() {
                self.evaluate();
            }
        });
        if let Some(error) = self.notice {
            let why = match error {
                Error::GateWidth => tr("Gate duration must be positive within its software range"),
                Error::CountBound => tr("Authored count exceeds the bounded worksheet"),
                Error::NonpositiveSignal => tr("Each observed gate must exceed the declared background"),
                Error::NondecayingPair => {
                    tr("Both adjacent corrected pairs must strictly decrease for finite positive lifetimes")
                }
                Error::NonfiniteResult => tr("Apparent lifetime is not finite and positive"),
            };
            ui.colored_label(
                ui.visuals().warn_fg_color,
                if self.admitted.is_some() {
                    format!("{}: {why}", tr("Evaluated fluorescence gates unchanged"))
                } else {
                    why.to_owned()
                },
            );
        }
        let Some(r) = self.admitted else { return };
        if self.draft != r.input {
            ui.small(tr(
                "Draft changed; this chart, lifetime and Copy retain the last admitted counts until Evaluate succeeds.",
            ));
        }
        ui.separator();
        ui.strong(tr("Evaluated authored gates (frozen)"));
        let p = r.input;
        ui.monospace(format!(
            "{} {} ps · {} {}",
            tr("Equal gate width and separation"),
            p.gate_ps,
            tr("Background per gate"),
            p.background
        ));
        ui.small(tr("Bars show integrated counts, not instantaneous intensity. They share one linear count scale and consecutive time intervals. Gold marks the third total count predicted from the first two corrected gates plus the identical background."));
        let _rect = diagram(ui, r);
        #[cfg(test)]
        {
            self.hits.chart = Some(_rect);
        }
        ui.horizontal_wrapped(|ui| {
            for (label, color) in [
                (tr("Declared background"), BACKGROUND),
                (tr("Corrected signal"), SIGNAL),
                (tr("Predicted third total"), PREDICTED),
            ] {
                let (rect, _) = ui.allocate_exact_size(vec2(14., 7.), Sense::hover());
                ui.painter().rect_filled(rect, 0., color);
                ui.label(label);
            }
        });
        for (j, ((label, observed), corrected)) in
            [tr("Evaluated gate 1"), tr("Evaluated gate 2"), tr("Evaluated gate 3")]
                .into_iter()
                .zip(p.observed)
                .zip(r.corrected)
                .enumerate()
        {
            ui.monospace(format!(
                "{label} · {}–{} ps · {} {} · {} {}",
                j as u32 * p.gate_ps,
                (j + 1) as u32 * p.gate_ps,
                tr("Observed"),
                observed,
                tr("Corrected"),
                corrected
            ));
        }
        ui.separator();
        let [a, b, c] = r.corrected;
        for (((label, (hi, lo)), ratio), apparent) in
            [tr("Apparent lifetime, gates 1–2"), tr("Apparent lifetime, gates 2–3")]
                .into_iter()
                .zip([(a, b), (b, c)])
                .zip(r.ratios)
                .zip(r.apparent_ns)
        {
            ui.monospace(format!("{label} · {:.9e} ns", apparent));
            ui.monospace(format!("{} {}/{} ≈ {:.9e}", tr("Exact integrated ratio"), lo, hi, ratio));
        }
        ui.monospace(format!(
            "{} {}/{} ≈ {:.9e}",
            tr("Predicted third corrected count"),
            r.expected_third_numerator,
            r.corrected[0],
            r.expected_third
        ));
        ui.monospace(format!(
            "{} {}/{} ≈ {:.9e}",
            tr("Observed minus predicted third corrected count"),
            r.residual_numerator,
            r.corrected[0],
            r.residual
        ));
        if let Some(t) = r.common_ns {
            ui.strong(tr("Exact geometric progression of authored counts"));
            ui.monospace(format!("{} {t:.9e} ns", tr("Common ideal single-decay lifetime")));
            ui.small(tr("The exact two ratios agree. This demonstrates consistency with the ideal single-exponential model only for these authored gates; it does not identify a single physical emitter."));
        } else {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                tr("Ratios differ exactly; no common ideal lifetime is reported."),
            );
            ui.small(if r.residual_numerator > 0 {
                tr("The third corrected gate is larger than the first two predict.")
            } else {
                tr("The third corrected gate is smaller than the first two predict.")
            });
            ui.small(tr("This algebraic discrepancy has no statistical significance or material attribution assigned. A very small nonzero discrepancy can be invisible in the chart but remains in the exact count fraction."));
        }
        let copy = ui.button(tr("Copy evaluated fluorescence gates (TSV)"));
        #[cfg(test)]
        {
            self.hits.copy = Some(copy.rect);
        }
        if copy.clicked() {
            match self.receipt() {
                Ok(text) => ui.ctx().copy_text(text),
                Err(error) => {
                    ui.colored_label(ui.visuals().warn_fg_color, error.to_string());
                }
            }
        }
        ui.small(tr("No actual instrument response, repeated excitation, detector timing/gain, shot noise, uncertain background, multiexponential fit, filters or specimen effects are modeled. Lifetime and count precision are not uncertainty estimates; uncertainty is unknown. Real material identification requires calibrated timing and response, acquisition metadata, experiment-specific error estimates and independent evidence. This is not FLIM acquisition, varnish identification, pigment chemistry, colorimetry or a paint operation."));
        ui.hyperlink_to(
            tr("Silva et al. · integrated gates and instrument-response deconvolution"),
            "https://doi.org/10.1155/2018/1371386",
        );
        ui.hyperlink_to(tr("Chang and Mycek · gating and lifetime precision"), "https://doi.org/10.1117/1.3494566");
        ui.hyperlink_to(
            tr("Mattana et al. · time-resolved artistic pigments and binders"),
            "https://doi.org/10.3390/molecules27051475",
        );
        ui.hyperlink_to(
            tr("Wilda et al. · fluorescence lifetime imaging in painting conservation"),
            "https://doi.org/10.1186/s40494-023-00957-w",
        );
    }
}

/// Three equal time slots and a single y scale. The exact predicted
/// third corrected integral is smaller than corrected gate 2, so adding
/// the common background never exceeds the observed maximum.
fn diagram(ui: &mut Ui, r: Report) -> Rect {
    let (outer, _) = ui.allocate_exact_size(vec2(ui.available_width().clamp(0., 480.), 120.), Sense::hover());
    let chart = outer.shrink(8.);
    if !chart.is_positive() {
        return chart;
    }
    let p = ui.painter().with_clip_rect(outer);
    let scale = f64::from(r.input.observed[0]);
    let y = |count: f64| chart.bottom() - chart.height() * (count / scale) as f32;
    let bg_y = y(f64::from(r.input.background));
    let w = chart.width() / 3.;
    let gap = (w * 0.16).min(10.);
    for (j, &count) in r.input.observed.iter().enumerate() {
        let x0 = chart.left() + j as f32 * w + gap;
        let x1 = chart.left() + (j + 1) as f32 * w - gap;
        let observed_y = y(f64::from(count));
        if r.input.background > 0 {
            p.rect_filled(Rect::from_min_max(pos2(x0, bg_y), pos2(x1, chart.bottom())), 0., BACKGROUND);
        }
        p.rect_filled(Rect::from_min_max(pos2(x0, observed_y), pos2(x1, bg_y)), 0., SIGNAL);
        if j == 2 {
            let predict_y = y(r.expected_third + f64::from(r.input.background));
            p.line_segment([pos2(x0, predict_y), pos2(x1, predict_y)], Stroke::new(2., PREDICTED));
        }
    }
    p.line_segment([chart.left_bottom(), chart.right_bottom()], ui.visuals().widgets.noninteractive.fg_stroke);
    chart
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_fluorescence_lifetime_gates_actual_chart_clipboard_refusal() {
        use egui::{
            Event, FullOutput, Modifiers, OutputCommand, PointerButton, Pos2, RawInput, Shape,
            accesskit::{Action, ActionData, ActionRequest, TreeId},
        };
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1100., 2000.));
        let mut panel = LifetimePanel::default();
        let mut time = 0.;
        let mut frame = |p: &mut LifetimePanel, events| {
            time += 1. / 60.;
            let mut out = ctx
                .run_ui(RawInput { screen_rect: Some(screen), time: Some(time), events, ..Default::default() }, |ui| {
                    p.show(ui)
                });
            out.textures_delta.clear();
            out
        };
        let click =
            |p: &mut LifetimePanel, at: Pos2, frame: &mut dyn FnMut(&mut LifetimePanel, Vec<Event>) -> FullOutput| {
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
        let set = |p: &mut LifetimePanel,
                   field: usize,
                   value: u32,
                   frame: &mut dyn FnMut(&mut LifetimePanel, Vec<Event>) -> FullOutput| {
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
        let run = |p: &mut LifetimePanel, frame: &mut dyn FnMut(&mut LifetimePanel, Vec<Event>) -> FullOutput| {
            let at = p.hits.evaluate.unwrap().center();
            click(p, at, frame)
        };
        let copy = |p: &mut LifetimePanel, frame: &mut dyn FnMut(&mut LifetimePanel, Vec<Event>) -> FullOutput| {
            let at = p.hits.copy.unwrap().center();
            click(p, at, frame)
                .platform_output
                .commands
                .into_iter()
                .find_map(|cmd| match cmd {
                    OutputCommand::CopyText(t) => Some(t),
                    _ => None,
                })
                .expect("actual fluorescence gates clipboard")
        };
        let _ = frame(&mut panel, vec![]);
        assert!(!panel.enabled && panel.hits.copy.is_none());
        let at = panel.hits.enable.unwrap().center();
        let _ = click(&mut panel, at, &mut frame);
        assert!(panel.enabled);
        let out = frame(&mut panel, vec![]);
        let chart = panel.hits.chart.unwrap();
        let bars = |out: &FullOutput, color: Color32, chart: Rect| -> Vec<Rect> {
            out.shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    Shape::Rect(r) if r.fill == color && chart.contains_rect(r.rect) => Some(r.rect),
                    _ => None,
                })
                .collect()
        };
        let bg = bars(&out, BACKGROUND, chart);
        let signal = bars(&out, SIGNAL, chart);
        assert_eq!(bg.len(), 3);
        assert_eq!(signal.len(), 3);
        let close = |a: f32, b: f32| assert!((a - b).abs() < 1e-3, "{a} != {b}");
        for j in 0..3 {
            close(bg[j].height() / chart.height(), 5. / 105.);
            close(signal[j].height() / chart.height(), [100., 50., 25.][j] / 105.);
            close(signal[j].bottom(), bg[j].top());
            close(bg[j].bottom(), chart.bottom());
        }
        let prediction = |out: &FullOutput| -> f32 {
            out.shapes
                .iter()
                .find_map(|s| match &s.shape {
                    Shape::LineSegment { points, stroke } if stroke.color == PREDICTED => Some(points[0].y),
                    _ => None,
                })
                .unwrap()
        };
        close(prediction(&out), signal[2].top());
        let initial = panel.admitted.unwrap();
        let first = copy(&mut panel, &mut frame);
        assert!(first.contains("1\t0\t2000\t105\t100\n"));
        assert!(first.contains("3\t4000\t6000\t30\t25\n"));
        assert!(first.contains("observed_minus_predicted_third_corrected_exact\t0/100\n"));
        let t = first
            .lines()
            .find_map(|line| line.strip_prefix("common_ideal_lifetime_ns\t"))
            .unwrap()
            .parse::<f64>()
            .unwrap();
        assert_eq!(t.to_bits(), initial.common_ns.unwrap().to_bits());
        assert!((t - 2.8853900817779268).abs() < 1e-14);
        set(&mut panel, 4, 40, &mut frame);
        assert_eq!(copy(&mut panel, &mut frame), first);
        let _ = run(&mut panel, &mut frame);
        assert_eq!(panel.admitted.unwrap().residual, 10.);
        assert!(panel.admitted.unwrap().common_ns.is_none());
        let out = frame(&mut panel, vec![]);
        let signal = bars(&out, SIGNAL, panel.hits.chart.unwrap());
        assert_eq!(signal.len(), 3);
        assert!(prediction(&out) > signal[2].top());
        let changed = copy(&mut panel, &mut frame);
        assert!(changed.contains("3\t4000\t6000\t40\t35\n"));
        assert!(changed.contains("observed_minus_predicted_third_corrected_exact\t1000/100\n"));
        assert!(changed.contains("common_ideal_lifetime_ns\tundefined_exact_model_mismatch\n"));
        let admitted = panel.admitted;
        set(&mut panel, 4, 5, &mut frame);
        let _ = run(&mut panel, &mut frame);
        assert_eq!(panel.notice, Some(Error::NonpositiveSignal));
        assert_eq!(panel.admitted, admitted);
        assert_eq!(copy(&mut panel, &mut frame), changed);
        set(&mut panel, 4, 55, &mut frame);
        let _ = run(&mut panel, &mut frame);
        assert_eq!(panel.notice, Some(Error::NondecayingPair));
        assert_eq!(panel.admitted, admitted);
        assert_eq!(copy(&mut panel, &mut frame), changed);
        set(&mut panel, 4, 30, &mut frame);
        set(&mut panel, 0, 0, &mut frame);
        let _ = run(&mut panel, &mut frame);
        assert_eq!(panel.notice, Some(Error::GateWidth));
        assert_eq!(copy(&mut panel, &mut frame), changed);
        set(&mut panel, 0, 2000, &mut frame);
        let _ = run(&mut panel, &mut frame);
        assert_eq!(panel.notice, None);
        assert_eq!(panel.admitted, Some(initial));
        assert_eq!(copy(&mut panel, &mut frame), first);
    }

    #[test]
    fn default_failure_recovery_retention() {
        let i = Input::default();
        let p = LifetimePanel::default();
        let expected = lab::evaluate(i).unwrap();
        assert_eq!(p.admitted, Some(expected));
        assert!(p.notice.is_none());
        let text = p.receipt().unwrap();
        let mut q = LifetimePanel::with_initial(i, Err(Error::GateWidth));
        assert!(q.admitted.is_none());
        assert_eq!(q.notice, Some(Error::GateWidth));
        assert!(q.receipt().is_err());
        q.enabled = true;
        let ctx = egui::Context::default();
        let _ = ctx.run_ui(egui::RawInput::default(), |ui| q.show(ui));
        assert!(q.hits.evaluate.is_some() && q.hits.copy.is_none() && q.hits.chart.is_none());
        q.draft.gate_ps = 0;
        q.evaluate();
        assert!(q.admitted.is_none());
        q.draft = i;
        q.evaluate();
        assert_eq!(q.receipt().unwrap(), text);
        assert!(q.notice.is_none());
        q.draft.observed[2] = 0;
        q.evaluate();
        assert!(q.notice.is_some());
        assert_eq!(q.receipt().unwrap(), text);
    }
}
