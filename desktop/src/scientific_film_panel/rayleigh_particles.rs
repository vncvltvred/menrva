//! Detached spectral Rayleigh sphere scattering and equal-volume comparison.
use egui::{Color32, Rect, Sense, Shape, Stroke, Ui, pos2, vec2};
use menrva_core::{
    paint_film_lab::rayleigh_particles::{self as lab, Band, Comparison, Error, Input},
    tr,
};
use std::fmt::Write;

const COLORS: [Color32; 2] = [Color32::from_rgb(93, 166, 174), Color32::from_rgb(210, 144, 90)];
#[cfg(test)]
#[derive(Default)]
struct Hits {
    fields: [Option<egui::Id>; 5],
    inspect_slider: Option<egui::Id>,
    inspect_label: Option<egui::Id>,
    inspect_buttons: [Option<Rect>; 3],
    evaluate: Option<Rect>,
    copy: Option<Rect>,
}
pub(super) struct RayleighParticlesPanel {
    draft: Input,
    evaluated: Option<Comparison>,
    inspect: usize,
    notice: Option<Error>,
    #[cfg(test)]
    hits: Hits,
}
impl Default for RayleighParticlesPanel {
    fn default() -> Self {
        let draft = Input::default();
        let evaluated = lab::compare(draft);
        Self {
            draft,
            notice: evaluated.as_ref().err().copied(),
            evaluated: evaluated.ok(),
            inspect: 34,
            #[cfg(test)]
            hits: Hits::default(),
        }
    }
}
fn use_ratio(v: Option<lab::Ratio>) -> String {
    v.map_or_else(|| "n/a".into(), |r| r.to_string())
}
impl RayleighParticlesPanel {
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
        writeln!(&mut s, "menrva_virtual_rayleigh_spheres_independent_spectral_scattering_v1").ok()?;
        writeln!(
            &mut s,
            "scope\tlossless_nonmagnetic_nondispersive_isolated_spheres_rayleigh_leading_order_not_pigment_appearance"
        )
        .ok()?;
        writeln!(&mut s, "radius_a_b_nm_q1024\t{}\t{}", i.radii[0], i.radii[1]).ok()?;
        writeln!(&mut s, "absolute_medium_particle_indices_q1024\t{}\t{}", i.medium, i.particle).ok()?;
        writeln!(&mut s, "common_particle_volume_ppm\t{}", i.volume_ppm).ok()?;
        writeln!(&mut s, "signed_polarizability_factor_ratio\t{}", c.contrast).ok()?;
        writeln!(&mut s,"cross_section_b_over_a\t{}\nbulk_b_over_a\t{}\nnumber_density_b_over_a\t{}\nper_sphere_380_over_780_nm\t{}",use_ratio(c.cross_section_ratio),use_ratio(c.bulk_ratio),use_ratio(c.number_ratio),use_ratio(c.short_long_ratio)).ok()?;
        writeln!(&mut s, "inspected_vacuum_wavelength_nm\t{}", lab::wavelength(self.inspect)).ok()?;
        writeln!(
            &mut s,
            "population\tshortest_external_x\tshortest_internal_x\tconservative_upper_size_ratio\tnumber_density_per_m3"
        )
        .ok()?;
        for (name, r) in ["A", "B"].into_iter().zip(&c.rows) {
            writeln!(
                &mut s,
                "{}\t{}\t{}\t{}\t{}",
                name, r.shortest_size[0], r.shortest_size[1], r.size_upper_bound, r.number_density_per_m3
            )
            .ok()?;
        }
        writeln!(&mut s,"population\tvacuum_wavelength_nm\tscattering_efficiency\tsingle_sphere_cross_section_nm2\tindependent_bulk_scattering_per_m").ok()?;
        for (name, r) in ["A", "B"].into_iter().zip(&c.rows) {
            for (k, b) in r.bands.iter().enumerate() {
                writeln!(
                    &mut s,
                    "{}\t{}\t{}\t{}\t{}",
                    name,
                    lab::wavelength(k),
                    b.efficiency,
                    b.cross_section_nm2,
                    b.independent_bulk_per_m
                )
                .ok()?;
            }
        }
        Some(s)
    }
    pub(super) fn show(&mut self, ui: &mut Ui) {
        ui.strong(tr("Rayleigh limit · particle size and optical scattering"));
        ui.small(tr("Two independent very dilute populations of hypothetical homogeneous lossless dielectric nanospheres have the same particle material, surrounding medium and particle-volume fraction. Rayleigh's leading electric-dipole approximation distinguishes scattering per sphere from the independent-sphere bulk coefficient at a fixed amount of particle volume. These spectra do not predict reflectance, rendered paint colour or hiding power."));
        ui.separator();
        ui.strong(tr("Declared virtual conditions (draft)"));
        ui.horizontal_wrapped(|ui| {
            for ((label, _j), radius) in
                [(tr("Sphere radius A (nanometers, per 1024)"), 0), (tr("Sphere radius B (nanometers, per 1024)"), 1)]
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
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Surrounding medium index (per 1024)"));
            let _nm = ui.add(egui::DragValue::new(&mut self.draft.medium).range(0..=lab::MAX_INDEX));
            ui.label(tr("Sphere material index (per 1024)"));
            let _np = ui.add(egui::DragValue::new(&mut self.draft.particle).range(0..=lab::MAX_INDEX));
            #[cfg(test)]
            {
                self.hits.fields[2] = Some(_nm.id);
                self.hits.fields[3] = Some(_np.id);
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Common particle-volume fraction (ppm)"));
            let _v = ui.add(egui::DragValue::new(&mut self.draft.volume_ppm).range(0..=lab::MAX_VOLUME_PPM));
            #[cfg(test)]
            {
                self.hits.fields[4] = Some(_v.id);
            }
        });
        ui.small(tr("Both absolute refractive indices are real, positive and fixed across all wavelengths (1–2); no dispersive or absorbing pigment is assumed. The draft radius range is 1–16 nm, but the conservative short-wavelength gate further refuses either external or internal size parameter above one tenth. This excludes most ordinary pigment-sized particles. The selected wavelengths are vacuum wavelengths, 380–780 nm at 5 nm intervals. The common volume range is 0–1000 ppm."));
        ui.small(tr("Exact rational admission uses the upper bound 22/7 for pi at 380 nm. This is deliberately more restrictive than a long-wavelength approximation alone; it does not establish an error guarantee for actual particles or certify the independent-scattering assumption."));
        ui.horizontal_wrapped(|ui| {
            if ui.button(tr("Illustrative Rayleigh example")).clicked() {
                self.draft = Input::default();
            }
            if ui.button(tr("Exchange sphere radii")).clicked() {
                self.draft.radii.swap(0, 1);
            }
            if ui.button(tr("Index matched control")).clicked() {
                self.draft.particle = self.draft.medium;
            }
            let run = ui.button(tr("Evaluate Rayleigh comparison"));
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
                Error::Radius => tr("Sphere radius outside declared range"),
                Error::Index => tr("Absolute refractive index outside declared range"),
                Error::Volume => tr("Particle-volume fraction outside declared range"),
                Error::RayleighDomain => {
                    tr("At least one sphere exceeds the conservative Rayleigh limit at the shortest wavelength")
                }
                Error::Ledger => tr("Independent-sphere scattering arithmetic check failed"),
            };
            ui.colored_label(
                ui.visuals().warn_fg_color,
                format!("{}: {why}", tr("Evaluated Rayleigh comparison unchanged")),
            );
        }
        let Some(c) = &self.evaluated else { return };
        if self.draft != c.input {
            ui.small(tr("Draft changed; curves, numeric inspection and Copy retain the last admitted population parameters until Evaluate succeeds."));
        }
        ui.separator();
        ui.strong(tr("Evaluated source conditions (frozen)"));
        ui.monospace(format!(
            "{} {} / {} (Q10) · {} {} / {} (Q10) · {} {}",
            tr("Radii A / B (nm)"),
            c.input.radii[0],
            c.input.radii[1],
            tr("Medium / sphere index"),
            c.input.medium,
            c.input.particle,
            tr("Particle volume ppm"),
            c.input.volume_ppm
        ));
        ratio(ui, tr("Signed dielectric polarizability factor"), Some(c.contrast));
        ratio(ui, tr("B / A per-sphere cross section at the same wavelength"), c.cross_section_ratio);
        ratio(ui, tr("B / A independent bulk coefficient at equal volume fraction"), c.bulk_ratio);
        ratio(ui, tr("B / A particle number density at equal volume fraction"), c.number_ratio);
        ratio(ui, tr("Per-sphere cross section 380 / 780 nm"), c.short_long_ratio);
        ui.small(tr("At nonzero contrast, per-sphere cross section scales with radius to the sixth power and inverse vacuum wavelength to the fourth power. With the same positive amount of particle volume, number density scales as inverse radius cubed, so the independent bulk coefficient scales as radius cubed. Ratios where both quantities are zero are undefined, not one."));
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            for (_j, i, label) in [(0, 0, "380"), (1, 34, "550"), (2, 80, "780")] {
                let button = ui.button(label);
                #[cfg(test)]
                {
                    self.hits.inspect_buttons[_j] = Some(button.rect);
                }
                if button.clicked() {
                    self.inspect = i;
                }
            }
            // Presets settle before the native slider paints and announces its value.
            let slider = ui.add(egui::Slider::new(&mut self.inspect, 0..=lab::BANDS - 1).show_value(false));
            // The live readout is placed after the mutating controls in
            // this same native row. Its label, both plot markers, selected
            // numbers and the receipt all see one index on the input frame.
            let label =
                ui.label(format!("{} {} nm", tr("Inspect admitted vacuum wavelength"), lab::wavelength(self.inspect)));
            #[cfg(test)]
            {
                self.hits.inspect_slider = Some(slider.id);
                self.hits.inspect_label = Some(label.id);
            }
            let _ = slider.labelled_by(label.id);
        });
        ui.small(tr("A/B curves share a linear scale within each quantity; the same wavelength marker appears in both plots. The vertical axis in the first graph is total scattering cross section per sphere, not a fraction of emitted light. The second is the independently summed scattering coefficient per metre, not a Kubelka–Munk coefficient or layer transmission."));
        spectrum_plot(ui, c, self.inspect, tr("Single-sphere scattering cross section (nm²)"), |b| {
            b.cross_section_nm2
        });
        spectrum_plot(ui, c, self.inspect, tr("Independent bulk scattering coefficient (m⁻¹)"), |b| {
            b.independent_bulk_per_m
        });
        for ((name, r), color) in [tr("Population A"), tr("Population B")].into_iter().zip(&c.rows).zip(COLORS) {
            let Some(&b) = r.bands.get(self.inspect) else { continue };
            ui.separator();
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(vec2(17., 7.), Sense::hover());
                ui.painter().rect_filled(rect, 1., color);
                ui.strong(name);
            });
            number(ui, tr("Shortest-wavelength external size parameter"), r.shortest_size[0]);
            number(ui, tr("Shortest-wavelength internal size parameter"), r.shortest_size[1]);
            ratio(ui, tr("Conservative common size-parameter upper bound"), Some(r.size_upper_bound));
            number(ui, tr("Particle count density (m⁻³)"), r.number_density_per_m3);
            number(ui, tr("Scattering efficiency: optical / geometric cross section"), b.efficiency);
            number(ui, tr("Selected per-sphere scattering cross section (nm²)"), b.cross_section_nm2);
            number(ui, tr("Selected independent bulk scattering coefficient (m⁻¹)"), b.independent_bulk_per_m);
        }
        if c.input.medium == c.input.particle {
            ui.small(tr("Exact real-index match in this lossless homogeneous model: the dielectric contrast and all scattering quantities are zero. Nonzero particle count, if present, is retained."));
        } else if c.input.volume_ppm == 0 {
            ui.small(tr("Zero particle concentration: a hypothetical single sphere still has its cross section but number density and independent bulk scattering are exactly zero."));
        } else if c.input.radii[0] == c.input.radii[1] {
            ui.small(tr("Identical declared sphere radius and indices give identical spectra."));
        }
        let copy = ui.button(tr("Copy evaluated Rayleigh spectra (TSV)"));
        #[cfg(test)]
        {
            self.hits.copy = Some(copy.rect);
        }
        if copy.clicked()
            && let Some(receipt) = self.receipt()
        {
            ui.ctx().copy_text(receipt);
        }
        ui.small(tr("No actual pigment refractive index, particle size, material absorption, dispersive index, anisotropy, aggregation, particle correlations, multiple scattering, path depth, detector geometry, perceived hue, layer reflectance or colour recipe is inferred. At very small radii a bulk dielectric index may not be appropriate for actual materials. This detached leading-order model is not a Mie solver or a painting operation."));
        ui.hyperlink_to(
            tr("Su et al. · Rayleigh sphere scattering cross section in a medium"),
            "https://doi.org/10.1038/s41598-020-80470-3",
        );
        ui.hyperlink_to(
            tr("Cox, DeWeerd and Linden · dielectric-particle scattering measurements"),
            "https://doi.org/10.1119/1.1466815",
        );
        ui.hyperlink_to(
            tr("Labidi et al. · limits of small-particle scattering approximations"),
            "https://doi.org/10.1016/j.optcom.2025.131515",
        );
    }
}
fn ratio(ui: &mut Ui, label: &str, r: Option<lab::Ratio>) {
    if let Some(r) = r {
        ui.monospace(format!("{label} · {r} ≈ {:.6e}", r.value()));
    } else {
        ui.monospace(format!("{label} · {}", tr("Undefined (zero / zero)")));
    }
}
fn number(ui: &mut Ui, label: &str, value: f64) {
    ui.monospace(format!("{label} · {value:.6e}"));
}
#[cfg(test)]
std::thread_local! {
    // Temporary vector constructions, path-point transformations and all
    // point transformations (including the marker) in actual paint.
    static RAYLEIGH_PLOT_WORK: std::cell::Cell<[usize; 3]> = const { std::cell::Cell::new([0; 3]) };
}

fn spectrum_plot(ui: &mut Ui, c: &Comparison, inspect: usize, label: &str, quantity: impl Fn(Band) -> f64) {
    spectrum_plot_with_visibility(ui, c, inspect, label, quantity, Ui::is_rect_visible);
}

fn spectrum_plot_with_visibility(
    ui: &mut Ui,
    c: &Comparison,
    inspect: usize,
    label: &str,
    quantity: impl Fn(Band) -> f64,
    visible: impl FnOnce(&Ui, Rect) -> bool,
) {
    ui.strong(label);
    let max = quantity(c.rows[0].bands[0]).max(quantity(c.rows[1].bands[0]));
    let scale = if max > 0. { max } else { 1. };
    let (outer, _) = ui.allocate_exact_size(vec2(ui.available_width().clamp(0., 600.), 132.), Sense::hover());
    let r = outer.shrink(8.);
    if !r.is_positive() {
        return;
    }
    // Retain the allocated graph, surrounding labels and zero-scale
    // explanation even when scrolled wholly out of view. The native
    // painter's exact clip source alone decides whether geometry is useful;
    // any partial visibility follows the same full-resolution path.
    if visible(ui, outer) {
        let p = ui.painter().with_clip_rect(outer);
        let point = |k: usize, v: f64| {
            #[cfg(test)]
            RAYLEIGH_PLOT_WORK.with(|work| {
                let mut counts = work.get();
                counts[2] += 1;
                work.set(counts);
            });
            pos2(
                r.left() + k as f32 / (lab::BANDS - 1) as f32 * r.width(),
                r.bottom() - (v / scale) as f32 * r.height(),
            )
        };
        let reference = ui.visuals().widgets.noninteractive.fg_stroke;
        p.line_segment([r.left_top(), r.left_bottom()], reference);
        p.line_segment([r.left_bottom(), r.right_bottom()], reference);
        let x = point(inspect, 0.).x;
        p.line_segment([pos2(x, r.top()), pos2(x, r.bottom())], Stroke::new(1., ui.visuals().weak_text_color()));
        for (row, color) in c.rows.iter().zip(COLORS) {
            let Some(&selected) = row.bands.get(inspect) else { continue };
            let points = row.bands.iter().enumerate().map(|(k, b)| point(k, quantity(*b))).collect::<Vec<_>>();
            #[cfg(test)]
            RAYLEIGH_PLOT_WORK.with(|work| {
                let mut counts = work.get();
                counts[0] += 1;
                counts[1] += points.len();
                work.set(counts);
            });
            p.add(Shape::line(points, Stroke::new(2., color)));
            p.circle_filled(point(inspect, quantity(selected)), 3., color);
        }
    }
    ui.monospace(format!("{} 380 – 780 nm · {} 0 – {scale:.6e}", tr("Vacuum wavelength"), tr("Vertical scale")));
    if max == 0. {
        ui.small(tr("Zero scattering in this quantity; unit-height plot scale for legibility."));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_rayleigh_inspect_controls_show_exact_same_frame_readout_markers_values_and_receipt() {
        use egui::{
            Event, FullOutput, Modifiers, OutputCommand, PointerButton, Pos2, RawInput,
            accesskit::{Action, ActionData, ActionRequest, TreeId},
        };
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1100., 2600.));
        let mut p = RayleighParticlesPanel::default();
        let initial = p.evidence();
        let mut time = 0.;
        let mut frame = |p: &mut RayleighParticlesPanel, events: Vec<Event>| {
            time += 1. / 60.;
            let mut out = ctx
                .run_ui(RawInput { screen_rect: Some(screen), time: Some(time), events, ..Default::default() }, |ui| {
                    p.show(ui)
                });
            out.textures_delta.clear();
            out
        };
        let click = |p: &mut RayleighParticlesPanel,
                     at: Pos2,
                     frame: &mut dyn FnMut(&mut RayleighParticlesPanel, Vec<Event>) -> FullOutput| {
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
            frame(p, pointer(true));
            // Inspect the actual release frame, not a subsequent repair.
            frame(p, pointer(false))
        };
        fn has_text(shape: &Shape, expected: &str) -> bool {
            match shape {
                Shape::Text(t) => t.galley.text() == expected,
                Shape::Vec(shapes) => shapes.iter().any(|s| has_text(s, expected)),
                _ => false,
            }
        }
        let verify = |p: &RayleighParticlesPanel, out: &FullOutput, inspect: usize, previous: Option<usize>| {
            assert_eq!(p.inspect, inspect);
            assert_eq!(p.evidence(), initial);
            let contains = |text: &str| out.shapes.iter().any(|s| has_text(&s.shape, text));
            let readout = format!("{} {} nm", tr("Inspect admitted vacuum wavelength"), lab::wavelength(inspect));
            assert!(contains(&readout));
            if let Some(previous) = previous {
                assert!(!contains(&format!(
                    "{} {} nm",
                    tr("Inspect admitted vacuum wavelength"),
                    lab::wavelength(previous)
                )));
            }
            let slider = p.hits.inspect_slider.unwrap().accesskit_id();
            let label = p.hits.inspect_label.unwrap().accesskit_id();
            let access = out.platform_output.accesskit_update.as_ref().unwrap();
            let (_, label_node) = access.nodes.iter().find(|(id, _)| *id == label).unwrap();
            let (_, slider_node) = access.nodes.iter().find(|(id, _)| *id == slider).unwrap();
            assert_eq!(label_node.value(), Some(readout.as_str()));
            assert!(slider_node.labelled_by().contains(&label));
            assert_eq!(slider_node.numeric_value(), Some(inspect as f64));

            let paths: Vec<_> = out
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    Shape::Path(path) if path.points.len() == lab::BANDS => Some(path),
                    _ => None,
                })
                .collect();
            assert_eq!(paths.len(), 4);
            for (i, path) in paths.iter().enumerate() {
                let point = path.points[inspect];
                assert!(out.shapes.iter().any(|s| matches!(&s.shape, Shape::Circle(circle)
                    if circle.center == point && circle.radius == 3. && circle.fill == COLORS[i % 2])));
                assert!(out.shapes.iter().any(|s| matches!(&s.shape, Shape::LineSegment { points, stroke }
                    if points[0].x == point.x && points[1].x == point.x
                        && points[0].y <= point.y && point.y <= points[1].y
                        && *stroke == Stroke::new(1., ctx.global_style().visuals.weak_text_color()))));
            }
            for row in &initial.rows {
                let b = row.bands[inspect];
                for (label, value) in [
                    (tr("Scattering efficiency: optical / geometric cross section"), b.efficiency),
                    (tr("Selected per-sphere scattering cross section (nm²)"), b.cross_section_nm2),
                    (tr("Selected independent bulk scattering coefficient (m⁻¹)"), b.independent_bulk_per_m),
                ] {
                    assert!(contains(&format!("{label} · {value:.6e}")));
                }
            }
            assert!(
                p.receipt()
                    .unwrap()
                    .contains(&format!("inspected_vacuum_wavelength_nm\t{}\n", lab::wavelength(inspect)))
            );
        };
        let start = frame(&mut p, vec![]);
        verify(&p, &start, 34, None);
        let at = p.hits.inspect_buttons[2].unwrap().center();
        let released = click(&mut p, at, &mut frame);
        verify(&p, &released, 80, Some(34));
        // A native accessibility slider mutation is likewise reflected on
        // its own event frame, including the label linked to that slider.
        let slider = p.hits.inspect_slider.unwrap();
        let output = frame(
            &mut p,
            vec![Event::AccessKitActionRequest(ActionRequest {
                action: Action::SetValue,
                target_tree: TreeId::ROOT,
                target_node: slider.accesskit_id(),
                data: Some(ActionData::NumericValue(0.)),
            })],
        );
        verify(&p, &output, 0, Some(80));
        let at = p.hits.inspect_buttons[1].unwrap().center();
        let released = click(&mut p, at, &mut frame);
        verify(&p, &released, 34, Some(0));
        let at = p.hits.copy.unwrap().center();
        let copy = click(&mut p, at, &mut frame);
        assert!(
            copy.platform_output
                .commands
                .iter()
                .any(|c| matches!(c, OutputCommand::CopyText(t) if t == &p.receipt().unwrap()))
        );
    }

    #[test]
    fn native_rayleigh_wholly_clipped_plots_skip_only_geometry_keep_layout_access_and_exact_visible_paths() {
        use egui::{Context, FullOutput, RawInput, epaint::Primitive};
        struct Draw {
            output: FullOutput,
            outer: [Rect; 2],
            extent: Rect,
            work: [usize; 3],
            passes: usize,
        }
        let screen = Rect::from_min_size(pos2(0., 0.), vec2(1000., 800.));
        let make_context = || {
            let ctx = Context::default();
            ctx.enable_accesskit();
            ctx
        };
        let contexts = [make_context(), make_context()];
        let time = std::cell::Cell::new(0.);
        let draw = |c: &Comparison, inspect: usize, clip: Rect, former: bool| {
            if former {
                time.set(time.get() + 1. / 60.);
            }
            let ctx = &contexts[usize::from(!former)];
            let mut outer = [Rect::NOTHING; 2];
            let mut extent = Rect::NOTHING;
            let mut passes = 0;
            RAYLEIGH_PLOT_WORK.with(|work| work.set([0; 3]));
            let mut output = ctx.run_ui(
                RawInput { screen_rect: Some(screen), time: Some(time.get()), ..Default::default() },
                |ui| {
                    passes += 1;
                    ui.shrink_clip_rect(clip);
                    spectrum_plot_with_visibility(
                        ui,
                        c,
                        inspect,
                        tr("Single-sphere scattering cross section (nm²)"),
                        |b| b.cross_section_nm2,
                        |ui, rect| {
                            outer[0] = rect;
                            former || ui.is_rect_visible(rect)
                        },
                    );
                    spectrum_plot_with_visibility(
                        ui,
                        c,
                        inspect,
                        tr("Independent bulk scattering coefficient (m⁻¹)"),
                        |b| b.independent_bulk_per_m,
                        |ui, rect| {
                            outer[1] = rect;
                            former || ui.is_rect_visible(rect)
                        },
                    );
                    extent = ui.min_rect();
                },
            );
            output.textures_delta.clear();
            Draw { output, outer, extent, work: RAYLEIGH_PLOT_WORK.with(std::cell::Cell::get), passes }
        };
        let compare_visible = |a: &Draw, b: &Draw, tessellate: bool| {
            assert_eq!(a.outer, b.outer);
            assert_eq!(a.extent, b.extent);
            assert_eq!(a.output.platform_output.accesskit_update, b.output.platform_output.accesskit_update);
            let visible =
                |out: &FullOutput| out.shapes.iter().filter(|s| s.clip_rect.is_positive()).cloned().collect::<Vec<_>>();
            let former = visible(&a.output);
            let current = visible(&b.output);
            assert_eq!(former, current);
            if tessellate {
                // The former wholly disjoint clip rectangles cannot
                // contribute pixels. Compare exact meshes of the
                // actually drawable shapes (same clip and all vertices).
                let x = contexts[0].tessellate(former, a.output.pixels_per_point);
                let y = contexts[1].tessellate(current, b.output.pixels_per_point);
                assert_eq!(x.len(), y.len());
                for (a, b) in x.iter().zip(&y) {
                    assert_eq!(a.clip_rect, b.clip_rect);
                    let (Primitive::Mesh(a), Primitive::Mesh(b)) = (&a.primitive, &b.primitive) else {
                        panic!("native plots should use ordinary meshes");
                    };
                    assert_eq!(a.texture_id, b.texture_id);
                    assert_eq!(a.vertices, b.vertices);
                    assert_eq!(a.indices, b.indices);
                }
            }
        };
        let normal = lab::compare(Input::default()).unwrap();
        let matched = lab::compare(Input { particle: normal.input.medium, ..normal.input }).unwrap();
        let measure = draw(&normal, 34, screen, true);
        let full = draw(&normal, 34, screen, false);
        compare_visible(&measure, &full, true);
        assert_eq!(
            measure.work,
            [4 * measure.passes, 4 * lab::BANDS * measure.passes, (4 * lab::BANDS + 6) * measure.passes]
        );
        assert_eq!(full.work, measure.work);

        let matched_measure = draw(&matched, 34, screen, true);
        let matched_full = draw(&matched, 34, screen, false);
        compare_visible(&matched_measure, &matched_full, true);
        let hidden =
            Rect::from_min_max(pos2(0., full.outer[1].bottom().max(matched_full.outer[1].bottom()) + 2.), screen.max);
        for (c, measured) in [(&normal, &full), (&matched, &matched_full)] {
            let partial = Rect::from_min_max(
                pos2(0., measured.outer[0].center().y),
                pos2(screen.right(), measured.outer[1].center().y),
            );
            assert!(measured.outer.iter().all(|r| r.intersects(partial) && !r.intersects(hidden)));
            for (clip, visible) in [(screen, true), (partial, true), (hidden, false)] {
                for inspect in [0, 34, 80] {
                    let old = draw(c, inspect, clip, true);
                    let new = draw(c, inspect, clip, false);
                    compare_visible(&old, &new, true);
                    if visible {
                        assert_eq!(old.output.shapes, new.output.shapes);
                        assert_eq!(old.work, new.work);
                    } else {
                        assert_eq!(new.work, [0, 0, 0]);
                        assert!(old.work[0] >= 4 && old.work[1] >= 4 * lab::BANDS);
                        assert_eq!(old.extent, new.extent);
                    }
                }
            }
        }

        // One complete 120-frame paired warm count block. Vary selected
        // endpoint without changing exact evaluated populations.
        let mut totals = [0; 3];
        let mut old_passes = 0;
        for i in 0usize..120 {
            let c = if i.is_multiple_of(2) { &normal } else { &matched };
            let old = draw(c, i % lab::BANDS, hidden, true);
            let new = draw(c, i % lab::BANDS, hidden, false);
            compare_visible(&old, &new, false);
            assert_eq!(new.work, [0, 0, 0]);
            old_passes += old.passes;
            for (sum, amount) in totals.iter_mut().zip(old.work) {
                *sum += amount;
            }
        }
        assert!(old_passes >= 120);
        assert_eq!(totals, [4 * old_passes, 4 * lab::BANDS * old_passes, (4 * lab::BANDS + 6) * old_passes]);

        // Actual panel uses the same native visibility guard, including a
        // refused draft evaluation retaining receipt and source.
        let mut panel = RayleighParticlesPanel::default();
        let receipt = panel.receipt().unwrap();
        panel.draft.radii[1] = lab::MAX_RADIUS;
        panel.evaluate();
        assert_eq!(panel.notice, Some(Error::RayleighDomain));
        assert_eq!(panel.evidence(), normal);
        let ctx = make_context();
        RAYLEIGH_PLOT_WORK.with(|work| work.set([0; 3]));
        let mut out = ctx.run_ui(RawInput { screen_rect: Some(screen), ..Default::default() }, |ui| {
            ui.shrink_clip_rect(Rect::from_min_size(pos2(0., 0.), vec2(screen.width(), 1.)));
            panel.show(ui);
        });
        out.textures_delta.clear();
        assert_eq!(RAYLEIGH_PLOT_WORK.with(std::cell::Cell::get), [0, 0, 0]);
        assert_eq!(panel.receipt().unwrap(), receipt);
        assert!(panel.hits.copy.is_some());
    }

    #[test]
    fn native_rayleigh_spectra_identity_and_conservative_size_refusal() {
        use egui::{
            Event, FullOutput, Modifiers, OutputCommand, PointerButton, Pos2, RawInput,
            accesskit::{Action, ActionData, ActionRequest, TreeId},
        };
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1100., 2600.));
        let mut p = RayleighParticlesPanel::default();
        let mut time = 0.;
        let mut frame = |p: &mut RayleighParticlesPanel, events| {
            time += 1. / 60.;
            let mut out = ctx
                .run_ui(RawInput { screen_rect: Some(screen), time: Some(time), events, ..Default::default() }, |ui| {
                    p.show(ui)
                });
            out.textures_delta.clear();
            out
        };
        let click = |p: &mut RayleighParticlesPanel,
                     at: Pos2,
                     frame: &mut dyn FnMut(&mut RayleighParticlesPanel, Vec<Event>) -> FullOutput| {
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
        let set = |p: &mut RayleighParticlesPanel,
                   field: usize,
                   value: u32,
                   frame: &mut dyn FnMut(&mut RayleighParticlesPanel, Vec<Event>) -> FullOutput| {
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
            |p: &mut RayleighParticlesPanel,
             frame: &mut dyn FnMut(&mut RayleighParticlesPanel, Vec<Event>) -> FullOutput| {
                let at = p.hits.evaluate.unwrap().center();
                click(p, at, frame)
            };
        let copy = |p: &mut RayleighParticlesPanel,
                    frame: &mut dyn FnMut(&mut RayleighParticlesPanel, Vec<Event>) -> FullOutput| {
            let at = p.hits.copy.unwrap().center();
            click(p, at, frame)
                .platform_output
                .commands
                .into_iter()
                .find_map(|cmd| match cmd {
                    OutputCommand::CopyText(t) => Some(t),
                    _ => None,
                })
                .expect("actual Rayleigh comparison clipboard")
        };
        fn paths(out: &FullOutput) -> Vec<&egui::epaint::PathShape> {
            out.shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    Shape::Path(path) if path.points.len() == lab::BANDS => Some(path),
                    _ => None,
                })
                .collect()
        }
        let start = frame(&mut p, vec![]);
        let lines = paths(&start);
        assert_eq!(lines.len(), 4);
        for pair in lines.as_chunks::<2>().0 {
            assert!(pair[1].points[0].y < pair[0].points[0].y);
            assert!(pair[1].points[0].x < pair[1].points[lab::BANDS - 1].x);
            assert!(pair[1].points[0].y < pair[1].points[lab::BANDS - 1].y);
        }
        let initial = p.evidence();
        let receipt = copy(&mut p, &mut frame);
        assert!(
            receipt.contains("cross_section_b_over_a\t729/1\nbulk_b_over_a\t27/1\nnumber_density_b_over_a\t1/27\n")
        );
        let b = receipt.lines().find(|l| l.starts_with("B\t550\t")).unwrap();
        let bulk: f64 = b.split('\t').nth(4).unwrap().parse().unwrap();
        assert_eq!(bulk.to_bits(), initial.rows[1].bands[34].independent_bulk_per_m.to_bits());
        assert!((bulk - 0.01836796315183538).abs() < 1e-14);
        set(&mut p, 1, 4128, &mut frame);
        assert_eq!(copy(&mut p, &mut frame), receipt);
        evaluate(&mut p, &mut frame);
        assert_eq!(p.notice, Some(Error::RayleighDomain));
        assert_eq!(p.evidence(), initial);
        assert_eq!(copy(&mut p, &mut frame), receipt);
        set(&mut p, 1, 4127, &mut frame);
        evaluate(&mut p, &mut frame);
        assert!(p.notice.is_none());
        assert!(copy(&mut p, &mut frame).contains("radius_a_b_nm_q1024\t1024\t4127\n"));
        set(&mut p, 1, 3072, &mut frame);
        set(&mut p, 4, 0, &mut frame);
        evaluate(&mut p, &mut frame);
        let empty = copy(&mut p, &mut frame);
        assert!(empty.contains("cross_section_b_over_a\t729/1\nbulk_b_over_a\tn/a\nnumber_density_b_over_a\tn/a\n"));
        assert_eq!(p.evidence().rows[1].bands[34].cross_section_nm2, initial.rows[1].bands[34].cross_section_nm2);
        assert_eq!(p.evidence().rows[1].bands[34].independent_bulk_per_m, 0.);
        let out = frame(&mut p, vec![]);
        let lines = paths(&out);
        assert_eq!(lines.len(), 4);
        assert!(lines[2..].iter().all(|p| p.points.iter().all(|x| x.y == p.points[0].y)));
        set(&mut p, 4, 500, &mut frame);
        set(&mut p, 3, 1280, &mut frame);
        evaluate(&mut p, &mut frame);
        assert!(copy(&mut p, &mut frame).contains("B\t550\t0\t0\t0\n"));
        assert!(p.evidence().rows[1].number_density_per_m3 > 0.);
        set(&mut p, 3, 1281, &mut frame);
        evaluate(&mut p, &mut frame);
        let adjacent = p.evidence().rows[1].bands[34];
        assert!(adjacent.cross_section_nm2 > 0. && adjacent.independent_bulk_per_m > 0.);
    }
}
