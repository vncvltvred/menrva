//! The rheology page is a virtual single-element model and independent
//! stepped test. No actual brush, wet owner, file or canvas can be touched.
use egui::{Color32, Rect, Sense, Stroke, Ui, pos2, vec2};
use menrva_core::{
    paint_film_lab::thixotropy::{self as rheo, HoldReceipt, LoopReport, Material, Point, Protocol, Sample},
    tr,
};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum Metric {
    #[default]
    Stress,
    Viscosity,
    Structure,
}
impl Metric {
    const ALL: [Self; 3] = [Self::Stress, Self::Viscosity, Self::Structure];
    fn label(self) -> &'static str {
        match self {
            Self::Stress => tr("Stress"),
            Self::Viscosity => tr("Viscosity"),
            Self::Structure => tr("Structure"),
        }
    }
    fn value(self, p: Point) -> f64 {
        match self {
            Self::Stress => p.stress,
            Self::Viscosity => p.viscosity,
            Self::Structure => p.structure,
        }
    }
}

/// The built-in example is admitted by the same checked core constructor as user drafts.
pub(super) struct RheologyPanel(Result<LoadedRheologyPanel, rheo::Error>);

impl Default for RheologyPanel {
    fn default() -> Self {
        Self(LoadedRheologyPanel::try_new())
    }
}

impl RheologyPanel {
    pub(super) fn show(&mut self, ui: &mut Ui) {
        match &mut self.0 {
            Ok(panel) => panel.show(ui),
            Err(error) => {
                ui.colored_label(ui.visuals().warn_fg_color, error.to_string());
            }
        }
    }

    #[cfg(test)]
    pub(super) fn evidence(&self) -> (Sample, Option<LoopReport>) {
        self.0.as_ref().unwrap().evidence()
    }
}

struct LoadedRheologyPanel {
    draft: Material,
    manual: Sample,
    last: Option<HoldReceipt>,
    shear: u32,
    duration: u32,
    protocol: Protocol,
    loop_result: Option<LoopReport>,
    metric: Metric,
    match_index: usize,
    status: Option<String>,
    #[cfg(test)]
    load_rect: Option<Rect>,
    #[cfg(test)]
    hold_rect: Option<Rect>,
    #[cfg(test)]
    rest_rect: Option<Rect>,
    #[cfg(test)]
    run_rect: Option<Rect>,
    #[cfg(test)]
    reset_rect: Option<Rect>,
}
impl LoadedRheologyPanel {
    fn try_new() -> Result<Self, rheo::Error> {
        let draft = Material::default();
        Ok(Self {
            draft,
            manual: Sample::new(draft)?,
            last: None,
            shear: rheo::ONE,
            duration: rheo::ONE,
            protocol: Protocol::default(),
            loop_result: None,
            metric: Metric::default(),
            match_index: 1,
            status: None,
            #[cfg(test)]
            load_rect: None,
            #[cfg(test)]
            hold_rect: None,
            #[cfg(test)]
            rest_rect: None,
            #[cfg(test)]
            run_rect: None,
            #[cfg(test)]
            reset_rect: None,
        })
    }
}
impl LoadedRheologyPanel {
    #[cfg(test)]
    fn evidence(&self) -> (Sample, Option<LoopReport>) {
        (self.manual, self.loop_result.clone())
    }
    fn load(&mut self) {
        match Sample::new(self.draft) {
            Ok(s) => {
                self.manual = s;
                self.last = None;
                self.loop_result = None;
                self.status = Some(tr("Loaded a fresh virtual material.").into());
            }
            Err(e) => self.status = Some(format!("{}: {e}", tr("Loaded material and studies unchanged"))),
        }
    }
    fn hold(&mut self, shear: u32) {
        match self.manual.advance(shear, self.duration) {
            Ok(r) => {
                self.last = Some(r);
                self.status = None;
            }
            Err(e) => self.status = Some(format!("{}: {e}", tr("Manual sample unchanged"))),
        }
    }
    fn reset(&mut self) {
        self.manual.reset();
        self.last = None;
        self.status = None;
    }
    fn run_loop(&mut self) {
        match rheo::stepped_loop(self.manual.material(), self.protocol) {
            Ok(r) => {
                self.match_index = 1;
                self.loop_result = Some(r);
                self.status = None;
            }
            Err(e) => self.status = Some(format!("{}: {e}", tr("Previous hysteresis study unchanged"))),
        }
    }
    fn show(&mut self, ui: &mut Ui) {
        ui.strong(tr("Reversible structure · thixotropy"));
        ui.small(tr("An independent virtual homogeneous element. Structural breakdown under shear competes with rebuilding. This is reversible rheology, not chemical curing, drying, actual brush viscosity or material transfer."));
        ui.separator();
        ui.strong(tr("Virtual material draft"));
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Illustrative presets"));
            if ui.small_button(tr("Balanced")).clicked() {
                self.draft = Material::default();
            }
            if ui.small_button(tr("Fast recovery")).clicked() {
                self.draft = Material { recovery: 4 * rheo::ONE, ..Material::default() };
            }
            if ui.small_button(tr("Slow recovery")).clicked() {
                self.draft = Material { recovery: rheo::ONE / 4, ..Material::default() };
            }
            if ui.small_button(tr("No breakdown")).clicked() {
                self.draft = Material { breakdown: 0, ..Material::default() };
            }
            if ui.small_button(tr("No viscosity contrast")).clicked() {
                self.draft = Material { eta_structured: rheo::ONE, ..Material::default() };
            }
        });
        ui.horizontal_wrapped(|ui| {
            knob(ui, tr("Initial structure × 1024"), &mut self.draft.initial_structure, 0, rheo::ONE);
            knob(ui, tr("Rebuild rate × 1024"), &mut self.draft.recovery, 0, rheo::MAX_RATE);
            knob(ui, tr("Breakdown sensitivity × 1024"), &mut self.draft.breakdown, 0, rheo::MAX_RATE);
        });
        ui.horizontal_wrapped(|ui| {
            knob(
                ui,
                tr("Broken viscosity × 1024"),
                &mut self.draft.eta_broken,
                rheo::MIN_VISCOSITY,
                rheo::MAX_VISCOSITY,
            );
            knob(
                ui,
                tr("Structured viscosity × 1024"),
                &mut self.draft.eta_structured,
                rheo::MIN_VISCOSITY,
                rheo::MAX_VISCOSITY,
            );
        });
        let load = ui.button(tr("Load virtual material"));
        #[cfg(test)]
        {
            self.load_rect = Some(load.rect);
        }
        if load.clicked() {
            self.load();
        }
        if self.draft != self.manual.material() {
            ui.small(tr("Draft changed; load to replace both studies. Their loaded coefficients are unchanged."));
        }
        let m = self.manual.material();
        ui.small(format!(
            "{} λ₀ {:.3} · a {:.3} · b {:.3} · η∞ {:.3} · η₁ {:.3}",
            tr("Loaded material"),
            q(m.initial_structure),
            q(m.recovery),
            q(m.breakdown),
            q(m.eta_broken),
            q(m.eta_structured)
        ));
        ui.separator();
        ui.strong(tr("Manual constant-shear hold and recovery"));
        ui.horizontal_wrapped(|ui| {
            knob(ui, tr("Imposed shear × 1024"), &mut self.shear, 0, rheo::MAX_SHEAR);
            knob(ui, tr("Hold duration × 1024"), &mut self.duration, 1, rheo::MAX_HOLD);
        });
        ui.horizontal_wrapped(|ui| {
            let hold = ui.button(tr("Apply shear hold"));
            #[cfg(test)]
            {
                self.hold_rect = Some(hold.rect);
            }
            if hold.clicked() {
                self.hold(self.shear);
            }
            let rest = ui.button(tr("Rest for same duration"));
            #[cfg(test)]
            {
                self.rest_rect = Some(rest.rect);
            }
            if rest.clicked() {
                self.hold(0);
            }
            let reset = ui.button(tr("Reset manual sample"));
            #[cfg(test)]
            {
                self.reset_rect = Some(reset.rect);
            }
            if reset.clicked() {
                self.reset();
            }
        });
        let p = self.manual.point();
        ui.monospace(format!(
            "{} {:.4} / {:.0} · {} {:.4}",
            tr("Virtual time"),
            q(p.time),
            q(rheo::MAX_TIME),
            tr("Last imposed shear"),
            q(p.shear)
        ));
        ui.monospace(format!(
            "λ {:.8} · 1−λ {:.8} · η {:.6} · σ {:.6}",
            p.structure,
            p.unstructured(),
            p.viscosity,
            p.stress
        ));
        structure_bar(ui, p);
        if let Some(r) = self.last {
            ui.label(format!(
                "{} {:.8} → {:.8} · {} {}",
                tr("Last hold structure"),
                r.before.structure,
                r.after.structure,
                tr("Equilibrium"),
                r.equilibrium.map_or_else(|| tr("no active rates").to_owned(), |x| format!("{x:.8}"))
            ));
            ui.label(format!(
                "{} {:.6} → {:.6} · {} {:.6} → {:.6}",
                tr("Viscosity"),
                r.imposed.viscosity,
                r.after.viscosity,
                tr("Stress at the same imposed shear"),
                r.imposed.stress,
                r.after.stress
            ));
            ui.small(tr("The instantaneous shear change is separate from the viscosity change while holding it."));
        }
        ui.separator();
        ui.strong(tr("Independent stepped hysteresis protocol"));
        ui.small(tr("Starts from the loaded initial structure, not the manual sample's current state. End-of-dwell up/down samples use the same actual shear grid and share the single peak sample."));
        ui.horizontal_wrapped(|ui| {
            knob(ui, tr("Peak shear × 1024"), &mut self.protocol.peak, 1, rheo::MAX_SHEAR);
            knob(ui, tr("Grid intervals"), &mut self.protocol.levels, rheo::MIN_LEVELS, rheo::MAX_LEVELS);
            knob(ui, tr("Dwell × 1024"), &mut self.protocol.dwell, 1, rheo::MAX_HOLD);
            knob(ui, tr("Final rest × 1024"), &mut self.protocol.final_rest, 0, rheo::MAX_HOLD);
        });
        let button = ui.button(tr("Run independent up/down test"));
        #[cfg(test)]
        {
            self.run_rect = Some(button.rect);
        }
        if button.clicked() {
            self.run_loop();
        }
        if let Some(status) = &self.status {
            ui.label(status);
        }
        if let Some(result) = &self.loop_result {
            let loaded = result.protocol;
            ui.small(format!(
                "{} {:.3} · {} {} · {} {:.3} · {} {:.3}",
                tr("Last run peak"),
                q(loaded.peak),
                tr("Intervals"),
                loaded.levels,
                tr("Dwell"),
                q(loaded.dwell),
                tr("Final rest"),
                q(loaded.final_rest)
            ));
            if loaded != self.protocol {
                ui.small(tr("Protocol draft changed; plotted results still use the last actual run."));
            }
            ui.horizontal_wrapped(|ui| {
                for metric in Metric::ALL {
                    ui.selectable_value(&mut self.metric, metric, metric.label());
                }
            });
            chart(ui, result, self.metric);
            ui.label(format!(
                "{} {:+.8}",
                tr("Signed stress-gap trapezoid integral · up minus down"),
                result.signed_stress_gap
            ));
            ui.small(tr("This is a protocol-dependent numerical area in virtual units, not dissipated energy or an intrinsic thixotropy index."));
            ui.horizontal_wrapped(|ui| {
                ui.label(tr("Matched shear grid point"));
                ui.add(egui::Slider::new(&mut self.match_index, 0..=loaded.levels as usize));
            });
            let i = self.match_index.min(loaded.levels as usize);
            let (Some(&a), Some(&b)) = (result.up.get(i), result.down.get(i)) else { return };
            ui.monospace(format!("{} {:.4}", tr("Exact matched shear"), q(a.shear)));
            matched(ui, tr("Ascending"), a);
            matched(ui, tr("Descending"), b);
            ui.label(format!(
                "{} {:+.8} · {} {:+.8}",
                tr("Viscosity gap"),
                a.viscosity - b.viscosity,
                tr("Structure gap"),
                a.structure - b.structure
            ));
            if let (Some(r), Some(first)) = (result.recovered, result.down.first()) {
                ui.label(format!(
                    "{} λ {:.8} → {:.8} · η {:.6} → {:.6}",
                    tr("After final rest (outside loop)"),
                    first.structure,
                    r.structure,
                    first.viscosity,
                    r.viscosity
                ));
            }
        }
        ui.small(tr("Constant-coefficient model with no physical shear field, elasticity, yielding, pigment identity, temperature, solvent loss, sag coupling or real clock. Fractions describe a virtual structure parameter and its complement; no paint mass is added, removed or moved."));
    }
}
fn q(v: u32) -> f64 {
    f64::from(v) / f64::from(rheo::ONE)
}
fn knob(ui: &mut Ui, label: &str, v: &mut u32, min: u32, max: u32) {
    ui.label(label);
    ui.add(egui::DragValue::new(v).range(min..=max).speed(1.));
}
const STRUCTURED: Color32 = Color32::from_rgb(122, 188, 167);
const BROKEN: Color32 = Color32::from_rgb(144, 147, 167);
const UP: Color32 = Color32::from_rgb(225, 163, 90);
const DOWN: Color32 = Color32::from_rgb(109, 174, 211);

#[cfg(test)]
std::thread_local! {
    static RHEOLOGY_PLOT_POINTS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}
fn structure_bar(ui: &mut Ui, p: Point) {
    ui.horizontal_wrapped(|ui| {
        ui.colored_label(STRUCTURED, tr("Structured fraction"));
        ui.colored_label(BROKEN, tr("Complement"));
    });
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width().clamp(1., 480.), 15.), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(r, 2., BROKEN);
    if p.structure > 0. {
        let x = r.left() + r.width() * p.structure as f32;
        painter.rect_filled(Rect::from_min_max(r.min, pos2(x, r.bottom())), 1., STRUCTURED);
    }
}
fn chart(ui: &mut Ui, r: &LoopReport, metric: Metric) {
    let max = r.up.iter().chain(&r.down).map(|&p| metric.value(p)).fold(0., f64::max);
    let scale = max.max(1e-12);
    ui.horizontal_wrapped(|ui| {
        ui.colored_label(UP, tr("Ascending"));
        ui.colored_label(DOWN, tr("Descending"));
        ui.label(format!("{} 0–{max:.5} · {} 0–{:.4}", metric.label(), tr("Shear"), q(r.protocol.peak)));
    });
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width().clamp(1., 480.), 132.), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, 2., ui.visuals().extreme_bg_color);
    let plot = |p: Point| {
        #[cfg(test)]
        RHEOLOGY_PLOT_POINTS.with(|work| work.set(work.get() + 1));
        pos2(
            rect.left() + rect.width() * p.shear as f32 / r.protocol.peak as f32,
            rect.bottom() - rect.height() * (metric.value(p) / scale) as f32,
        )
    };
    // Actual stepped protocols admit at most 32 intervals, including
    // their one shared peak endpoint. Reuse one small stack buffer for
    // each branch, preserving all separate line segments before markers.
    let mut positions = [egui::Pos2::ZERO; rheo::MAX_LEVELS as usize + 1];
    for (points, color) in [(&r.up, UP), (&r.down, DOWN)] {
        if let Some(positions) = positions.get_mut(..points.len()) {
            for (position, &point) in positions.iter_mut().zip(points) {
                *position = plot(point);
            }
            for &[a, b] in positions.array_windows::<2>() {
                painter.line_segment([a, b], Stroke::new(1.5, color));
            }
            for &position in positions.iter() {
                painter.circle_filled(position, 2., color);
            }
        } else {
            // Defensive full-quality path for an externally assembled
            // report outside the actual bounded protocol. Never truncate
            // samples or allocate an unbounded coordinate buffer.
            for &[a, b] in points.array_windows::<2>() {
                painter.line_segment([plot(a), plot(b)], Stroke::new(1.5, color));
            }
            for &p in points {
                painter.circle_filled(plot(p), 2., color);
            }
        }
    }
    ui.small(tr("Lines connect sampled end-of-dwell points; they do not denote an integrated continuous ramp."));
}
fn matched(ui: &mut Ui, label: &str, p: Point) {
    ui.monospace(format!(
        "{label} · t {:.4} · λ {:.8} · η {:.6} · σ {:.6}",
        q(p.time),
        p.structure,
        p.viscosity,
        p.stress
    ));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_rheology_chart_reuses_exact_bounded_line_and_marker_positions() {
        use egui::{Context, Pos2, RawInput, Shape};

        // Literal former chart. Retain the same shared scale, each line
        // before its branch's markers, and the two coincident peak circles.
        fn former_chart(ui: &mut Ui, r: &LoopReport, metric: Metric, work: &std::cell::Cell<usize>) {
            let max = r.up.iter().chain(&r.down).map(|&p| metric.value(p)).fold(0., f64::max);
            let scale = max.max(1e-12);
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(UP, tr("Ascending"));
                ui.colored_label(DOWN, tr("Descending"));
                ui.label(format!("{} 0–{max:.5} · {} 0–{:.4}", metric.label(), tr("Shear"), q(r.protocol.peak)));
            });
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width().clamp(1., 480.), 132.), Sense::hover());
            let painter = ui.painter();
            painter.rect_filled(rect, 2., ui.visuals().extreme_bg_color);
            let plot = |p: Point| {
                work.set(work.get() + 1);
                pos2(
                    rect.left() + rect.width() * p.shear as f32 / r.protocol.peak as f32,
                    rect.bottom() - rect.height() * (metric.value(p) / scale) as f32,
                )
            };
            for (points, color) in [(&r.up, UP), (&r.down, DOWN)] {
                for pair in points.windows(2) {
                    painter.line_segment([plot(pair[0]), plot(pair[1])], Stroke::new(1.5, color));
                }
                for &p in points {
                    painter.circle_filled(plot(p), 2., color);
                }
            }
            ui.small(tr(
                "Lines connect sampled end-of-dwell points; they do not denote an integrated continuous ramp.",
            ));
        }

        let default = rheo::stepped_loop(Material::default(), Protocol::default()).unwrap();
        let min = rheo::stepped_loop(
            Material {
                initial_structure: 0,
                recovery: 0,
                breakdown: 0,
                eta_structured: rheo::ONE,
                ..Material::default()
            },
            Protocol { levels: rheo::MIN_LEVELS, peak: rheo::MIN_LEVELS, dwell: 1, final_rest: 0 },
        )
        .unwrap();
        let max = rheo::stepped_loop(
            Material { breakdown: 0, ..Material::default() },
            Protocol {
                levels: rheo::MAX_LEVELS,
                peak: rheo::MAX_SHEAR,
                dwell: rheo::MAX_HOLD,
                final_rest: rheo::MAX_HOLD,
            },
        )
        .unwrap();
        assert_eq!(max.up.len(), rheo::MAX_LEVELS as usize + 1);
        assert_eq!(max.up.last(), max.down.last(), "actual one shared peak receipt");
        assert!(min.up.iter().chain(&min.down).all(|p| p.structure == 0.));
        assert_eq!(max.signed_stress_gap, 0.);
        // No such report is admitted by the core. Preserve the defensive
        // rendering path without silent truncation if one is assembled.
        let mut oversized = max.clone();
        oversized.up.push(*oversized.up.last().unwrap());
        let mut short = default.clone();
        short.up.clear();
        short.down.truncate(1);
        let cases = [default, min, max, oversized, short];

        let (former, current) = (Context::default(), Context::default());
        crate::look::install_fonts_now(&former);
        crate::look::install_fonts_now(&current);
        let mut time = 0.;
        // Shapes retain exact source emission order and bit coordinates,
        // including separate strokes, marker colors/radii, and shared peak.
        fn marks(shape: &Shape, out: &mut Vec<Shape>) {
            match shape {
                Shape::LineSegment { .. } | Shape::Circle(_) => out.push(shape.clone()),
                Shape::Vec(children) => children.iter().for_each(|s| marks(s, out)),
                _ => {}
            }
        }
        let bits = |p: Pos2| (p.x.to_bits(), p.y.to_bits());
        let former_count = |len: usize| len + 2 * len.saturating_sub(1);
        let current_count = |len: usize| if len <= rheo::MAX_LEVELS as usize + 1 { len } else { former_count(len) };
        for r in &cases {
            let original = r.clone();
            for metric in Metric::ALL {
                for width in [39.5, 319.75, 480., 800.] {
                    time += 1. / 60.;
                    let raw = || RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 650.))),
                        time: Some(time),
                        ..Default::default()
                    };
                    let old_work = std::cell::Cell::new(0);
                    let mut old_passes = 0;
                    let mut new_passes = 0;
                    RHEOLOGY_PLOT_POINTS.with(|work| work.set(0));
                    let a = former.clone().run_ui(raw(), |ui| {
                        old_passes += 1;
                        former_chart(ui, r, metric, &old_work);
                    });
                    let b = current.clone().run_ui(raw(), |ui| {
                        new_passes += 1;
                        chart(ui, r, metric);
                    });
                    assert_eq!(old_work.get(), old_passes * (former_count(r.up.len()) + former_count(r.down.len())));
                    assert_eq!(
                        RHEOLOGY_PLOT_POINTS.with(std::cell::Cell::get),
                        new_passes * (current_count(r.up.len()) + current_count(r.down.len()))
                    );
                    assert_eq!(a.shapes, b.shapes, "exact native chart/labels and ordered shapes");
                    let mut old_marks = Vec::new();
                    let mut new_marks = Vec::new();
                    for shape in &a.shapes {
                        marks(&shape.shape, &mut old_marks);
                    }
                    for shape in &b.shapes {
                        marks(&shape.shape, &mut new_marks);
                    }
                    assert_eq!(
                        old_marks.len(),
                        r.up.len() + r.up.len().saturating_sub(1) + r.down.len() + r.down.len().saturating_sub(1)
                    );
                    assert_eq!(old_marks.len(), new_marks.len());
                    for (a, b) in old_marks.iter().zip(&new_marks) {
                        match (a, b) {
                            (
                                Shape::LineSegment { points: a, stroke: sa },
                                Shape::LineSegment { points: b, stroke: sb },
                            ) => {
                                assert_eq!((*a).map(bits), (*b).map(bits));
                                assert_eq!(sa, sb);
                            }
                            (Shape::Circle(a), Shape::Circle(b)) => {
                                assert_eq!(bits(a.center), bits(b.center));
                                assert_eq!(a.radius.to_bits(), b.radius.to_bits());
                                assert_eq!(a.fill, b.fill);
                                assert_eq!(a.stroke, b.stroke);
                            }
                            _ => panic!("same former shape kind and order"),
                        }
                    }
                    let a_jobs = former.tessellate(a.shapes, a.pixels_per_point);
                    let b_jobs = current.tessellate(b.shapes, b.pixels_per_point);
                    assert!(!a_jobs.is_empty());
                    assert_eq!(a_jobs.len(), b_jobs.len());
                    for (a, b) in a_jobs.iter().zip(&b_jobs) {
                        assert_eq!(a.clip_rect, b.clip_rect);
                        let (egui::epaint::Primitive::Mesh(a), egui::epaint::Primitive::Mesh(b)) =
                            (&a.primitive, &b.primitive)
                        else {
                            panic!("actual rheology plots use ordinary meshes");
                        };
                        assert_eq!(a.texture_id, b.texture_id);
                        assert_eq!(a.indices, b.indices);
                        assert_eq!(a.vertices, b.vertices);
                    }
                }
            }
            assert_eq!(*r, original, "drawing cannot change the protocol, branch samples or receipts");
        }
        assert_eq!((former_count(33) * 2, current_count(33) * 2), (194, 66));
        assert_eq!((former_count(5) * 2, current_count(5) * 2), (26, 10));

        // Actual complete page uses the admitted loop, not the current
        // draft or independent manual state. Refusal retains exact old
        // results; loading a new material retires the chart.
        let ctx = Context::default();
        crate::look::install_fonts_now(&ctx);
        let mut panel = LoadedRheologyPanel::try_new().unwrap();
        let mut time = 0.;
        let mut frame = |panel: &mut LoadedRheologyPanel| {
            time += 1. / 60.;
            let mut passes = 0;
            RHEOLOGY_PLOT_POINTS.with(|work| work.set(0));
            let _ = ctx.clone().run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000., 2000.))),
                    time: Some(time),
                    ..Default::default()
                },
                |ui| {
                    passes += 1;
                    panel.show(ui);
                },
            );
            let expected = panel.loop_result.as_ref().map_or(0, |r| r.up.len() + r.down.len());
            assert_eq!(RHEOLOGY_PLOT_POINTS.with(std::cell::Cell::get), passes * expected);
        };
        frame(&mut panel);
        panel.protocol.levels = rheo::MAX_LEVELS;
        panel.run_loop();
        let original = panel.loop_result.clone().unwrap();
        assert_eq!(original.up.len(), 33);
        for metric in Metric::ALL {
            panel.metric = metric;
            frame(&mut panel);
            frame(&mut panel);
            assert_eq!(panel.loop_result.as_ref(), Some(&original));
        }
        panel.hold(rheo::ONE);
        panel.protocol.peak = 1; // invalid smaller than loaded intervals
        panel.run_loop();
        frame(&mut panel);
        assert_eq!(panel.loop_result.as_ref(), Some(&original));
        panel.protocol = Protocol::default();
        panel.run_loop();
        frame(&mut panel);
        assert_eq!(panel.loop_result.as_ref().unwrap().up.len(), 5);
        panel.load();
        frame(&mut panel);
        assert!(panel.loop_result.is_none());
    }

    #[test]
    fn actual_rheology_panel_native_click_hold_rest_loop_refusal_and_frozen_inputs() {
        let mut panel = LoadedRheologyPanel::try_new().unwrap();
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(820., 1600.));
        let mut time = 0.;
        let mut run = |panel: &mut LoadedRheologyPanel, events: Vec<egui::Event>| {
            time += 1. / 60.;
            let mut output = ctx.run_ui(
                egui::RawInput { screen_rect: Some(screen), time: Some(time), events, ..Default::default() },
                |ui| panel.show(ui),
            );
            // This input-only fixture intentionally has no GPU painter.
            output.textures_delta.clear();
            assert!(!output.shapes.is_empty());
        };
        let click = |panel: &mut LoadedRheologyPanel,
                     which: fn(&LoadedRheologyPanel) -> Option<Rect>,
                     run: &mut dyn FnMut(&mut LoadedRheologyPanel, Vec<egui::Event>)| {
            let at = which(panel).unwrap().center();
            let pointer = |pressed| egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            run(panel, vec![egui::Event::PointerMoved(at)]);
            run(panel, vec![pointer(true)]);
            run(panel, vec![pointer(false)]);
        };
        run(&mut panel, vec![]);
        run(&mut panel, vec![]);
        let initial = panel.manual;
        click(&mut panel, |p| p.hold_rect, &mut run);
        assert!((panel.manual.point().structure - 0.2637367291665506).abs() < 2e-12);
        click(&mut panel, |p| p.rest_rect, &mut run);
        assert!((panel.manual.point().structure - 0.7291438793707323).abs() < 2e-12);
        assert_eq!(panel.manual.point().stress, 0.);
        let manual = panel.manual;
        click(&mut panel, |p| p.run_rect, &mut run);
        assert_eq!(panel.manual, manual);
        let loop_before = panel.loop_result.clone().unwrap();
        assert!((loop_before.signed_stress_gap - 0.6168508134282036).abs() < 2e-12);
        panel.protocol.peak = 1;
        run(&mut panel, vec![]);
        click(&mut panel, |p| p.run_rect, &mut run);
        assert_eq!(panel.loop_result.as_ref(), Some(&loop_before));
        assert!(panel.status.as_deref().unwrap().contains("Previous hysteresis study unchanged"));
        panel.draft.eta_structured = rheo::MIN_VISCOSITY;
        run(&mut panel, vec![]);
        click(&mut panel, |p| p.load_rect, &mut run);
        assert_eq!(panel.manual, manual);
        assert_eq!(panel.loop_result.as_ref(), Some(&loop_before));
        assert!(panel.status.as_deref().unwrap().contains("Loaded material and studies unchanged"));
        click(&mut panel, |p| p.reset_rect, &mut run);
        assert_eq!(panel.manual, initial);
        assert_eq!(panel.loop_result.as_ref(), Some(&loop_before));
        panel.draft = Material { breakdown: 0, ..Material::default() };
        panel.protocol = Protocol::default();
        run(&mut panel, vec![]);
        click(&mut panel, |p| p.load_rect, &mut run);
        assert!(panel.loop_result.is_none());
        click(&mut panel, |p| p.hold_rect, &mut run);
        assert_eq!(panel.manual.point().structure, 1.);
        click(&mut panel, |p| p.run_rect, &mut run);
        assert_eq!(panel.loop_result.as_ref().unwrap().signed_stress_gap, 0.);
    }
}
