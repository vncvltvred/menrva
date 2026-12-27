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

pub(super) struct RheologyPanel {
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
impl Default for RheologyPanel {
    fn default() -> Self {
        let draft = Material::default();
        Self {
            draft,
            manual: Sample::new(draft).expect("bounded rheology example"),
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
        }
    }
}
impl RheologyPanel {
    #[cfg(test)]
    pub(super) fn evidence(&self) -> (Sample, Option<LoopReport>) {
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
    pub(super) fn show(&mut self, ui: &mut Ui) {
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
            let a = result.up[i];
            let b = result.down[i];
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
            if let Some(r) = result.recovered {
                ui.label(format!(
                    "{} λ {:.8} → {:.8} · η {:.6} → {:.6}",
                    tr("After final rest (outside loop)"),
                    result.down[0].structure,
                    r.structure,
                    result.down[0].viscosity,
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
    fn actual_rheology_panel_native_click_hold_rest_loop_refusal_and_frozen_inputs() {
        let mut panel = RheologyPanel::default();
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(820., 1600.));
        let mut time = 0.;
        let mut run = |panel: &mut RheologyPanel, events: Vec<egui::Event>| {
            time += 1. / 60.;
            let mut output = ctx.run_ui(
                egui::RawInput { screen_rect: Some(screen), time: Some(time), events, ..Default::default() },
                |ui| panel.show(ui),
            );
            // This input-only fixture intentionally has no GPU painter.
            output.textures_delta.clear();
            assert!(!output.shapes.is_empty());
        };
        let click = |panel: &mut RheologyPanel,
                     which: fn(&RheologyPanel) -> Option<Rect>,
                     run: &mut dyn FnMut(&mut RheologyPanel, Vec<egui::Event>)| {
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
