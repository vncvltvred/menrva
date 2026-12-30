//! Homogeneous flat aligned normal-plane-stress worksheet. The declared
//! virtual moisture change does not simulate uptake or actual paper.
use egui::{Color32, Rect, Sense, Stroke, StrokeKind, Ui, vec2};
use menrva_core::{
    paint_film_lab::hygroelastic::{self as lab, Comparison, Error, Input, Row},
    tr,
};
use std::fmt::Write;

#[cfg(test)]
#[derive(Default)]
struct Hits {
    fields: [Option<egui::Id>; 7],
    evaluate: Option<Rect>,
    copy: Option<Rect>,
}
pub(super) struct HygroelasticPanel {
    draft: Input,
    evaluated: Option<Comparison>,
    notice: Option<Error>,
    #[cfg(test)]
    hits: Hits,
}
impl Default for HygroelasticPanel {
    fn default() -> Self {
        let draft = Input::default();
        let evaluated = lab::compare(draft);
        let notice = evaluated.as_ref().err().copied();
        Self {
            draft,
            evaluated: evaluated.ok(),
            notice,
            #[cfg(test)]
            hits: Hits::default(),
        }
    }
}
impl HygroelasticPanel {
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
        let c = self.evaluated?;
        let i = c.input;
        let mut out = String::new();
        writeln!(&mut out, "menrva_virtual_hygroelastic_normal_trial_v1").ok()?;
        writeln!(&mut out, "scope\tflat_aligned_normal_plane_stress_no_buckling_or_transport").ok()?;
        writeln!(&mut out, "modulus_xy_q1024\t{}\t{}", i.modulus[0], i.modulus[1]).ok()?;
        writeln!(&mut out, "swelling_xy_q1024_per_unit_wet_mass_fraction\t{}\t{}", i.swelling[0], i.swelling[1])
            .ok()?;
        writeln!(&mut out, "poisson_xy_q1024\t{}", i.poisson_xy).ok()?;
        writeln!(&mut out, "wet_mass_moisture_before_after_bp10000\t{}\t{}", i.moisture[0], i.moisture[1]).ok()?;
        writeln!(&mut out, "delta_wet_mass_moisture_bp10000\t{}", c.delta_moisture_bp).ok()?;
        writeln!(&mut out, "reciprocal_poisson_yx\t{}", c.poisson_yx).ok()?;
        writeln!(&mut out, "normal_determinant_margin\t{}", c.normal_determinant_margin).ok()?;
        writeln!(&mut out, "preferred_strain_xy\t{}\t{}", c.preferred[0], c.preferred[1]).ok()?;
        writeln!(&mut out,"restraint\ttotal_x\ttotal_y\telastic_x\telastic_y\tstress_x_normalized\tstress_y_normalized\tenergy_density_normalized").ok()?;
        for (name, r) in ["free", "x_fixed", "y_fixed", "both_fixed"].into_iter().zip(c.rows) {
            writeln!(
                &mut out,
                "{name}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                r.total_strain[0],
                r.total_strain[1],
                r.elastic_strain[0],
                r.elastic_strain[1],
                r.stress[0],
                r.stress[1],
                r.energy_density
            )
            .ok()?;
        }
        Some(out)
    }
    pub(super) fn show(&mut self, ui: &mut Ui) {
        ui.strong(tr("Anisotropic moisture strain · four flat restraints"));
        ui.small(tr("Compare an assumed homogeneous, reversible local paper patch along its declared orthogonal material axes. Uniform prescribed moisture change induces preferred strain. Material properties remain constant. This is a normal plane-stress thought experiment, not an uptake, curl or actual paper model."));
        ui.small(tr("For absorption under fixed length, the calculated compression is a flat in-plane trial stress only. Real paper can buckle, crease, slip, relax or deform irreversibly. This worksheet cannot assess flat stability or the effect of forcing an artwork flat."));
        ui.separator();
        ui.strong(tr("Declared local virtual coefficients (draft)"));
        ui.horizontal_wrapped(|ui| {
            for ((_j, label), value) in (0..)
                .zip([tr("X modulus (per 1024 reference)"), tr("Y modulus (per 1024 reference)")])
                .zip(&mut self.draft.modulus)
            {
                ui.label(label);
                let _value = ui.add(egui::DragValue::new(value).range(0..=lab::MAX_MODULUS));
                #[cfg(test)]
                {
                    self.hits.fields[_j] = Some(_value.id);
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            for ((_j, label), value) in (0..)
                .zip([tr("X expansion coefficient (per 1024)"), tr("Y expansion coefficient (per 1024)")])
                .zip(&mut self.draft.swelling)
            {
                ui.label(label);
                let _value = ui.add(egui::DragValue::new(value).range(0..=lab::Q));
                #[cfg(test)]
                {
                    self.hits.fields[2 + _j] = Some(_value.id);
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Poisson XY (per 1024)"));
            let _poisson = ui.add(egui::DragValue::new(&mut self.draft.poisson_xy).range(0..=lab::Q));
            #[cfg(test)]
            {
                self.hits.fields[4] = Some(_poisson.id);
            }
        });
        ui.small(tr("XY is the Y-direction elastic contraction per X extension in X-only tension. YX is derived by reciprocal elastic compliance, not independently fitted. This worksheet excludes shear, off-axis loading and negative authored Poisson ratios."));
        ui.horizontal_wrapped(|ui| {
            for ((_j, label), value) in (0..)
                .zip([
                    tr("Initial wet-mass water fraction (basis points)"),
                    tr("Final wet-mass water fraction (basis points)"),
                ])
                .zip(&mut self.draft.moisture)
            {
                ui.label(label);
                let _value = ui.add(egui::DragValue::new(value).range(0..=lab::MAX_MOISTURE));
                #[cfg(test)]
                {
                    self.hits.fields[5 + _j] = Some(_value.id);
                }
            }
        });
        ui.small(tr("Moisture means water mass divided by total wet mass, NOT relative humidity or water/dry-mass ratio. Both values are admitted within 0–25%; local change at most five percentage points. Expansion coefficients are per unit moisture fraction. The virtual bounds do not establish a real reversible interval."));
        ui.horizontal_wrapped(|ui| {
            if ui.button(tr("Illustrative moisture example")).clicked() {
                self.draft = Input::default();
            }
            if ui.button(tr("Reverse declared moisture change")).clicked() {
                self.draft.moisture.swap(0, 1);
            }
            let evaluate = ui.button(tr("Evaluate four virtual restraints"));
            #[cfg(test)]
            {
                self.hits.evaluate = Some(evaluate.rect);
            }
            if evaluate.clicked() {
                self.evaluate();
            }
        });
        if let Some(e) = self.notice {
            let why = match e {
                Error::Modulus => tr("Both virtual Young moduli must be within 1/16–64"),
                Error::Coefficient => tr("Authored swelling and Poisson coefficients must be in 0..1"),
                Error::Moisture => tr("Wet-mass moisture fractions outside 0–25 percent"),
                Error::Interval => tr("Declared local moisture change exceeds five percentage points"),
                Error::ReciprocityMargin => {
                    tr("Reciprocal normal compliance is outside the positive determinant margin")
                }
                Error::SmallStrain => tr("At least one restraint trial exceeds the five percent small-strain limit"),
                Error::Numerical => tr("Virtual hygroelastic constitutive check failed"),
            };
            ui.colored_label(
                ui.visuals().warn_fg_color,
                format!("{}: {why}", tr("Evaluated restraint comparison unchanged")),
            );
        }
        let Some(c) = self.evaluated else { return };
        if self.draft != c.input {
            ui.small(tr("Draft changed; the diagrams and Copy retain the last admitted coefficients and moisture endpoints until Evaluate succeeds."));
        }
        ui.small(tr("All source values must meet the domain gates, even at zero moisture change. Reciprocal normal determinant margin must be at least 1/16. Preferred, total and elastic normal strains are limited to five percent across all four trials, including the Poisson-coupled free axis."));
        ui.separator();
        ui.strong(tr("Evaluated virtual conditions (frozen)"));
        let i = c.input;
        ui.monospace(format!("{} {}/1024 · {} {}/1024", tr("X modulus"), i.modulus[0], tr("Y modulus"), i.modulus[1]));
        ui.monospace(format!(
            "{} {}/1024 · {} {}/1024",
            tr("X expansion"),
            i.swelling[0],
            tr("Y expansion"),
            i.swelling[1]
        ));
        ui.monospace(format!(
            "{} {}/1024 · {} {}",
            tr("Poisson XY"),
            i.poisson_xy,
            tr("Reciprocal YX"),
            num(c.poisson_yx)
        ));
        ui.monospace(format!("{} {}", tr("Normal determinant margin"), num(c.normal_determinant_margin)));
        ui.monospace(format!(
            "{} {}/10000 → {}/10000 · {} {}/10000",
            tr("Wet-mass water fraction"),
            i.moisture[0],
            i.moisture[1],
            tr("Signed difference"),
            c.delta_moisture_bp
        ));
        pair(ui, tr("Preferred free strain (X, Y)"), c.preferred);
        ui.small(tr("Total strain is geometry; elastic strain is the offset from the preferred strain. Each diagram shows an equal unit-reference square with signed total strains magnified ×4, not real paper dimensions. X is horizontal, Y vertical. Normalized stress and energy use a virtual reference modulus, no actual units or strength."));
        for (name, r) in [
            tr("Both axes free"),
            tr("X length fixed; Y stress-free"),
            tr("Y length fixed; X stress-free"),
            tr("Both lengths fixed"),
        ]
        .into_iter()
        .zip(c.rows)
        {
            ui.separator();
            ui.strong(name);
            diagram(ui, r);
            pair(ui, tr("Total strain (X, Y)"), r.total_strain);
            pair(ui, tr("Elastic strain (X, Y)"), r.elastic_strain);
            pair(ui, tr("Normalized stress (X, Y)"), r.stress);
            ui.monospace(format!("{} {}", tr("Normalized elastic energy density"), num(r.energy_density)));
            if r.stress.iter().any(|&x| x < 0.) {
                ui.small(tr(
                    "Compression present in the assumed flat trial. Buckling or real failure is not assessed.",
                ));
            }
        }
        let copy = ui.button(tr("Copy evaluated anisotropic restraint comparison (TSV)"));
        #[cfg(test)]
        {
            self.hits.copy = Some(copy.rect);
        }
        if copy.clicked()
            && let Some(receipt) = self.receipt()
        {
            ui.ctx().copy_text(receipt);
        }
        ui.small(tr("Positive stress means tension and negative compression. Free axes have zero modeled stress, fixed axes zero total strain. The elastic energy belongs to this homogeneous normal membrane block; it does not account for hidden fibre-level stress, external work history, chemical changes or dissipated energy."));
        ui.hyperlink_to(
            tr("Bosco et al. · hygroelastic compliance and drying-restraint research"),
            "https://pure.tue.nl/ws/portalfiles/portal/75405902/BoscoPeerlingsGeers.pdf",
        );
    }
}
fn num(v: f64) -> String {
    if v != 0. && v.abs() < 0.0001 { format!("{v:.6e}") } else { format!("{v:.6}") }
}
fn pair(ui: &mut Ui, label: &str, v: [f64; 2]) {
    ui.monospace(format!("{label} · {} / {}", num(v[0]), num(v[1])));
}
fn diagram(ui: &mut Ui, r: Row) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width().clamp(0., 232.), 92.), Sense::hover());
    let base = (rect.width().min(rect.height()) - 12.).max(0.) / 1.2;
    if base <= 0. {
        return;
    }
    let center = rect.center();
    let original = Rect::from_center_size(center, vec2(base, base));
    let after = Rect::from_center_size(
        center,
        vec2(base * (1. + 4. * r.total_strain[0] as f32), base * (1. + 4. * r.total_strain[1] as f32)),
    );
    let p = ui.painter().with_clip_rect(rect);
    p.rect_filled(after, 0., Color32::from_rgb(76, 135, 143));
    p.rect_stroke(after, 0., Stroke::new(1., Color32::from_rgb(191, 218, 221)), StrokeKind::Inside);
    p.rect_stroke(original, 0., ui.visuals().widgets.noninteractive.fg_stroke, StrokeKind::Inside);
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_hygroelastic_restraint_refusal_derived_free_axis_reversal_and_copy() {
        use egui::{
            Event, FullOutput, Modifiers, OutputCommand, PointerButton, Pos2, RawInput,
            accesskit::{Action, ActionData, ActionRequest, TreeId},
        };
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1100., 2000.));
        let mut p = HygroelasticPanel::default();
        let mut time = 0.;
        let mut frame = |p: &mut HygroelasticPanel, events| {
            time += 1. / 60.;
            let mut o = ctx
                .run_ui(RawInput { screen_rect: Some(screen), time: Some(time), events, ..Default::default() }, |ui| {
                    p.show(ui)
                });
            o.textures_delta.clear();
            o
        };
        let click = |p: &mut HygroelasticPanel,
                     at: Pos2,
                     frame: &mut dyn FnMut(&mut HygroelasticPanel, Vec<Event>) -> FullOutput| {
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
        let set = |p: &mut HygroelasticPanel,
                   field: usize,
                   value: u32,
                   frame: &mut dyn FnMut(&mut HygroelasticPanel, Vec<Event>) -> FullOutput| {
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
            |p: &mut HygroelasticPanel, frame: &mut dyn FnMut(&mut HygroelasticPanel, Vec<Event>) -> FullOutput| {
                let at = p.hits.evaluate.unwrap().center();
                click(p, at, frame)
            };
        let copy = |p: &mut HygroelasticPanel,
                    frame: &mut dyn FnMut(&mut HygroelasticPanel, Vec<Event>) -> FullOutput| {
            let at = p.hits.copy.unwrap().center();
            click(p, at, frame)
                .platform_output
                .commands
                .into_iter()
                .find_map(|cmd| match cmd {
                    OutputCommand::CopyText(t) => Some(t),
                    _ => None,
                })
                .expect("actual hygroelastic clipboard")
        };
        let _ = frame(&mut p, vec![]);
        let old = p.evidence();
        let original = copy(&mut p, &mut frame);
        assert!(original.contains("wet_mass_moisture_before_after_bp10000\t500\t700\n"));
        assert!(original.contains("reciprocal_poisson_yx\t0.125\n"));
        let line = original.lines().find(|l| l.starts_with("x_fixed\t")).unwrap();
        let values: Vec<_> = line.split('\t').skip(1).map(|v| v.parse::<f64>().unwrap()).collect();
        assert_eq!((values[0], values[5]), (0., 0.));
        assert!((values[1] - 0.01125).abs() < 1e-14 && (values[4] + 0.04).abs() < 1e-14);
        set(&mut p, 0, lab::Q, &mut frame);
        set(&mut p, 1, lab::MAX_MODULUS, &mut frame);
        assert_eq!(copy(&mut p, &mut frame), original);
        evaluate(&mut p, &mut frame);
        assert_eq!(p.notice, Some(Error::ReciprocityMargin));
        assert_eq!(p.evidence(), old);
        assert_eq!(copy(&mut p, &mut frame), original);
        for (j, v) in [(0, 8 * lab::Q), (1, 4 * lab::Q), (5, 700), (6, 500)] {
            set(&mut p, j, v, &mut frame);
        }
        evaluate(&mut p, &mut frame);
        assert_eq!(p.evidence().delta_moisture_bp, -200);
        assert_eq!(p.evidence().rows[3].stress, old.rows[3].stress.map(|v| -v));
        assert_eq!(p.evidence().rows[3].energy_density, old.rows[3].energy_density);
        let reversed = copy(&mut p, &mut frame);
        assert!(reversed.contains("delta_wet_mass_moisture_bp10000\t-200\n"));
        let reversed_state = p.evidence();
        for (j, v) in
            [(0, lab::Q), (1, lab::Q), (2, lab::Q / 2), (3, 3 * lab::Q / 4 + 1), (4, lab::Q / 2), (5, 0), (6, 500)]
        {
            set(&mut p, j, v, &mut frame);
        }
        evaluate(&mut p, &mut frame);
        assert_eq!(p.notice, Some(Error::SmallStrain));
        assert_eq!(p.evidence(), reversed_state);
        assert_eq!(copy(&mut p, &mut frame), reversed);
        set(&mut p, 3, 3 * lab::Q / 4, &mut frame);
        evaluate(&mut p, &mut frame);
        assert!(p.notice.is_none());
        assert!((p.evidence().rows[1].total_strain[1] - 0.05).abs() < 1e-14);
        set(&mut p, 6, 0, &mut frame);
        evaluate(&mut p, &mut frame);
        assert!(
            p.evidence()
                .rows
                .iter()
                .all(|r| r.total_strain == [0.; 2] && r.stress == [0.; 2] && r.energy_density == 0.)
        );
        assert!(copy(&mut p, &mut frame).contains("both_fixed\t0\t0\t0\t0\t0\t0\t0\n"));
    }
}
