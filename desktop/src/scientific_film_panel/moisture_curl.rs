//! Detached matched-half-average preferred-strain bending comparison.
#[cfg(test)]
use egui::Rect;
use egui::{Color32, Sense, Shape, Stroke, Ui, pos2, vec2};
use menrva_core::{
    paint_film_lab::moisture_curl::{self as lab, Comparison, Error, Input, Ratio, Row},
    tr,
};

const PROFILE_CURVE: Color32 = Color32::from_rgb(127, 192, 197);
#[cfg(test)]
#[derive(Default)]
struct Hits {
    fields: [Option<egui::Id>; 4],
    evaluate: Option<Rect>,
    copy: Option<Rect>,
}
pub(super) struct MoistureCurlPanel {
    draft: Input,
    evaluated: Option<Comparison>,
    notice: Option<Error>,
    #[cfg(test)]
    hits: Hits,
}
impl Default for MoistureCurlPanel {
    fn default() -> Self {
        let draft = Input::default();
        let (evaluated, notice) = match lab::compare(draft) {
            Ok(c) => (Some(c), None),
            Err(e) => (None, Some(e)),
        };
        Self {
            draft,
            evaluated,
            notice,
            #[cfg(test)]
            hits: Hits::default(),
        }
    }
}
impl MoistureCurlPanel {
    #[cfg(test)]
    pub(super) fn evidence(&self) -> Comparison {
        self.evaluated.expect("admitted initial comparison") // i18n: literal
    }
    fn evaluate(&mut self) {
        match lab::compare(self.draft) {
            Ok(c) => {
                self.evaluated = Some(c);
                self.notice = None;
            }
            Err(e) => self.notice = Some(e),
        }
    }
    fn receipt(c: &Comparison) -> String {
        let i = c.input;
        let mut s = String::new();
        s.push_str("menrva_virtual_matched_half_curl_geometry_v1\n");
        s.push_str("scope\thomogeneous_normal_small_slope_beam_not_actual_paper\n");
        s.push_str(&format!(
            "bottom_top_preferred_strain_half_average_micro\t{}\t{}\n",
            i.half_preferred[0], i.half_preferred[1]
        ));
        s.push_str(&format!("axial_modulus_q1024\t{}\n", i.modulus));
        s.push_str(&format!("span_over_full_thickness\t{}\n", i.span));
        s.push_str(&format!("preferred_mean\t{}\npreferred_top_minus_bottom\t{}\n", c.mean, c.difference));
        s.push_str("profile\tcondition\tmid_strain\tkappa_h\tnormalized_axial_resultant\tnormalized_internal_bending_moment\tnormalized_holding_moment\tnormalized_elastic_energy\tend_deflection_over_thickness\n");
        for (name, p) in
            ["uniform_mean", "linear_matched_halves", "piecewise_matched_halves"].into_iter().zip(c.profiles)
        {
            for (mode, r) in [("free", p.free), ("held_flat_axially_free", p.flat)] {
                s.push_str(&format!(
                    "{name}\t{mode}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
                    r.mid_strain, r.curvature, r.resultant, r.moment, r.holding_moment, r.energy, r.end_deflection
                ));
            }
        }
        s.push_str(
            "profile\tcondition\tdepth_side\tpreferred_strain\ttotal_strain\telastic_strain\tnormalized_stress\n",
        );
        for (name, p) in
            ["uniform_mean", "linear_matched_halves", "piecewise_matched_halves"].into_iter().zip(c.profiles)
        {
            for (mode, r) in [("free", p.free), ("held_flat_axially_free", p.flat)] {
                for ((((depth, preferred), total), elastic), stress) in
                    ["bottom", "interface_minus", "interface_plus", "top"]
                        .into_iter()
                        .zip(r.preferred)
                        .zip(r.total)
                        .zip(r.elastic)
                        .zip(r.stress)
                {
                    s.push_str(&format!(
                        "{name}\t{mode}\t{depth}\t{}\t{}\t{}\t{}\n",
                        preferred, total, elastic, stress
                    ));
                }
            }
        }
        s
    }
    pub(super) fn show(&mut self, ui: &mut Ui) {
        ui.strong(tr("Through-thickness strain · free curl and flat restraint"));
        ui.small(tr("Two prescribed preferred-strain profiles can have identical averages in the two depth halves but different bending and elastic mismatch. Assume a homogeneous one-axis linearly elastic beam with normalized total thickness one, constant axial modulus, small strain and slope. No actual moisture profile, material or time is inferred."));
        ui.separator();
        ui.strong(tr("Declared virtual conditions (draft)"));
        ui.horizontal_wrapped(|ui| {
            for ((_j, label), preference) in [
                (0, tr("Bottom-half average preferred strain (microstrain)")),
                (1, tr("Top-half average preferred strain (microstrain)")),
            ]
            .into_iter()
            .zip(&mut self.draft.half_preferred)
            {
                ui.label(label);
                let _v = ui.add(egui::DragValue::new(preference).range(-lab::MAX_PREFERRED..=lab::MAX_PREFERRED));
                #[cfg(test)]
                {
                    self.hits.fields[_j] = Some(_v.id);
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Virtual axial modulus (per 1024 reference)"));
            let _e = ui.add(egui::DragValue::new(&mut self.draft.modulus).range(0..=lab::MAX_MODULUS));
            ui.label(tr("Displayed span (full-thickness units)"));
            let _span = ui.add(egui::DragValue::new(&mut self.draft.span).range(0..=lab::MAX_SPAN));
            #[cfg(test)]
            {
                self.hits.fields[2] = Some(_e.id);
                self.hits.fields[3] = Some(_span.id);
            }
        });
        ui.small(tr("The two inputs are mean preferred axial strains over each half, NOT endpoint strains or moisture fractions. A linear profile matching them can reach more extreme surface values than either entered number. Positive is preferred extension, negative contraction."));
        ui.horizontal_wrapped(|ui| {
            if ui.button(tr("Illustrative gradient example")).clicked() {
                self.draft = Input::default();
            }
            if ui.button(tr("Reverse top and bottom")).clicked() {
                self.draft.half_preferred.swap(0, 1);
            }
            let run = ui.button(tr("Evaluate curl comparison"));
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
                Error::Input => tr("Virtual preferred strain, modulus or normalized span outside declared range"),
                Error::Strain => tr("At least one profile exceeds the five percent normal-strain limit"),
                Error::Slope => tr("Free linear profile exceeds the small-slope limit for the declared span"),
                Error::Equilibrium => tr("Virtual curl equilibrium or energy check failed"),
            };
            ui.colored_label(
                ui.visuals().warn_fg_color,
                format!("{}: {why}", tr("Evaluated curl comparison unchanged")),
            );
        }
        let Some(c) = self.evaluated.as_ref() else { return };
        if self.draft != c.input {
            ui.small(tr(
                "Draft changed; the diagrams and Copy retain the last admitted profiles until Evaluate succeeds.",
            ));
        }
        ui.small(tr("Modulus 1/16–64 reference units, span 16–64 thicknesses, all profile preferred/total/elastic strain extrema limited to five percent. The largest free-curve end slope is limited to 1/8 over the declared span. These are numerical restrictions, not real paper's validity bounds."));
        ui.separator();
        ui.strong(tr("Evaluated source conditions (frozen)"));
        let i = c.input;
        ui.monospace(format!(
            "{} {} / {} · {} {}/1024 · {} {}",
            tr("Bottom / top half means (microstrain)"),
            i.half_preferred[0],
            i.half_preferred[1],
            tr("Axial modulus"),
            i.modulus,
            tr("Span"),
            i.span
        ));
        show_ratio(ui, tr("Common mean preferred strain"), c.mean);
        show_ratio(ui, tr("Top-half minus bottom-half preferred strain"), c.difference);
        ui.small(tr("Uniform control matches only the overall mean. The linear and two-band profiles match both half means exactly. Free trials allow overall extension and curvature, held-flat trials keep curvature zero while allowing axial extension; no net axial force is prescribed."));
        ui.small(tr("Centerline sketches use a common span and scale; vertical deflection alone is magnified ×4 for inspection. Positive curvature means the top extends relative to the bottom; axial extension is reported separately. The horizontal line is the flat reference, not the through-thickness stress field."));
        let max_end = c.profiles[1].free.end_deflection.value().abs();
        for (name, p) in [
            tr("Uniform preferred strain · mean control"),
            tr("Linear through-thickness preference"),
            tr("Two-band through-thickness preference"),
        ]
        .into_iter()
        .zip(c.profiles)
        {
            ui.separator();
            ui.strong(name);
            diagram(ui, i.span, p.free, max_end);
            for (mode, r) in [(tr("Free to curl"), p.free), (tr("Held flat, axially free"), p.flat)] {
                ui.label(mode);
                show_ratio(ui, tr("Mid-plane total strain"), r.mid_strain);
                show_ratio(ui, tr("Curvature × reference thickness"), r.curvature);
                show_ratio(ui, tr("Normalized elastic energy"), r.energy);
                show_ratio(ui, tr("Normalized axial resultant"), r.resultant);
                show_ratio(ui, tr("Internal bending moment (normalized)"), r.moment);
                show_ratio(ui, tr("Required balancing holding moment (normalized)"), r.holding_moment);
                show_ratio(ui, tr("Sketch end deflection / thickness"), r.end_deflection);
                ui.small(tr("Bottom surface / lower interface side / upper interface side / top surface"));
                samples(ui, tr("Preferred strain"), r.preferred);
                samples(ui, tr("Total strain"), r.total);
                samples(ui, tr("Elastic strain"), r.elastic);
                samples(ui, tr("Normalized stress"), r.stress);
            }
        }
        if i.half_preferred[0] == i.half_preferred[1] {
            ui.small(tr(
                "Equal half means make both depth profiles uniform. Free and held-flat responses then coincide.",
            ));
        } else {
            ui.small(tr("For this assumed homogeneous beam, the two-band free curvature is exactly three quarters of the linear free curvature. The compatible free linear strain can have zero elastic energy while the step in preferred strain cannot generally be matched without mismatch stress. Holding either gradient flat requires a counter moment."));
        }
        let copy = ui.button(tr("Copy evaluated curl comparison (TSV)"));
        #[cfg(test)]
        {
            self.hits.copy = Some(copy.rect);
        }
        if copy.clicked() {
            ui.ctx().copy_text(Self::receipt(c));
        }
        ui.small(tr("This comparison does not infer actual paper swelling, moisture distribution, bending stiffness from a specimen, two-axis curl, cockling, creep, strength, plasticity, damage, external work history, uptake or a safe treatment. Energy is modeled elastic energy only. No canvas or other scientific study changes."));
        ui.hyperlink_to(
            tr("Dave et al. · matched depth profiles and analytical curvature (primary study)"),
            "https://doi.org/10.1016/j.euromechsol.2024.105339",
        );
    }
}
fn show_ratio(ui: &mut Ui, label: &str, r: Ratio) {
    ui.monospace(format!("{label} · {r} ≈ {:.6e}", r.value()));
}
fn samples(ui: &mut Ui, label: &str, values: [Ratio; 4]) {
    ui.monospace(format!(
        "{label} · {:.5e} / {:.5e} / {:.5e} / {:.5e}",
        values[0].value(),
        values[1].value(),
        values[2].value(),
        values[3].value()
    ));
}
fn diagram(ui: &mut Ui, span: u32, row: Row, max_end: f64) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width().clamp(0., 450.), 96.), Sense::hover());
    let x_room = (r.width() - 16.).max(0.) / span as f32;
    let y_room = (r.height() / 2. - 8.).max(0.);
    let scale = if max_end > 0. { x_room.min(y_room / (4. * max_end as f32)) } else { x_room };
    if scale <= 0. {
        return;
    }
    let origin = r.center();
    let p = ui.painter().with_clip_rect(r);
    let h = span as f32 / 2.;
    p.line_segment(
        [origin - vec2(h * scale, 0.), origin + vec2(h * scale, 0.)],
        ui.visuals().widgets.noninteractive.fg_stroke,
    );
    let k = row.curvature.value();
    let points = (0..=64)
        .map(|i| {
            let x = f64::from(span) * (f64::from(i) / 64. - 0.5);
            let w = -0.5 * k * x * x;
            pos2(origin.x + x as f32 * scale, origin.y - 4. * w as f32 * scale)
        })
        .collect::<Vec<_>>();
    p.add(Shape::line(points, Stroke::new(2., PROFILE_CURVE)));
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_moisture_curl_matched_profile_evaluate_exact_copy_and_domain_refusal() {
        use egui::{
            Event, FullOutput, Modifiers, OutputCommand, PointerButton, Pos2, RawInput,
            accesskit::{Action, ActionData, ActionRequest, TreeId},
        };
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1100., 3000.));
        let mut p = MoistureCurlPanel::default();
        let mut time = 0.;
        let mut frame = |p: &mut MoistureCurlPanel, events| {
            time += 1. / 60.;
            let mut out = ctx
                .run_ui(RawInput { screen_rect: Some(screen), time: Some(time), events, ..Default::default() }, |ui| {
                    p.show(ui)
                });
            out.textures_delta.clear();
            out
        };
        let click = |p: &mut MoistureCurlPanel,
                     at: Pos2,
                     frame: &mut dyn FnMut(&mut MoistureCurlPanel, Vec<Event>) -> FullOutput| {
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
        let set = |p: &mut MoistureCurlPanel,
                   field: usize,
                   value: i32,
                   frame: &mut dyn FnMut(&mut MoistureCurlPanel, Vec<Event>) -> FullOutput| {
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
            |p: &mut MoistureCurlPanel, frame: &mut dyn FnMut(&mut MoistureCurlPanel, Vec<Event>) -> FullOutput| {
                let at = p.hits.evaluate.unwrap().center();
                click(p, at, frame)
            };
        let copy = |p: &mut MoistureCurlPanel,
                    frame: &mut dyn FnMut(&mut MoistureCurlPanel, Vec<Event>) -> FullOutput| {
            let at = p.hits.copy.unwrap().center();
            click(p, at, frame)
                .platform_output
                .commands
                .into_iter()
                .find_map(|cmd| match cmd {
                    OutputCommand::CopyText(t) => Some(t),
                    _ => None,
                })
                .expect("actual curl ledger clipboard")
        };
        let _ = frame(&mut p, vec![]);
        let initial = p.evidence();
        let receipt = copy(&mut p, &mut frame);
        assert!(receipt.contains("linear_matched_halves\tfree\t1/500\t1/250\t0/1\t0/1\t0/1\t0/1\t-64/125\n"));
        assert!(receipt.contains("piecewise_matched_halves\tfree\t1/500\t3/1000\t0/1\t0/1\t0/1\t1/1000000\t-48/125\n"));
        assert!(receipt.contains(
            "piecewise_matched_halves\theld_flat_axially_free\t1/500\t0/1\t0/1\t-1/500\t1/500\t1/250000\t0/1\n"
        ));
        assert!(receipt.contains("piecewise_matched_halves\tfree\tinterface_minus\t1/1000\t1/500\t1/1000\t1/125\n"));
        for (j, v) in [(0, 0), (1, 5001), (3, 25)] {
            set(&mut p, j, v, &mut frame);
        }
        assert_eq!(copy(&mut p, &mut frame), receipt);
        evaluate(&mut p, &mut frame);
        assert_eq!(p.notice, Some(Error::Slope));
        assert_eq!(p.evidence(), initial);
        assert_eq!(copy(&mut p, &mut frame), receipt);
        set(&mut p, 1, 5000, &mut frame);
        evaluate(&mut p, &mut frame);
        assert!(p.notice.is_none());
        let exact = copy(&mut p, &mut frame);
        assert!(exact.contains("linear_matched_halves\tfree\t1/400\t1/100\t"));
        assert!(exact.contains("piecewise_matched_halves\tfree\t1/400\t3/400\t"));
        let boundary = p.evidence();
        for (j, v) in [(0, 48500), (1, 49501), (3, 32)] {
            set(&mut p, j, v, &mut frame);
        }
        evaluate(&mut p, &mut frame);
        assert_eq!(p.notice, Some(Error::Strain));
        assert_eq!(p.evidence(), boundary);
        assert_eq!(copy(&mut p, &mut frame), exact);
        set(&mut p, 1, 49500, &mut frame);
        evaluate(&mut p, &mut frame);
        assert!(p.notice.is_none());
        assert!(copy(&mut p, &mut frame).contains("linear_matched_halves\tfree\ttop\t1/20\t1/20\t0/1\t0/1\n"));
        for (j, v) in [(0, 3000), (1, 1000)] {
            set(&mut p, j, v, &mut frame);
        }
        evaluate(&mut p, &mut frame);
        let reversed = copy(&mut p, &mut frame);
        assert!(reversed.contains("linear_matched_halves\tfree\t1/500\t-1/250\t"));
        assert_eq!(p.evidence().profiles[2].free.energy, initial.profiles[2].free.energy);
        set(&mut p, 0, 1000, &mut frame);
        evaluate(&mut p, &mut frame);
        assert!(
            copy(&mut p, &mut frame).contains("piecewise_matched_halves\tfree\t1/1000\t0/1\t0/1\t0/1\t0/1\t0/1\t0/1\n")
        );
    }
}
