//! Detached ideal finite-column sedimentation–diffusion equilibrium.
use egui::{Color32, Rect, Sense, Shape, Stroke, Ui, pos2, vec2};
use menrva_core::{
    paint_film_lab::sediment_equilibrium::{self as lab, Comparison, Error, Input},
    tr,
};
use std::fmt::Write;

const COLORS: [Color32; 2] = [Color32::from_rgb(93, 166, 174), Color32::from_rgb(210, 144, 90)];
#[cfg(test)]
#[derive(Default)]
struct Hits {
    fields: [Option<egui::Id>; 4],
    evaluate: Option<Rect>,
    copy: Option<Rect>,
}
pub(super) struct SedimentEquilibriumPanel {
    draft: Input,
    evaluated: Option<Comparison>,
    notice: Option<Error>,
    #[cfg(test)]
    hits: Hits,
}
impl Default for SedimentEquilibriumPanel {
    fn default() -> Self {
        let draft = Input::default();
        let evaluated = lab::compare(draft);
        Self {
            draft,
            notice: evaluated.as_ref().err().copied(),
            evaluated: evaluated.ok(),
            #[cfg(test)]
            hits: Hits::default(),
        }
    }
}
impl SedimentEquilibriumPanel {
    #[cfg(test)]
    pub(super) fn evidence(&self) -> Comparison {
        self.evaluated.expect("admitted test comparison") // i18n: literal — test diagnostic.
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
    fn receipt(&self) -> Option<String> {
        let c = self.evaluated.as_ref()?;
        let i = c.input;
        let mut s = String::new();
        writeln!(&mut s, "menrva_virtual_finite_column_sediment_diffusion_equilibrium_v1").ok()?;
        writeln!(
            &mut s,
            "scope\tindependent_dilute_noninteracting_sphere_populations_equilibrium_not_real_paint_or_time"
        )
        .ok()?;
        writeln!(&mut s, "accessible_center_height_over_reference_radius\t{}", lab::HEIGHT_OVER_REFERENCE_RADIUS)
            .ok()?;
        writeln!(&mut s, "reference_signed_buoyant_energy_over_thermal_energy_q1024\t{}", i.reference_bias).ok()?;
        writeln!(&mut s, "particle_radius_a_b_q1024\t{}\t{}", i.radii[0], i.radii[1]).ok()?;
        writeln!(&mut s, "common_mean_particle_volume_fraction_ppm\t{}", i.mean_ppm).ok()?;
        writeln!(&mut s,"population\tsigned_bias_ratio\tconservative_peak_bound_ppm_ratio\tpeak_ppm\tgravitational_length_over_accessible_height\tvolume_weighted_center_height_over_accessible_height\tbottom_ppm\ttop_ppm").ok()?;
        for (name, r) in ["A", "B"].into_iter().zip(&c.rows) {
            let len = r.gravity_length_over_height.map_or_else(|| "unbounded".into(), |l| l.to_string());
            writeln!(
                &mut s,
                "{name}\t{}\t{}\t{}\t{len}\t{}\t{}\t{}",
                r.bias,
                r.peak_bound_ppm,
                r.peak_ppm,
                r.center_height,
                r.samples_ppm[0],
                r.samples_ppm[lab::POINTS - 1]
            )
            .ok()?;
        }
        writeln!(&mut s, "population\tbottom_up_slab_index\tintegrated_particle_volume_fraction_of_population").ok()?;
        for (name, r) in ["A", "B"].into_iter().zip(&c.rows) {
            for (k, f) in r.fractions.iter().enumerate() {
                writeln!(&mut s, "{name}\t{k}\t{f}").ok()?;
            }
        }
        writeln!(&mut s, "population\taccessible_height_fraction\tideal_local_particle_volume_ppm").ok()?;
        for (name, r) in ["A", "B"].into_iter().zip(&c.rows) {
            for (k, v) in r.samples_ppm.iter().enumerate() {
                writeln!(&mut s, "{name}\t{}\t{v}", k as f64 / (lab::POINTS - 1) as f64).ok()?;
            }
        }
        Some(s)
    }
    pub(super) fn show(&mut self, ui: &mut Ui) {
        ui.strong(tr("Gravity and thermal mixing · equilibrium concentration"));
        ui.small(tr("Compare two independent dilute populations of identical spherical particles, with different chosen radii but the same buoyant density contrast, temperature, reference column and mean particle-volume fraction. Gravity biases particle positions while thermal agitation favours mixing. The barometric equilibrium in this finite column is a normalized concentration profile, not a deposition or settling-rate calculation."));
        ui.separator();
        ui.strong(tr("Declared virtual conditions (draft)"));
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Signed reference buoyant energy / thermal energy (per 1024)"));
            let _bias =
                ui.add(egui::DragValue::new(&mut self.draft.reference_bias).range(-lab::MAX_BIAS..=lab::MAX_BIAS));
            ui.label(tr("Mean particle-volume fraction (ppm)"));
            let _mean = ui.add(egui::DragValue::new(&mut self.draft.mean_ppm).range(0..=lab::MAX_MEAN));
            #[cfg(test)]
            {
                self.hits.fields[0] = Some(_bias.id);
                self.hits.fields[3] = Some(_mean.id);
            }
        });
        ui.horizontal_wrapped(|ui| {
            for ((label, _j), radius) in
                [(tr("Particle radius A (per 1024 reference)"), 1), (tr("Particle radius B (per 1024 reference)"), 2)]
                    .into_iter()
                    .zip(&mut self.draft.radii)
            {
                ui.label(label);
                let _r = ui.add(egui::DragValue::new(radius).range(0..=lab::MAX_RADIUS));
                #[cfg(test)]
                {
                    self.hits.fields[_j] = Some(_r.id);
                }
            }
        });
        ui.small(tr("The reference energy is the signed buoyant gravitational energy across the common accessible center height for a reference-radius sphere, divided by thermal energy. Positive means bottom-biased, negative top-biased. The actual sphere bias scales with radius cubed. Common height is 512 reference radii; the radius range is 1/4–2, reference bias −4–4, mean particle volume 1–5000 ppm. These are virtual dimensionless inputs, not measured pigment or actual length, gravity or temperature."));
        ui.small(tr("Admission is intentionally conservative: mean ppm × (1 + absolute sphere bias) must not exceed 5000 ppm for either population. This bounds the calculated local peak but cannot guarantee actual absence of colloidal interactions. Same mean particle volume does not mean the same particle count at different radii."));
        ui.horizontal_wrapped(|ui| {
            if ui.button(tr("Illustrative equilibrium example")).clicked() {
                self.draft = Input::default();
            }
            if ui.button(tr("Reverse buoyancy sign")).clicked() {
                self.draft.reference_bias = -self.draft.reference_bias;
            }
            if ui.button(tr("Zero buoyancy control")).clicked() {
                self.draft.reference_bias = 0;
            }
            let run = ui.button(tr("Evaluate equilibrium comparison"));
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
                Error::Bias => tr("Virtual signed reference energy outside declared range"),
                Error::Radius => tr("Virtual sphere radius outside declared range"),
                Error::Mean => tr("Mean particle-volume fraction outside declared positive range"),
                Error::Dilution => tr("Conservative local dilution bound exceeds 5000 ppm for at least one population"),
                Error::Ledger => tr("Virtual finite-column normalization check failed"),
            };
            ui.colored_label(ui.visuals().warn_fg_color, format!("{}: {why}", tr("Evaluated equilibrium unchanged")));
        }
        let Some(c) = &self.evaluated else { return };
        if self.draft != c.input {
            ui.small(tr("Draft changed; profiles, integrated slabs and Copy retain the last admitted population conditions until Evaluate succeeds."));
        }
        ui.separator();
        ui.strong(tr("Evaluated source conditions (frozen)"));
        ui.monospace(format!(
            "{} {}/1024 · {} {} / {} (Q10) · {} {} · {} {}",
            tr("Signed reference bias"),
            c.input.reference_bias,
            tr("Radii A / B"),
            c.input.radii[0],
            c.input.radii[1],
            tr("Mean ppm"),
            c.input.mean_ppm,
            tr("Height / reference radius"),
            lab::HEIGHT_OVER_REFERENCE_RADIUS
        ));
        ui.small(tr("Both curves show local ideal particle-volume fraction on one linear concentration scale, with the bottom at the lower edge of the plot and the top at the upper edge. Vertical reference line is the shared mean. Each curve contains 65 analytic samples. A thin visible tail is not a prediction of a pigment deposit."));
        concentration_diagram(ui, c);
        for ((name, r), color) in [tr("Population A"), tr("Population B")].into_iter().zip(&c.rows).zip(COLORS) {
            ui.separator();
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(vec2(17., 7.), Sense::hover());
                ui.painter().rect_filled(rect, 1., color);
                ui.strong(name);
            });
            ratio(ui, tr("Signed sphere buoyant energy / thermal energy"), r.bias);
            ratio(ui, tr("Conservative upper bound (local ppm)"), r.peak_bound_ppm);
            number(ui, tr("Calculated peak local ppm"), r.peak_ppm);
            number(ui, tr("Bottom local ppm"), r.samples_ppm[0]);
            number(ui, tr("Top local ppm"), r.samples_ppm[lab::POINTS - 1]);
            number(ui, tr("Particle-volume weighted center height / column height"), r.center_height);
            if let Some(length) = r.gravity_length_over_height {
                number(ui, tr("Gravitational length magnitude / accessible height"), length);
            } else {
                ui.small(tr("Zero buoyancy: gravitational length has no finite value."));
            }
        }
        ui.separator();
        ui.strong(tr("Integrated particle volume in eight equal-height slabs"));
        ui.small(tr("Rows go from top to bottom; each bar represents the exact model integral over that slab, divided by that population's total particle volume. Shared horizontal scale 0–1. Point concentrations are not substituted for integrated amounts."));
        slab_diagram(ui, c);
        if c.input.reference_bias == 0 {
            ui.small(tr("Zero bias: both populations are uniform; each slab contains exactly one eighth and the center of particle volume is at half height."));
        } else if c.input.radii[0] == c.input.radii[1] {
            ui.small(tr("Equal radii with the same virtual material and column give identical profiles."));
        } else {
            ui.small(tr("Greater radius at the same buoyant density magnifies the energy bias by the cube of the radius ratio. Reversing the sign reflects each concentration profile and its integrated slabs without changing its peak or total volume."));
        }
        ui.small(tr("The integrated fractions of each independent population sum to one within floating numerical roundoff, with no final-slab renormalization or hidden deposit. Total particle stock is retained in the accessible center column. No inter-particle forces or physical wall/meniscus deposition are considered."));
        let copy = ui.button(tr("Copy evaluated equilibrium profiles (TSV)"));
        #[cfg(test)]
        {
            self.hits.copy = Some(copy.rect);
        }
        if copy.clicked()
            && let Some(receipt) = self.receipt()
        {
            ui.ctx().copy_text(receipt);
        }
        ui.small(tr("Ideal, noninteracting, uniform-temperature, dilute spherical populations at equilibrium only; the two populations are not mixed with one another. No actual sedimentation time, viscosity, agglomeration, size distribution, wall exclusion layer, surface adsorption, changing solvent, drying, granulation, colour or painting operation is inferred."));
        ui.hyperlink_to(
            tr("Royall et al. · measured colloid profiles and ideal barometric limit"),
            "https://doi.org/10.1088/0953-8984/17/15/005",
        );
        ui.hyperlink_to(
            tr("Spruijt and Biesheuvel · interacting mixtures, sedimentation and creaming"),
            "https://doi.org/10.1088/0953-8984/26/7/075101",
        );
    }
}
fn ratio(ui: &mut Ui, label: &str, r: lab::Ratio) {
    ui.monospace(format!("{label} · {r} ≈ {:.6e}", r.value()));
}
fn number(ui: &mut Ui, label: &str, v: f64) {
    ui.monospace(format!("{label} · {v:.6e}"));
}
fn concentration_diagram(ui: &mut Ui, c: &Comparison) {
    let max = c.rows[0].peak_ppm.max(c.rows[1].peak_ppm);
    let (outer, _) = ui.allocate_exact_size(vec2(ui.available_width().clamp(0., 500.), 220.), Sense::hover());
    let r = outer.shrink(10.);
    if !r.is_positive() {
        return;
    }
    let p = ui.painter().with_clip_rect(outer);
    let x = |v: f64| r.left() + (v / max) as f32 * r.width();
    let reference = ui.visuals().widgets.noninteractive.fg_stroke;
    p.line_segment([r.left_top(), r.left_bottom()], reference);
    p.line_segment([r.left_bottom(), r.right_bottom()], reference);
    let m = x(f64::from(c.input.mean_ppm));
    p.line_segment([pos2(m, r.top()), pos2(m, r.bottom())], Stroke::new(1., ui.visuals().weak_text_color()));
    for (row, color) in c.rows.iter().zip(COLORS) {
        let points = row
            .samples_ppm
            .iter()
            .enumerate()
            .map(|(k, v)| pos2(x(*v), r.bottom() - k as f32 / (lab::POINTS - 1) as f32 * r.height()))
            .collect::<Vec<_>>();
        p.add(Shape::line(points, Stroke::new(2., color)));
    }
    ui.monospace(format!("{} 0 – {:.6e}", tr("Local particle-volume ppm"), max));
}
fn slab_diagram(ui: &mut Ui, c: &Comparison) {
    for band in (0..lab::BANDS).rev() {
        ui.monospace(format!(
            "{} {:.3} – {:.3}",
            tr("Accessible height"),
            band as f64 / lab::BANDS as f64,
            (band + 1) as f64 / lab::BANDS as f64
        ));
        for ((r, color), label) in c
            .rows
            .iter()
            .zip(COLORS)
            .zip([tr("Population A · integrated fraction"), tr("Population B · integrated fraction")])
        {
            let Some(&fraction) = r.fractions.get(band) else { continue };
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width().clamp(0., 500.), 9.), Sense::hover());
            if rect.is_positive() {
                let fill = Rect::from_min_size(rect.min, vec2(rect.width() * fraction as f32, rect.height()));
                ui.painter().rect_filled(rect, 0., ui.visuals().faint_bg_color);
                ui.painter().rect_filled(fill, 0., color);
            }
            number(ui, label, fraction);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_equilibrium_profiles_dilute_refusal_reflection_and_copy() {
        use egui::{
            Event, FullOutput, Modifiers, OutputCommand, PointerButton, Pos2, RawInput,
            accesskit::{Action, ActionData, ActionRequest, TreeId},
        };
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1100., 3000.));
        let mut p = SedimentEquilibriumPanel::default();
        let mut time = 0.;
        let mut frame = |p: &mut SedimentEquilibriumPanel, events| {
            time += 1. / 60.;
            let mut out = ctx
                .run_ui(RawInput { screen_rect: Some(screen), time: Some(time), events, ..Default::default() }, |ui| {
                    p.show(ui)
                });
            out.textures_delta.clear();
            out
        };
        let click =
            |p: &mut SedimentEquilibriumPanel,
             at: Pos2,
             frame: &mut dyn FnMut(&mut SedimentEquilibriumPanel, Vec<Event>) -> FullOutput| {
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
        let set = |p: &mut SedimentEquilibriumPanel,
                   field: usize,
                   value: i32,
                   frame: &mut dyn FnMut(&mut SedimentEquilibriumPanel, Vec<Event>) -> FullOutput| {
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
            |p: &mut SedimentEquilibriumPanel,
             frame: &mut dyn FnMut(&mut SedimentEquilibriumPanel, Vec<Event>) -> FullOutput| {
                let at = p.hits.evaluate.unwrap().center();
                click(p, at, frame)
            };
        let copy = |p: &mut SedimentEquilibriumPanel,
                    frame: &mut dyn FnMut(&mut SedimentEquilibriumPanel, Vec<Event>) -> FullOutput| {
            let at = p.hits.copy.unwrap().center();
            click(p, at, frame)
                .platform_output
                .commands
                .into_iter()
                .find_map(|cmd| match cmd {
                    OutputCommand::CopyText(t) => Some(t),
                    _ => None,
                })
                .expect("actual sediment equilibrium clipboard")
        };
        fn paths(out: &FullOutput) -> Vec<&egui::epaint::PathShape> {
            out.shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    Shape::Path(path) if path.points.len() == lab::POINTS => Some(path),
                    _ => None,
                })
                .collect()
        }
        let start = frame(&mut p, vec![]);
        let lines = paths(&start);
        assert_eq!(lines.len(), 2);
        assert!(lines[0].points[0].x < lines[1].points[0].x);
        assert!(lines[0].points[lab::POINTS - 1].x > lines[1].points[lab::POINTS - 1].x);
        assert!(lines[1].points[0].y > lines[1].points[lab::POINTS - 1].y);
        let initial = p.evidence();
        let receipt = copy(&mut p, &mut frame);
        assert!(receipt.contains("particle_radius_a_b_q1024\t512\t1536\n"));
        assert!(receipt.contains("A\t1/4\t125/1\t") && receipt.contains("B\t27/4\t775/1\t"));
        let b = receipt.lines().find(|l| l.starts_with("B\t27/4\t")).unwrap();
        let peak: f64 = b.split('\t').nth(3).unwrap().parse().unwrap();
        assert_eq!(peak.to_bits(), initial.rows[1].peak_ppm.to_bits());
        assert!((peak - 675.7912702262165).abs() < 1e-9);

        set(&mut p, 3, 1000, &mut frame); // B bound 7750 ppm: refusal
        assert_eq!(copy(&mut p, &mut frame), receipt);
        evaluate(&mut p, &mut frame);
        assert_eq!(p.notice, Some(Error::Dilution));
        assert_eq!(p.evidence(), initial);
        assert_eq!(copy(&mut p, &mut frame), receipt);
        set(&mut p, 3, 100, &mut frame);
        set(&mut p, 0, -2048, &mut frame);
        evaluate(&mut p, &mut frame);
        assert!(p.notice.is_none());
        let mirrored_out = frame(&mut p, vec![]);
        let mirrored = paths(&mirrored_out);
        assert_eq!(mirrored.len(), 2);
        assert!(mirrored[1].points[0].x < mirrored[0].points[0].x);
        assert!(mirrored[1].points[lab::POINTS - 1].x > mirrored[0].points[lab::POINTS - 1].x);
        assert!(copy(&mut p, &mut frame).contains("B\t-27/4\t775/1\t"));
        assert_eq!(p.evidence().rows[1].center_height, 1. - initial.rows[1].center_height);
        for (j, v) in [(0, lab::MAX_BIAS), (1, 1024), (2, 1024), (3, 1000)] {
            set(&mut p, j, v, &mut frame);
        }
        evaluate(&mut p, &mut frame);
        assert!(p.notice.is_none());
        let bound = copy(&mut p, &mut frame);
        assert!(bound.contains("A\t4/1\t5000/1\t"));
        let admitted = p.evidence();
        set(&mut p, 3, 1001, &mut frame);
        evaluate(&mut p, &mut frame);
        assert_eq!(p.notice, Some(Error::Dilution));
        assert_eq!(p.evidence(), admitted);
        assert_eq!(copy(&mut p, &mut frame), bound);
        set(&mut p, 0, 0, &mut frame);
        set(&mut p, 3, 5000, &mut frame);
        evaluate(&mut p, &mut frame);
        assert!(p.notice.is_none());
        let uniform = copy(&mut p, &mut frame);
        assert!(uniform.contains("A\t0/1\t5000/1\t5000\tunbounded\t0.5\t5000\t5000\n"));
        assert_eq!(p.evidence().rows[1].fractions, [0.125; lab::BANDS]);
    }
}
