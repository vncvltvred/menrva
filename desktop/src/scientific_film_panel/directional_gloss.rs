//! Detached Ward-shape directional viewer study. No session, painting,
//! pigment, brush, surface texture, file or measured-gloss owner.
use egui::{Align2, Color32, FontId, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use menrva_core::{
    paint_film_lab::directional_gloss::{
        self as lab, Comparison, Direction, EnergyEstimate, Input, Profile, ProfileKey, Sample,
    },
    tr,
};
const CURRENT: Color32 = Color32::from_rgb(220, 165, 78);
const QUARTER: Color32 = Color32::from_rgb(92, 175, 205);

#[derive(Default)]
pub(super) struct DirectionalGlossPanel {
    input: Input,
    // Profile has precisely the shape+light+viewer-polar dependencies;
    // a viewer azimuth or budget adjustment changes scalar readouts only.
    cache: Option<(ProfileKey, Result<Profile, lab::Error>)>,
    #[cfg(test)]
    rebuilds: u64,
    #[cfg(test)]
    full_rebuilds: u64,
    #[cfg(test)]
    sweep_rebuilds: u64,
    #[cfg(test)]
    buttons: [Option<Rect>; 5],
}
impl DirectionalGlossPanel {
    fn refresh_profile(&mut self) {
        let key = self.input.profile_key();
        if self.cache.as_ref().is_some_and(|(old, _)| *old == key) {
            return;
        }
        if let Some((old, loaded)) = &mut self.cache
            && old.surface == key.surface
            && old.light == key.light
            && loaded.as_ref().is_ok_and(|profile| profile.key == *old)
        {
            // A successful profile of this exact surface/light already
            // owns the fixed contour and projected hemisphere mean.
            // Re-admit only the changed viewer-polar sweep. A refusal
            // retires the old result exactly like a full rebuild.
            match lab::profile_sweep(key) {
                Ok(sweep) => {
                    if let Ok(profile) = loaded {
                        profile.sweep = sweep;
                        profile.key = key;
                    }
                }
                Err(e) => *loaded = Err(e),
            }
            *old = key;
            #[cfg(test)]
            {
                self.sweep_rebuilds += 1;
            }
        } else {
            self.cache = Some((key, lab::profile(key)));
            #[cfg(test)]
            {
                self.full_rebuilds += 1;
            }
        }
        #[cfg(test)]
        {
            self.rebuilds += 1;
        }
    }
    #[cfg(test)]
    pub(super) fn evidence(&self) -> (Input, Result<Comparison, lab::Error>) {
        (self.input, lab::compare(self.input))
    }
    #[cfg(test)]
    pub(super) fn button_rect(&self, index: usize) -> Option<Rect> {
        self.buttons.get(index).copied().flatten()
    }
    pub(super) fn show(&mut self, ui: &mut Ui) {
        ui.strong(tr("Directional brushstroke highlight"));
        ui.small(tr("Two independent virtual slope widths along/across a brushstroke, with an axial orientation and separate light/view geometry. Uses the elliptical Gaussian shape from Ward (1992), not a normalization or fitted gloss of any real paint."));
        ui.small(tr("No pigment, surface texture, lighting of the actual painting, measured roughness, glossmeter units, chemical state or canvas change."));
        ui.separator();
        ui.strong(tr("Virtual material and stroke axis"));
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Along-stroke width α∥"));
            ui.add(
                egui::DragValue::new(&mut self.input.surface.longitudinal)
                    .range(lab::MIN_ROUGHNESS..=lab::MAX_ROUGHNESS)
                    .speed(0.005)
                    .max_decimals(3),
            );
            ui.label(tr("Across-stroke width α⊥"));
            ui.add(
                egui::DragValue::new(&mut self.input.surface.transverse)
                    .range(lab::MIN_ROUGHNESS..=lab::MAX_ROUGHNESS)
                    .speed(0.005)
                    .max_decimals(3),
            );
            angle(ui, tr("Stroke axis from +x"), &mut self.input.surface.orientation, lab::STROKE_PERIOD - 1);
        });
        ui.horizontal_wrapped(|ui| {
            let rotate = ui.button(tr("Rotate stroke axis 90°"));
            #[cfg(test)]
            {
                self.buttons[0] = Some(rotate.rect);
            }
            if rotate.clicked() {
                self.input.surface = self.input.surface.rotated_90();
            }
            let equal = ui.button(tr("Equal widths"));
            #[cfg(test)]
            {
                self.buttons[1] = Some(equal.rect);
            }
            if equal.clicked() {
                self.input.surface.transverse = self.input.surface.longitudinal;
            }
        });
        ui.small(tr("Axis widths are dimensionless model parameters, not measured roughness. Equal widths remove directional dependence on stroke orientation."));
        ui.separator();
        direction_controls(ui, tr("Light direction, away from surface"), &mut self.input.light);
        direction_controls(ui, tr("Viewer direction, away from surface"), &mut self.input.viewer);
        ui.horizontal_wrapped(|ui| {
            let turn = ui.button(tr("Turn viewer azimuth 90°"));
            #[cfg(test)]
            {
                self.buttons[2] = Some(turn.rect);
            }
            if turn.clicked() {
                self.input.viewer.azimuth = (self.input.viewer.azimuth + lab::QUARTER_TURN) % lab::AZIMUTH_PERIOD;
            }
            let mirror = ui.button(tr("Mirror-aligned viewer"));
            #[cfg(test)]
            {
                self.buttons[3] = Some(mirror.rect);
            }
            if mirror.clicked() {
                self.input.viewer = Direction {
                    polar: self.input.light.polar,
                    azimuth: (self.input.light.azimuth + lab::STROKE_PERIOD) % lab::AZIMUTH_PERIOD,
                };
            }
        });
        ui.small(tr("Both polar angles are measured from the normal (0°–89.9°). Azimuth and stroke orientation share +x as reference, positive counterclockwise; the tangent plane and underside are excluded."));
        ui.separator();
        ui.add(
            egui::Slider::new(&mut self.input.budget.reflectance_ceiling, 0.0..=1.)
                .text(tr("Virtual reflectance ceiling R")),
        );
        ui.add(
            egui::Slider::new(&mut self.input.budget.directional_share, 0.0..=1.)
                .text(tr("Directional share g of ceiling")),
        );
        ui.small(tr("The displayed highlight H is a normalized shape: width changes spread the lobe, not its peak. This deliberately conservative envelope is R[(1−g)+gH]/π; its directional-hemispherical integral cannot exceed R. Width, peak shape, and budget are distinct."));
        let reset = ui.button(tr("Reset directional highlight example"));
        #[cfg(test)]
        {
            self.buttons[4] = Some(reset.rect);
        }
        if reset.clicked() {
            self.input = Input::default();
        }
        ui.separator();

        let comparison = match lab::compare(self.input) {
            Ok(c) => c,
            Err(e) => {
                ui.colored_label(ui.visuals().warn_fg_color, error_label(e));
                return;
            }
        };
        self.refresh_profile();
        let Some((_, loaded)) = self.cache.as_ref() else {
            return;
        };
        let profile = match loaded {
            Ok(p) => p,
            Err(e) => {
                ui.colored_label(ui.visuals().warn_fg_color, error_label(*e));
                return;
            }
        };
        let energy = match profile.energy(self.input.budget) {
            Ok(e) => e,
            Err(e) => {
                ui.colored_label(ui.visuals().warn_fg_color, error_label(e));
                return;
            }
        };
        let current_angle = f64::from(self.input.surface.orientation) / 10.;
        let rotated_angle = f64::from(self.input.surface.rotated_90().orientation) / 10.;
        ui.strong(tr("Same light, viewer and widths · two stroke axes"));
        if ui.available_width() >= 530. {
            ui.columns_const(|[current, quarter]| {
                sample_card(current, tr("Current stroke axis"), current_angle, comparison.current, CURRENT);
                sample_card(quarter, tr("Quarter-turned stroke axis"), rotated_angle, comparison.quarter_turn, QUARTER);
            });
        } else {
            sample_card(ui, tr("Current stroke axis"), current_angle, comparison.current, CURRENT);
            sample_card(ui, tr("Quarter-turned stroke axis"), rotated_angle, comparison.quarter_turn, QUARTER);
        }
        ui.small(format!("{} {:.9}", tr("Incident cosine (separate)"), comparison.incident_cosine));
        ui.separator();
        ui.strong(tr("Viewer-azimuth sweep · fixed viewer polar angle"));
        ui.small(tr("Both curves use the same absolute 0–1 highlight scale. The exact current viewing direction is marked, rather than rounded to the five-degree samples."));
        sweep_chart(ui, profile, &comparison, self.input.viewer.azimuth);
        ui.separator();
        ui.strong(tr("Half-vector slope contour H = e⁻¹"));
        ui.small(tr("Fixed surface x/y axes from −1 to +1. The contours depict the normalized angular model, not a measured height field or a rendered brush. The dot is the current shared half-vector slope, if in the plot."));
        slope_chart(ui, profile, comparison.current.lobe.half_slope);
        ui.separator();
        energy_readout(ui, energy);
        ui.small(tr("The analytical ceiling follows from H≤1 everywhere above the surface and the projected solid angle π. Quadrature is only a deterministic approximate integral of this virtual envelope; a narrow or grazing lobe may be underresolved. No measured gloss, reflectance, actual exposure, visibility or pigment prediction."));
        ui.separator();
        ui.small(tr("Measured painting topography motivates separating directional slope widths but does not assign these parameters. The chosen default is entirely illustrative."));
        ui.hyperlink_to(
            tr("Ward (1992) · LBL primary report"),
            "https://eta-publications.lbl.gov/sites/default/files/lbl-31698.pdf",
        );
        ui.hyperlink_to(
            tr("Surface roughness and brushstrokes (2020) · primary study"),
            "https://doi.org/10.3390/s20216269",
        );
        ui.hyperlink_to(tr("Measured bristle relief (2022) · primary study"), "https://doi.org/10.3390/s22041442");
        ui.hyperlink_to(
            tr("Limits of original Ward energy normalization (2010)"),
            "https://doi.org/10.1111/j.1467-8659.2010.01735.x",
        );
    }
}
fn error_label(e: lab::Error) -> &'static str {
    match e {
        lab::Error::Longitudinal => tr("Invalid longitudinal virtual roughness"),
        lab::Error::Transverse => tr("Invalid transverse virtual roughness"),
        lab::Error::Orientation => tr("Invalid axial stroke orientation"),
        lab::Error::Light => tr("Invalid strictly upper hemisphere light direction"),
        lab::Error::Viewer => tr("Invalid strictly upper hemisphere viewer direction"),
        lab::Error::Budget => tr("Invalid virtual reflectance ceiling"),
        lab::Error::Share => tr("Invalid virtual directional share"),
        lab::Error::Numerical => tr("Directional highlight calculation outside its numerical bounds"),
    }
}
fn angle(ui: &mut Ui, label: &str, value: &mut u16, max: u16) {
    ui.label(label);
    let mut degrees = f64::from(*value) / 10.;
    let r = ui.add(
        egui::DragValue::new(&mut degrees).range(0.0..=f64::from(max) / 10.).speed(0.25).max_decimals(1).suffix("°"),
    );
    if r.changed() && degrees.is_finite() {
        *value = (degrees * 10.).round().clamp(0., f64::from(max)) as u16;
    }
}
fn direction_controls(ui: &mut Ui, label: &str, d: &mut Direction) {
    ui.strong(label);
    ui.horizontal_wrapped(|ui| {
        angle(ui, tr("Polar from normal"), &mut d.polar, lab::MAX_POLAR);
        angle(ui, tr("Azimuth from +x"), &mut d.azimuth, lab::AZIMUTH_PERIOD - 1);
    });
}
fn sample_card(ui: &mut Ui, label: &str, degrees: f64, value: Sample, key: Color32) {
    ui.group(|ui| {
        ui.colored_label(key, format!("{label} · {degrees:.1}°"));
        let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width().clamp(1., 300.), 14.), Sense::hover());
        ui.painter().rect_filled(bar, 2., ui.visuals().extreme_bg_color);
        ui.painter().rect_filled(
            Rect::from_min_max(bar.min, pos2(bar.left() + bar.width() * value.lobe.highlight as f32, bar.bottom())),
            2.,
            key,
        );
        ui.strong(format!("{} {:.9}", tr("Normalized highlight H"), value.lobe.highlight));
        ui.label(format!("{} {:.9}", tr("Virtual directional index"), value.directional_index));
        ui.label(format!("{} {:.9} sr⁻¹", tr("Virtual reciprocal envelope"), value.envelope_per_sr));
        ui.label(format!("{} {:.9}", tr("Incident-cosine-weighted index"), value.incident_weighted_index));
        let [u, v] = value.lobe.stroke_slope;
        ui.monospace(format!("{} {u:+.6} · {} {v:+.6}", tr("Along slope"), tr("Across slope")));
        ui.small(format!("{} {:.9e}", tr("Elliptical exponent"), value.lobe.exponent));
    });
}
fn sweep_chart(ui: &mut Ui, profile: &Profile, comparison: &Comparison, azimuth: u16) {
    let width = ui.available_width().clamp(1., 640.);
    if width < 80. {
        ui.small(tr("Widen the study to show the angular chart."));
        return;
    }
    let (rect, response) = ui.allocate_exact_size(vec2(width, 160.), Sense::hover());
    let p = ui.painter_at(rect);
    let plot =
        Rect::from_min_max(pos2(rect.left() + 25., rect.top() + 6.), pos2(rect.right() - 14., rect.bottom() - 21.));
    p.rect_filled(plot, 2., ui.visuals().extreme_bg_color);
    p.rect_stroke(plot, 2., Stroke::new(1., ui.visuals().weak_text_color()), StrokeKind::Inside);
    let x = |u: f32| plot.left() + u * plot.width();
    let y = |v: f64| plot.bottom() - v as f32 * plot.height();
    let weak = ui.visuals().weak_text_color();
    let font = FontId::proportional(10.);
    for v in [0., 0.5, 1.] {
        p.line_segment([pos2(plot.left(), y(v)), pos2(plot.right(), y(v))], Stroke::new(0.5, weak));
        p.text(pos2(plot.left() - 3., y(v)), Align2::RIGHT_CENTER, format!("{v:.1}"), font.clone(), weak); // i18n: literal
    }
    for j in 0..=4 {
        let px = x(j as f32 / 4.);
        p.line_segment([pos2(px, plot.top()), pos2(px, plot.bottom())], Stroke::new(0.5, weak));
        if width >= 240. || j == 0 || j == 4 {
            p.text(pos2(px, plot.bottom() + 4.), Align2::CENTER_TOP, format!("{}°", j * 90), font.clone(), weak);
        }
    }
    for (quarter, key) in [(false, CURRENT), (true, QUARTER)] {
        for (j, [left, right]) in profile.sweep.array_windows().enumerate() {
            let sample = |[current, rotated]: &[f64; 2]| if quarter { *rotated } else { *current };
            let a = pos2(x(j as f32 / lab::SWEEP_STEPS as f32), y(sample(left)));
            let b = pos2(x((j + 1) as f32 / lab::SWEEP_STEPS as f32), y(sample(right)));
            p.line_segment([a, b], Stroke::new(1.8, key));
        }
    }
    // Viewer marker at real tenth-degree angle, with exact current scalar
    // output rather than interpolating neighboring five-degree samples.
    let marker_x = x(f32::from(azimuth) / f32::from(lab::AZIMUTH_PERIOD));
    p.line_segment(
        [pos2(marker_x, plot.top()), pos2(marker_x, plot.bottom())],
        Stroke::new(1., ui.visuals().text_color()),
    );
    p.circle_filled(pos2(marker_x, y(comparison.current.lobe.highlight)), 3., CURRENT);
    p.circle_stroke(pos2(marker_x, y(comparison.quarter_turn.lobe.highlight)), 3., Stroke::new(1.5, QUARTER));
    if let Some(at) = response.hover_pos().filter(|at| plot.contains(*at)) {
        let j = (((at.x - plot.left()) / plot.width()).clamp(0., 1.) * lab::SWEEP_STEPS as f32).round() as usize;
        let Some([a, b]) = profile.sweep.get(j.min(lab::SWEEP_STEPS)) else { return };
        response.on_hover_text(format!(
            "{} {}°\n{} {:.9e}\n{} {:.9e}", // i18n: literal
            tr("Nearest actual sweep sample"),
            j * 5,
            tr("Current axis H"),
            a,
            tr("Quarter-turned H"),
            b
        ));
    }
}
fn slope_chart(ui: &mut Ui, profile: &Profile, half: [f64; 2]) {
    let w = ui.available_width().clamp(1., 250.);
    if w < 60. {
        ui.small(tr("Widen the study to show the slope contour."));
        return;
    }
    let (rect, _) = ui.allocate_exact_size(vec2(w, w), Sense::hover());
    let p = ui.painter_at(rect);
    let area = rect.shrink(10.);
    let weak = ui.visuals().weak_text_color();
    p.rect_filled(area, 2., ui.visuals().extreme_bg_color);
    p.rect_stroke(area, 2., Stroke::new(1., weak), StrokeKind::Inside);
    let at = |[x, y]: [f64; 2]| {
        pos2(area.center().x + x as f32 * area.width() / 2., area.center().y - y as f32 * area.height() / 2.)
    };
    p.line_segment([at([-1., 0.]), at([1., 0.])], Stroke::new(0.5, weak));
    p.line_segment([at([0., -1.]), at([0., 1.])], Stroke::new(0.5, weak));
    p.text(at([1., 0.]), Align2::RIGHT_BOTTOM, "+x", FontId::proportional(10.), weak); // i18n: literal
    p.text(at([0., 1.]), Align2::LEFT_TOP, "+y", FontId::proportional(10.), weak); // i18n: literal
    for (contour, key) in profile.contours.iter().zip([CURRENT, QUARTER]) {
        for &[a, b] in contour.array_windows() {
            p.line_segment([at(a), at(b)], Stroke::new(1.8, key));
        }
    }
    if half.into_iter().all(|v| v.abs() <= 1.) {
        p.circle_filled(at(half), 3.5, ui.visuals().text_color());
    } else {
        ui.small(tr("Current half-vector slope is outside the contour plot; no clamped marker shown."));
    }
    ui.monospace(format!("{} x {:+.6} · y {:+.6}", tr("Actual half-vector slope"), half[0], half[1]));
}
fn energy_readout(ui: &mut Ui, e: EnergyEstimate) {
    ui.strong(tr("Bounded virtual energy"));
    ui.label(format!("{} {:.9}", tr("Analytical reflected-fraction ceiling"), e.analytical_ceiling));
    ui.label(format!("{} {:.9}", tr("Diffuse contribution"), e.diffuse_fraction));
    for ((key, name), (directional, total)) in
        [(CURRENT, tr("Current stroke axis")), (QUARTER, tr("Quarter-turned stroke axis"))]
            .into_iter()
            .zip(e.directional_estimates.into_iter().zip(e.total_estimates))
    {
        ui.colored_label(
            key,
            format!(
                "{name} · {} {:.9e} · {} {:.9e}",
                tr("Estimated directional fraction"),
                directional,
                tr("Estimated total fraction"),
                total
            ),
        );
    }
    ui.small(format!(
        "{} {} ({} × {})",
        tr("Projected-disk quadrature samples per orientation"),
        lab::ENERGY_SAMPLES,
        lab::ENERGY_RINGS,
        lab::ENERGY_AZIMUTHS
    ));
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, Event, Modifiers, PointerButton, Pos2, RawInput};
    #[test]
    fn native_directional_viewer_polar_update_reuses_exact_fixed_profile_and_preserves_actual_view() {
        let (former_ctx, current_ctx) = (Context::default(), Context::default());
        crate::look::install_fonts_now(&former_ctx);
        crate::look::install_fonts_now(&current_ctx);
        let (mut former, mut current) = (DirectionalGlossPanel::default(), DirectionalGlossPanel::default());
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1000.5, 1800.));
        let mut time = 0.;
        let draw = |ctx: &Context, p: &mut DirectionalGlossPanel, time, events| {
            let mut output = ctx
                .clone()
                .run_ui(RawInput { screen_rect: Some(screen), time: Some(time), events, ..Default::default() }, |ui| {
                    p.show(ui)
                });
            output.textures_delta.clear();
            output
        };
        let mut pair = |former: &mut DirectionalGlossPanel, current: &mut DirectionalGlossPanel, input: Input| {
            time += 1. / 60.;
            former.input = input;
            current.input = input;
            let key = input.profile_key();
            // Literal former full profile calculation, admitted for this
            // exact input key before drawing the same native controls.
            former.cache = Some((key, lab::profile(key)));
            let a = draw(&former_ctx, former, time, vec![]);
            let b = draw(&current_ctx, current, time, vec![]);
            assert_eq!(a.shapes, b.shapes, "actual chart geometry, scalar controls and fixed energy readout");
            assert_eq!(former.buttons, current.buttons);
            assert_eq!(former.evidence(), current.evidence());
            let (old_key, old) = former.cache.as_ref().unwrap();
            let (new_key, new) = current.cache.as_ref().unwrap();
            assert_eq!(*old_key, *new_key);
            assert_eq!(old, new);
            let (old, new) = (old.as_ref().unwrap(), new.as_ref().unwrap());
            for (a, b) in old.sweep.iter().zip(&new.sweep) {
                assert_eq!((*a).map(f64::to_bits), (*b).map(f64::to_bits));
            }
            for (a, b) in old.contours.iter().flatten().zip(new.contours.iter().flatten()) {
                assert_eq!((*a).map(f64::to_bits), (*b).map(f64::to_bits));
            }
            assert_eq!(old.projected_means.map(f64::to_bits), new.projected_means.map(f64::to_bits));
            let a_jobs = former_ctx.tessellate(a.shapes, a.pixels_per_point);
            let b_jobs = current_ctx.tessellate(b.shapes, b.pixels_per_point);
            assert!(!a_jobs.is_empty());
            assert_eq!(a_jobs.len(), b_jobs.len());
            for (a, b) in a_jobs.iter().zip(&b_jobs) {
                assert_eq!(a.clip_rect, b.clip_rect);
                let (egui::epaint::Primitive::Mesh(a), egui::epaint::Primitive::Mesh(b)) = (&a.primitive, &b.primitive)
                else {
                    panic!("actual directional plots and text use ordinary meshes");
                };
                assert_eq!(a.texture_id, b.texture_id);
                assert_eq!(a.indices, b.indices);
                assert_eq!(a.vertices, b.vertices);
            }
        };
        let base = Input::default();
        pair(&mut former, &mut current, base);
        pair(&mut former, &mut current, base);
        assert_eq!((current.rebuilds, current.full_rebuilds, current.sweep_rebuilds), (1, 1, 0));
        let first = current.cache.as_ref().unwrap().1.as_ref().unwrap().clone();
        let moved = Input { viewer: Direction { polar: 700, ..base.viewer }, ..base };
        pair(&mut former, &mut current, moved);
        assert_eq!((current.rebuilds, current.full_rebuilds, current.sweep_rebuilds), (2, 1, 1));
        let held = current.cache.as_ref().unwrap().1.as_ref().unwrap().clone();
        assert_ne!(held.sweep, first.sweep);
        assert_eq!(held.contours, first.contours);
        assert_eq!(held.projected_means, first.projected_means);
        let view_budget = Input {
            viewer: Direction { azimuth: 150, ..moved.viewer },
            budget: lab::Budget { reflectance_ceiling: 0.31, directional_share: 0.82 },
            ..moved
        };
        pair(&mut former, &mut current, view_budget);
        assert_eq!((current.rebuilds, current.full_rebuilds, current.sweep_rebuilds), (2, 1, 1));
        let changed_light = Input { light: Direction { polar: 500, ..view_budget.light }, ..view_budget };
        pair(&mut former, &mut current, changed_light);
        assert_eq!((current.rebuilds, current.full_rebuilds, current.sweep_rebuilds), (3, 2, 1));
        let changed_shape =
            Input { surface: lab::Surface { longitudinal: 0.27, ..changed_light.surface }, ..changed_light };
        pair(&mut former, &mut current, changed_shape);
        assert_eq!((current.rebuilds, current.full_rebuilds, current.sweep_rebuilds), (4, 3, 1));

        // Real mirror-aligned viewer button changes only the viewer
        // direction for the current exact shape/light profile. The
        // native view may move its sample marker, never its fixed energy.
        let before_mirror = current.cache.as_ref().unwrap().1.as_ref().unwrap().clone();
        let at = current.buttons[3].unwrap().center();
        let click_time = 2.;
        let pointer = |pressed| {
            vec![
                Event::PointerMoved(at),
                Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE },
            ]
        };
        draw(&current_ctx, &mut current, click_time, pointer(true));
        draw(&current_ctx, &mut current, click_time + 1. / 60., pointer(false));
        assert_eq!(current.input.viewer.polar, current.input.light.polar);
        assert_eq!((current.rebuilds, current.full_rebuilds, current.sweep_rebuilds), (5, 3, 2));
        let mirror = current.cache.as_ref().unwrap().1.as_ref().unwrap();
        assert_eq!(mirror, &lab::profile(current.input.profile_key()).unwrap());
        assert_eq!(mirror.contours, before_mirror.contours);
        assert_eq!(mirror.projected_means, before_mirror.projected_means);
        assert_eq!(current.evidence().1.unwrap().current.lobe.highlight, 1.);

        // Exercise refresh admission also directly: the normal UI rejects
        // invalid inputs before this call, but a failed sweep must still
        // replace the old cache with the same full-profile refusal, never
        // relabel old bands as the refused viewer. A subsequent valid key
        // cannot reuse an error as a successful fixed profile.
        current.input.viewer.polar = lab::MAX_POLAR + 1;
        current.refresh_profile();
        assert_eq!(current.cache.as_ref().unwrap().1, Err(lab::Error::Viewer));
        assert_eq!((current.rebuilds, current.full_rebuilds, current.sweep_rebuilds), (6, 3, 3));
        current.input.viewer.polar = 350;
        current.refresh_profile();
        assert_eq!((current.rebuilds, current.full_rebuilds, current.sweep_rebuilds), (7, 4, 3));
        assert_eq!(current.cache.as_ref().unwrap().1, lab::profile(current.input.profile_key()));
    }

    #[test]
    fn native_directional_axes_view_budget_and_exact_cached_shape_study() {
        let mut p = DirectionalGlossPanel::default();
        let ctx = Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1000., 1800.));
        let mut now = 0.;
        let mut frame = |panel: &mut DirectionalGlossPanel, events: Vec<Event>| {
            now += 1. / 60.;
            let mut out = ctx
                .run_ui(RawInput { screen_rect: Some(screen), time: Some(now), events, ..Default::default() }, |ui| {
                    panel.show(ui)
                });
            out.textures_delta.clear();
            assert!(!out.shapes.is_empty());
            out
        };
        let click =
            |panel: &mut DirectionalGlossPanel,
             i: usize,
             frame: &mut dyn FnMut(&mut DirectionalGlossPanel, Vec<Event>) -> egui::FullOutput| {
                frame(panel, vec![]);
                let at = panel.buttons[i].expect("actual directional-study control").center();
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
                frame(panel, pointer(true));
                frame(panel, pointer(false));
                frame(panel, vec![])
            };
        let initial = frame(&mut p, vec![]);
        fn lines(s: &egui::Shape) -> usize {
            match s {
                egui::Shape::LineSegment { .. } => 1,
                egui::Shape::Vec(v) => v.iter().map(lines).sum(),
                _ => 0,
            }
        }
        assert!(
            initial.shapes.iter().map(|s| lines(&s.shape)).sum::<usize>() >= 4 * lab::SWEEP_STEPS,
            "both actual azimuth curves and both actual slope contours are drawn"
        );
        let original = p.evidence();
        let comparison = original.1.unwrap();
        assert!(comparison.current.lobe.highlight > comparison.quarter_turn.lobe.highlight);
        assert_eq!(p.rebuilds, 1);
        let key = p.input.profile_key();
        assert_eq!(p.cache.as_ref().unwrap().0, key);
        for _ in 0..3 {
            frame(&mut p, vec![]);
        }
        assert_eq!(p.rebuilds, 1, "idle redraw cannot repeat projected quadrature");
        assert_eq!(p.evidence(), original);

        click(&mut p, 0, &mut frame);
        assert_eq!(p.input.surface, original.0.surface.rotated_90());
        let turned = p.evidence().1.unwrap();
        assert_eq!(turned.current.lobe.highlight, comparison.quarter_turn.lobe.highlight);
        assert_eq!(turned.quarter_turn.lobe.highlight, comparison.current.lobe.highlight);
        assert_eq!(p.rebuilds, 2);
        let key = p.input.profile_key();
        let cached = p.cache.as_ref().unwrap().1.clone();
        click(&mut p, 2, &mut frame);
        let view = p.input.viewer;
        assert_eq!(view.polar, original.0.viewer.polar);
        assert_eq!(view.azimuth, (original.0.viewer.azimuth + lab::QUARTER_TURN) % lab::AZIMUTH_PERIOD);
        assert_ne!(p.evidence().1.unwrap().current.lobe.highlight, turned.current.lobe.highlight);
        assert_eq!(p.rebuilds, 2, "viewer azimuth affects exact scalar only");
        assert_eq!(p.input.profile_key(), key);
        assert_eq!(p.cache.as_ref().unwrap().1, cached);
        let before_budget = p.evidence().1.unwrap();
        p.input.budget = lab::Budget { reflectance_ceiling: 0.35, directional_share: 0.45 };
        frame(&mut p, vec![]);
        let after_budget = p.evidence().1.unwrap();
        assert_eq!(after_budget.current.lobe, before_budget.current.lobe);
        assert_ne!(after_budget.current.directional_index, before_budget.current.directional_index);
        assert_eq!(p.rebuilds, 2, "new reflectance budget does not recompute the angular shape");
        assert_eq!(p.cache.as_ref().unwrap().1, cached);
        let budget = p.cache.as_ref().unwrap().1.as_ref().unwrap().energy(p.input.budget).unwrap();
        assert_eq!(budget.analytical_ceiling, 0.35);
        assert!(budget.total_estimates.into_iter().all(|m| m <= 0.35));

        click(&mut p, 1, &mut frame); // Actual equal-width action
        let same = p.evidence().1.unwrap();
        assert_eq!(p.input.surface.longitudinal, p.input.surface.transverse);
        assert_eq!(same.current.lobe.highlight, same.quarter_turn.lobe.highlight);
        assert_eq!(p.rebuilds, 3);
        let profile = p.cache.as_ref().unwrap().1.as_ref().unwrap();
        assert!(profile.sweep.iter().all(|v| v[0] == v[1]));
        assert_eq!(profile.projected_means[0], profile.projected_means[1]);
        let isotropic_cache = p.cache.as_ref().unwrap().1.clone();
        click(&mut p, 0, &mut frame); // Rotate equal-width axes without needless integral rebuild
        assert_eq!(p.evidence().1.unwrap().current.lobe.highlight, same.current.lobe.highlight);
        assert_eq!(p.rebuilds, 3);
        assert_eq!(p.cache.as_ref().unwrap().1, isotropic_cache);
        click(&mut p, 3, &mut frame); // Actual mirrored viewer
        let mirror = p.evidence().1.unwrap();
        assert_eq!(p.input.viewer.polar, p.input.light.polar);
        assert_eq!(mirror.current.lobe.highlight, 1.);
        assert_eq!(mirror.current.directional_index, p.input.budget.reflectance_ceiling);
        assert_eq!(mirror.quarter_turn.lobe.highlight, 1.);
        assert_eq!(p.rebuilds, 4);
        click(&mut p, 4, &mut frame);
        assert_eq!(p.evidence(), original);
        assert_eq!(p.rebuilds, 5);
    }
}
