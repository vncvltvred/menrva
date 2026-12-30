//! Detached infinitesimal wrinkling threshold and unstable trial-mode band.
#[cfg(test)]
use egui::Rect;
use egui::{Color32, Sense, Stroke, Ui, pos2, vec2};
use menrva_core::{
    paint_film_lab::wrinkling::{self as lab, Comparison, Error, Input, Stability},
    tr,
};

const MODE_COLORS: [Color32; 2] = [Color32::from_rgb(93, 166, 174), Color32::from_rgb(210, 144, 90)];
#[cfg(test)]
#[derive(Default)]
struct Hits {
    fields: [Option<egui::Id>; 5],
    evaluate: Option<Rect>,
    copy: Option<Rect>,
}
/// The built-in example is admitted by the same checked core constructor as user drafts.
pub(super) struct WrinklingPanel(Result<LoadedWrinklingPanel, Error>);

impl Default for WrinklingPanel {
    fn default() -> Self {
        Self(LoadedWrinklingPanel::try_new())
    }
}

impl WrinklingPanel {
    pub(super) fn show(&mut self, ui: &mut Ui) {
        match &mut self.0 {
            Ok(panel) => panel.show(ui),
            Err(error) => {
                ui.colored_label(ui.visuals().warn_fg_color, error.to_string());
            }
        }
    }

    #[cfg(test)]
    pub(super) fn evidence(&self) -> Comparison {
        self.0.as_ref().unwrap().evidence()
    }
}

struct LoadedWrinklingPanel {
    draft: Input,
    evaluated: Comparison,
    notice: Option<Error>,
    #[cfg(test)]
    hits: Hits,
}
impl LoadedWrinklingPanel {
    fn try_new() -> Result<Self, Error> {
        let draft = Input::default();
        Ok(Self {
            draft,
            evaluated: lab::compare(draft)?,
            notice: None,
            #[cfg(test)]
            hits: Hits::default(),
        })
    }
}
fn state_name(s: Stability) -> &'static str {
    match s {
        Stability::Below => tr("Below onset"),
        Stability::At => tr("At exact onset"),
        Stability::Above => tr("Above onset"),
    }
}
impl LoadedWrinklingPanel {
    #[cfg(test)]
    fn evidence(&self) -> Comparison {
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
        let mut s = String::new();
        s.push_str("menrva_virtual_elastic_half_space_wrinkling_onset_v1\n");
        s.push_str("scope\tinfinitesimal_sinusoidal_trial_elastic_half_space_not_actual_wrinkles\n");
        s.push_str(&format!(
            "compressive_membrane_force_over_film_modulus_times_thickness_millionths\t{}\n",
            c.input.compression
        ));
        s.push_str("film\tplane_strain_modulus_ratio_film_over_substrate\tfilm_thickness_q1024_reference_length\n");
        for (name, film) in ["A", "B"].into_iter().zip(&c.input.films) {
            s.push_str(&format!("{name}\t{}\t{}\n", film.contrast, film.thickness));
        }
        s.push_str("film\tstability\tcritical_normalized_load\tcritical_wavelength_reference_length\tcritical_kh\trelative_excess\toptimal_quadratic_margin\tunstable_short_neutral_edge\tunstable_long_neutral_edge\tlong_edge_kh\tshort_edge_kh\n");
        for (name, row) in ["A", "B"].into_iter().zip(&c.rows) {
            let state = match row.stability {
                Stability::Below => "below",
                Stability::At => "at",
                Stability::Above => "above",
            };
            s.push_str(&format!(
                "{name}\t{state}\t{}\t{}\t{}\t{}\t{}",
                row.critical_load, row.critical_wavelength, row.critical_kh, row.relative_excess, row.optimal_margin
            ));
            if let Some(b) = row.band {
                s.push_str(&format!("\t{}\t{}\t{}\t{}\n", b.short, b.long, b.kh[0], b.kh[1]));
            } else {
                s.push_str("\tn/a\tn/a\tn/a\tn/a\n");
            }
        }
        s
    }
    fn show(&mut self, ui: &mut Ui) {
        ui.strong(tr("Elastic half-space · infinitesimal wrinkle onset"));
        ui.small(tr("A stiff thin film on a much more compliant elastic substrate can reach a compression at which an infinitesimal sinusoidal mode reduces elastic energy. This comparison uses only the semi-infinite elastic substrate approximation, one sinusoidal direction, no separation, and neglected tangential substrate traction in the foundation model. Do not interpret it as actual drying-paint topography."));
        ui.separator();
        ui.strong(tr("Declared virtual conditions (draft)"));
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Common normalized compressive membrane force (millionths)"));
            let _load = ui.add(egui::DragValue::new(&mut self.draft.compression).range(0..=lab::MAX_LOAD));
            #[cfg(test)]
            {
                self.hits.fields[0] = Some(_load.id);
            }
        });
        for ((_j, name), film) in [(0, tr("Film A")), (1, tr("Film B"))].into_iter().zip(&mut self.draft.films) {
            ui.horizontal_wrapped(|ui| {
                ui.strong(name);
                ui.label(tr("Film / substrate plane-strain modulus ratio"));
                let _r = ui.add(egui::DragValue::new(&mut film.contrast).range(0..=lab::MAX_CONTRAST));
                ui.label(tr("Film thickness (per 1024 reference lengths)"));
                let _h = ui.add(egui::DragValue::new(&mut film.thickness).range(0..=lab::MAX_THICKNESS));
                #[cfg(test)]
                {
                    self.hits.fields[2 * _j + 1] = Some(_r.id);
                    self.hits.fields[2 * _j + 2] = Some(_h.id);
                }
            });
        }
        ui.small(tr("The normalized compressive magnitude is the initial membrane force divided by film thickness and film plane-strain modulus; for zero transverse flat-state strain it equals the compressive axial strain magnitude in this model. A common normalized value does not imply identical absolute force. The domain limits (0–1% normalized compression, modulus ratio 375–192000, thickness 1/4–4 unassigned lengths) keep the selected onset modes in a thin-film, small-load comparison, but are not measured material bounds or finite-substrate validity tests."));
        ui.horizontal_wrapped(|ui| {
            if ui.button(tr("Illustrative wrinkle onset example")).clicked() {
                self.draft = Input::default();
            }
            if ui.button(tr("Match B contrast to A")).clicked() {
                self.draft.films[1].contrast = self.draft.films[0].contrast;
            }
            if ui.button(tr("Match B thickness to A")).clicked() {
                self.draft.films[1].thickness = self.draft.films[0].thickness;
            }
            let run = ui.button(tr("Evaluate wrinkle onset comparison"));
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
                Error::Contrast => tr("Plane-strain modulus contrast outside declared high-contrast range"),
                Error::Thickness => tr("Film thickness outside declared virtual length range"),
                Error::Load => tr("Normalized compressive membrane force outside declared range"),
                Error::Model => tr("Virtual elastic onset stability check failed"),
            };
            ui.colored_label(ui.visuals().warn_fg_color, format!("{}: {why}", tr("Evaluated wrinkle onset unchanged")));
        }
        if self.draft != self.evaluated.input {
            ui.small(tr("Draft changed; the diagram and Copy retain the exact last admitted conditions until Evaluate succeeds."));
        }
        ui.separator();
        ui.strong(tr("Evaluated source conditions (frozen)"));
        let c = &self.evaluated;
        ui.monospace(format!(
            "{} {} · {} {} / {} · {} {} / {} (Q10)",
            tr("Compression (millionths)"),
            c.input.compression,
            tr("Modulus ratio A / B"),
            c.input.films[0].contrast,
            c.input.films[1].contrast,
            tr("Thickness A / B"),
            c.input.films[0].thickness,
            c.input.films[1].thickness
        ));
        ui.small(tr("The shared logarithmic wavelength axis marks the preferred infinitesimal onset mode with a vertical tick. A coloured interval appears only when the flat state has negative quadratic energy change for those sinusoidal trial modes. The edges are neutral, not unstable. No drawn line describes physical film amplitude or a realised wrinkle pattern."));
        diagram(ui, c);
        for ((name, row), color) in [tr("Film A"), tr("Film B")].into_iter().zip(c.rows).zip(MODE_COLORS) {
            ui.separator();
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(vec2(17., 7.), Sense::hover());
                ui.painter().rect_filled(rect, 1., color);
                ui.strong(name);
                ui.label(state_name(row.stability));
            });
            number(ui, tr("Critical normalized compression"), row.critical_load);
            number(ui, tr("Preferred onset wavelength (reference lengths)"), row.critical_wavelength);
            number(ui, tr("Preferred onset wavenumber × film thickness"), row.critical_kh);
            number(ui, tr("Applied / critical normalized compression minus one"), row.relative_excess);
            number(ui, tr("Optimal normalized quadratic stability margin"), row.optimal_margin);
            if let Some(b) = row.band {
                number(ui, tr("Short neutral-edge wavelength (reference lengths)"), b.short);
                number(ui, tr("Long neutral-edge wavelength (reference lengths)"), b.long);
                ui.small(tr(
                    "Only the open interval between those two wavelengths is unstable in this linear trial comparison.",
                ));
            } else if row.stability == Stability::At {
                ui.small(tr("Exactly one marginal onset mode in this ideal model; no open unstable band or finite wrinkle amplitude is predicted."));
            } else {
                ui.small(tr("No unstable sinusoidal wavelength in this restricted half-space approximation. Other deformation or damage mechanisms were not tested."));
            }
        }
        if c.input.films[0].contrast == c.input.films[1].contrast {
            ui.small(tr("With the same modulus contrast, thickness does not change the normalized onset threshold. It scales every wavelength by the thickness ratio in this ideal half-space model."));
        }
        ui.small(tr("Critical classification uses the exact integer cube comparison, not a rounded decimal threshold. At exact onset the margin is zero. A negative margin indicates a reduction in quadratic energy for the preferred mode, not a realised wrinkle or quantified damage."));
        let copy = ui.button(tr("Copy evaluated wrinkle onset (TSV)"));
        #[cfg(test)]
        {
            self.hits.copy = Some(copy.rect);
        }
        if copy.clicked() {
            ui.ctx().copy_text(self.receipt());
        }
        ui.small(tr("Real paint wrinkling can involve curing gradients, a liquid or viscoelastic interior, yield stress, finite thickness, adhesion and kinetic mode selection. Those mechanisms are outside this static elastic half-space experiment; no finite-substrate, growing amplitude, crack, flow, recipe, treatment or painting operation is inferred."));
        ui.hyperlink_to(
            tr("Huang, Hong and Suo · elastic film, half-space limit (primary model)"),
            "https://doi.org/10.1016/j.jmps.2005.03.007",
        );
        ui.hyperlink_to(
            tr("Ranquet et al. · observed drying-paint wrinkling and material conditions"),
            "https://doi.org/10.1038/s41467-023-36859-5",
        );
    }
}
fn number(ui: &mut Ui, label: &str, v: f64) {
    ui.monospace(format!("{label} · {v:.6e}"));
}
fn diagram(ui: &mut Ui, c: &Comparison) {
    let (mut lo, mut hi) = (f64::INFINITY, 0_f64);
    for row in c.rows {
        lo = lo.min(row.critical_wavelength);
        hi = hi.max(row.critical_wavelength);
        if let Some(b) = row.band {
            lo = lo.min(b.short);
            hi = hi.max(b.long);
        }
    }
    // A real log-scale margin for both edge markers, including one
    // identical wavelength/no-band case. No transformation of the receipt.
    lo /= 1.25;
    hi *= 1.25;
    let low = lo.ln();
    let span = hi.ln() - low;
    let (outer, _) = ui.allocate_exact_size(vec2(ui.available_width().clamp(0., 600.), 95.), Sense::hover());
    let r = outer.shrink(12.);
    if !r.is_positive() {
        return;
    }
    let x = |lambda: f64| r.left() + ((lambda.ln() - low) / span) as f32 * r.width();
    let p = ui.painter().with_clip_rect(outer);
    for (j, (row, c)) in c.rows.iter().zip(MODE_COLORS).enumerate() {
        let y = r.top() + (j as f32 + 0.5) * r.height() / 2.;
        p.line_segment([pos2(r.left(), y), pos2(r.right(), y)], ui.visuals().widgets.noninteractive.fg_stroke);
        if let Some(b) = row.band {
            p.line_segment([pos2(x(b.short), y), pos2(x(b.long), y)], Stroke::new(6., c));
            for edge in [b.short, b.long] {
                p.circle_filled(pos2(x(edge), y), 3., ui.visuals().panel_fill);
                p.circle_stroke(pos2(x(edge), y), 3., Stroke::new(1., c));
            }
        }
        let onset = x(row.critical_wavelength);
        p.line_segment([pos2(onset, y - 10.), pos2(onset, y + 10.)], Stroke::new(2.5, c));
    }
    ui.monospace(format!("{} {:.6e} – {:.6e}", tr("Log wavelength axis (reference lengths)"), lo, hi));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_wrinkle_onset_plot_exact_threshold_and_refused_draft() {
        use egui::{
            Event, FullOutput, Modifiers, OutputCommand, PointerButton, Pos2, RawInput, Shape,
            accesskit::{Action, ActionData, ActionRequest, TreeId},
        };
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1100., 2400.));
        let mut p = LoadedWrinklingPanel::try_new().unwrap();
        let mut time = 0.;
        let mut frame = |p: &mut LoadedWrinklingPanel, events| {
            time += 1. / 60.;
            let mut out = ctx
                .run_ui(RawInput { screen_rect: Some(screen), time: Some(time), events, ..Default::default() }, |ui| {
                    p.show(ui)
                });
            out.textures_delta.clear();
            out
        };
        let click = |p: &mut LoadedWrinklingPanel,
                     at: Pos2,
                     frame: &mut dyn FnMut(&mut LoadedWrinklingPanel, Vec<Event>) -> FullOutput| {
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
        let set = |p: &mut LoadedWrinklingPanel,
                   field: usize,
                   value: u32,
                   frame: &mut dyn FnMut(&mut LoadedWrinklingPanel, Vec<Event>) -> FullOutput| {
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
            |p: &mut LoadedWrinklingPanel,
             frame: &mut dyn FnMut(&mut LoadedWrinklingPanel, Vec<Event>) -> FullOutput| {
                let at = p.hits.evaluate.unwrap().center();
                click(p, at, frame)
            };
        let copy = |p: &mut LoadedWrinklingPanel,
                    frame: &mut dyn FnMut(&mut LoadedWrinklingPanel, Vec<Event>) -> FullOutput| {
            let at = p.hits.copy.unwrap().center();
            click(p, at, frame)
                .platform_output
                .commands
                .into_iter()
                .find_map(|cmd| match cmd {
                    OutputCommand::CopyText(t) => Some(t),
                    _ => None,
                })
                .expect("actual elastic onset clipboard")
        };
        fn bands(out: &FullOutput) -> Vec<[Pos2; 2]> {
            out.shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    Shape::LineSegment { points, stroke }
                        if stroke.width == 6. && MODE_COLORS.contains(&stroke.color) =>
                    {
                        Some(*points)
                    }
                    _ => None,
                })
                .collect()
        }
        let initial_out = frame(&mut p, vec![]);
        let band = bands(&initial_out);
        assert_eq!(band.len(), 1);
        assert!(band[0][0].x < band[0][1].x && band[0][0].y == band[0][1].y);
        let initial = p.evaluated;
        let receipt = copy(&mut p, &mut frame);
        assert!(receipt.contains("A\t3000\t1024\n") && receipt.contains("B\t24000\t2048\n"));
        let a = receipt.lines().find(|l| l.starts_with("A\tbelow\t")).unwrap();
        assert!(a.ends_with("\tn/a\tn/a\tn/a\tn/a"));
        let b = receipt.lines().find(|l| l.starts_with("B\tabove\t")).unwrap();
        let short: f64 = b.split('\t').nth(7).unwrap().parse().unwrap();
        assert_eq!(short.to_bits(), initial.rows[1].band.unwrap().short.to_bits());
        assert!((short - 84.09996248424946).abs() < 1e-10);
        set(&mut p, 1, lab::MIN_CONTRAST - 1, &mut frame);
        assert_eq!(copy(&mut p, &mut frame), receipt);
        evaluate(&mut p, &mut frame);
        assert_eq!(p.notice, Some(Error::Contrast));
        assert_eq!(p.evaluated, initial);
        assert_eq!(copy(&mut p, &mut frame), receipt);
        set(&mut p, 1, 3000, &mut frame);
        for (load, state, n) in [(2499, Stability::Below, 1), (2500, Stability::At, 1), (2501, Stability::Above, 2)] {
            set(&mut p, 0, load, &mut frame);
            evaluate(&mut p, &mut frame);
            assert!(p.notice.is_none());
            assert_eq!(p.evaluated.rows[0].stability, state);
            let out = frame(&mut p, vec![]);
            assert_eq!(bands(&out).len(), n);
            if state == Stability::At {
                let receipt = copy(&mut p, &mut frame);
                let row = receipt.lines().find(|l| l.starts_with("A\tat\t")).unwrap();
                assert!(row.ends_with("\t0\t0\tn/a\tn/a\tn/a\tn/a"));
            }
        }
        set(&mut p, 0, 0, &mut frame);
        evaluate(&mut p, &mut frame);
        assert!(bands(&frame(&mut p, vec![])).is_empty());
        assert_eq!(p.evaluated.rows[0].stability, Stability::Below);
        assert_eq!(p.evaluated.rows[1].stability, Stability::Below);
    }
}
