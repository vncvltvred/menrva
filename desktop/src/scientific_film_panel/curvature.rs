//! Detached Paint Film Lab experiment. Neither actual canvas material,
//! artwork selection, brush, file owner nor wall time can enter.
use egui::{Color32, Rect, Sense, Stroke, Ui, pos2, vec2};
use menrva_core::{
    paint_film_lab::curvature::{self as lab, Cell, Grid, Parameters, Study},
    tr,
};

const SIDE: usize = 9;
const FIXED: Color32 = Color32::from_rgb(118, 135, 157);
const MOBILE: Color32 = Color32::from_rgb(218, 158, 88);
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Pattern {
    #[default]
    Checkerboard,
    Step,
    Ridge,
    TDomain,
    Uniform,
}
impl Pattern {
    const ALL: [Self; 5] = [Self::Checkerboard, Self::Step, Self::Ridge, Self::TDomain, Self::Uniform];
    fn name(self) -> &'static str {
        match self {
            Self::Checkerboard => tr("Checkerboard"),
            Self::Step => tr("Height step"),
            Self::Ridge => tr("Ridge & fixed island"),
            Self::TDomain => tr("Closed T-shaped domain"),
            Self::Uniform => tr("Uniform film"),
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Draft {
    pattern: Pattern,
    peak: u16,
    base: u16,
    fixed: u16,
    parameters: Parameters,
}
impl Default for Draft {
    fn default() -> Self {
        Self { pattern: Pattern::Checkerboard, peak: 5000, base: 1500, fixed: 1200, parameters: Parameters::default() }
    }
}
impl Draft {
    fn grid(self) -> Result<Grid, lab::Error> {
        let mut cells = Vec::with_capacity(SIDE * SIDE);
        let mut domain = Vec::with_capacity(SIDE * SIDE);
        for y in 0..SIDE {
            for x in 0..SIDE {
                let raised = match self.pattern {
                    Pattern::Checkerboard => (x + y) % 2 == 0,
                    Pattern::Step => x < SIDE / 2,
                    Pattern::Ridge => x == SIDE / 2,
                    Pattern::TDomain => y < 3 && x < SIDE / 2,
                    Pattern::Uniform => false,
                };
                let allowed = self.pattern != Pattern::TDomain || y < 3 || x.abs_diff(SIDE / 2) <= 1;
                let height = if raised { self.peak } else { self.base };
                let underlay =
                    if self.pattern == Pattern::Ridge && !(x.abs_diff(SIDE / 2) <= 1 && y.abs_diff(SIDE / 2) <= 1) {
                        0
                    } else {
                        self.fixed
                    };
                // Two illustrative stocks, not measured colors or actual
                // paint recipes. Every category is tracked independently.
                let mut mobile = [0; lab::CHANNELS];
                if raised {
                    mobile[0] = height / 3;
                } else {
                    mobile[2] = height / 3;
                }
                mobile[4] = height - height / 3;
                let mut fixed = [0; lab::CHANNELS];
                fixed[1] = underlay / 2;
                fixed[4] = underlay - underlay / 2;
                cells.push(Cell::new(mobile, fixed)?);
                domain.push(allowed);
            }
        }
        Grid::new(SIDE, SIDE, cells, domain)
    }
}

struct Loaded {
    draft: Draft,
    initial: Grid,
    study: Study,
}

pub(super) struct CurvaturePanel {
    draft: Draft,
    loaded: Option<Loaded>,
    requested: u16,
    notice: Option<String>,
    #[cfg(test)]
    apply_rect: Option<Rect>,
    #[cfg(test)]
    next_rect: Option<Rect>,
    #[cfg(test)]
    previous_rect: Option<Rect>,
    #[cfg(test)]
    reset_rect: Option<Rect>,
}
impl Default for CurvaturePanel {
    fn default() -> Self {
        let mut panel = Self {
            draft: Draft::default(),
            loaded: None,
            requested: 0,
            notice: None,
            #[cfg(test)]
            apply_rect: None,
            #[cfg(test)]
            next_rect: None,
            #[cfg(test)]
            previous_rect: None,
            #[cfg(test)]
            reset_rect: None,
        };
        panel.load();
        panel
    }
}
impl CurvaturePanel {
    fn load(&mut self) {
        let result = (|| {
            let initial = self.draft.grid()?;
            let study = initial.relax(self.draft.parameters, self.requested)?;
            Ok::<_, lab::Error>((initial, study))
        })();
        match result {
            Ok((initial, study)) => {
                self.loaded = Some(Loaded { draft: self.draft, initial, study });
                self.notice = None;
            }
            Err(e) => self.notice = Some(format!("{}: {e}", tr("No virtual study changed"))),
        }
    }
    fn replay_loaded(&mut self, n: u16) {
        let Some(loaded) = &mut self.loaded else { return };
        match loaded.initial.relax(loaded.draft.parameters, n) {
            Ok(study) => {
                loaded.study = study;
                self.requested = n;
                self.notice = None;
            }
            Err(e) => self.notice = Some(format!("{}: {e}", tr("No virtual study changed"))),
        }
    }
    #[cfg(test)]
    pub(super) fn evidence(&self) -> Option<(Grid, Parameters, Study)> {
        let loaded = self.loaded.as_ref()?;
        Some((loaded.initial.clone(), loaded.draft.parameters, loaded.study.clone()))
    }
    pub(super) fn show(&mut self, ui: &mut Ui) {
        ui.strong(tr("Curvature-energy relaxation"));
        ui.small(tr("Closed, hypothetical integer stock cells. Curved relief may transfer mobile stock across a neighboring face even at equal local heights. Fixed stock never moves; every accepted transfer reduces the chosen discrete energy. No physical time, surface tension, viscosity, actual pigments or chemical calibration."));
        ui.small(tr("Every step is calculated from the loaded virtual seed. Returning to an earlier sweep exactly replays that seed; it does not reverse physical dissipation."));
        ui.separator();
        ui.strong(tr("Virtual sample draft"));
        ui.horizontal_wrapped(|ui| {
            for pattern in Pattern::ALL {
                ui.selectable_value(&mut self.draft.pattern, pattern, pattern.name());
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Raised mobile height"));
            ui.add(egui::DragValue::new(&mut self.draft.peak).range(0..=lab::CELL_CAP as u16).speed(32));
            ui.label(tr("Base mobile height"));
            ui.add(egui::DragValue::new(&mut self.draft.base).range(0..=lab::CELL_CAP as u16).speed(32));
            ui.label(tr("Fixed support height"));
            ui.add(egui::DragValue::new(&mut self.draft.fixed).range(0..=lab::CELL_CAP as u16).speed(32));
        });
        ui.small(format!("{} {}", tr("Combined virtual height limit per cell"), lab::CELL_CAP));
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Curvature energy weight γ"));
            ui.add(egui::DragValue::new(&mut self.draft.parameters.surface).range(0..=lab::MAX_WEIGHT));
            ui.label(tr("Mobile uniformity weight η"));
            ui.add(egui::DragValue::new(&mut self.draft.parameters.regularization).range(0..=lab::MAX_WEIGHT));
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Transfer resistance R"));
            ui.add(egui::DragValue::new(&mut self.draft.parameters.resistance).range(0..=lab::MAX_WEIGHT));
            ui.label(tr("Virtual transfer threshold Y"));
            ui.add(egui::DragValue::new(&mut self.draft.parameters.barrier).range(0..=lab::MAX_BARRIER).speed(32));
            ui.label(tr("Maximum units per face"));
            ui.add(egui::DragValue::new(&mut self.draft.parameters.max_face).range(0..=lab::CELL_CAP as u16).speed(4));
        });
        ui.small(tr("η is an optional numerical mobile-height penalty, not gravity or chemistry. R and Y penalize candidate transfers; setting zero face units disables motion. Integer ties keep the smaller transfer, with zero preferred."));
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Replay draft to model sweep"));
            ui.add(egui::DragValue::new(&mut self.requested).range(0..=lab::MAX_SWEEPS));
            let apply = ui.button(tr("Load / replay draft"));
            #[cfg(test)]
            {
                self.apply_rect = Some(apply.rect);
            }
            if apply.clicked() {
                self.load();
            }
        });
        let Some(loaded) = &self.loaded else {
            if let Some(message) = &self.notice {
                ui.label(message);
            }
            return;
        };
        if self.draft != loaded.draft {
            ui.small(tr(
                "Draft changed; load explicitly. The current result and sweep controls still use the loaded sample.",
            ));
        }
        let n = loaded.study.sweeps.len() as u16;
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            let previous = ui.add_enabled(n > 0, egui::Button::new(tr("Return one sweep")));
            #[cfg(test)]
            {
                self.previous_rect = Some(previous.rect);
            }
            if previous.clicked() {
                self.replay_loaded(n - 1);
            }
            let next = ui.add_enabled(n < lab::MAX_SWEEPS, egui::Button::new(tr("Advance one sweep")));
            #[cfg(test)]
            {
                self.next_rect = Some(next.rect);
            }
            if next.clicked() {
                self.replay_loaded(n + 1);
            }
            if ui.add_enabled(n < lab::MAX_SWEEPS, egui::Button::new(tr("Advance eight sweeps"))).clicked() {
                self.replay_loaded((n + 8).min(lab::MAX_SWEEPS));
            }
            let reset = ui.button(tr("Reset loaded example"));
            #[cfg(test)]
            {
                self.reset_rect = Some(reset.rect);
            }
            if reset.clicked() {
                self.replay_loaded(0);
            }
        });
        if let Some(message) = &self.notice {
            ui.label(message);
        }
        let Some(Loaded { draft: loaded, initial, study }) = &self.loaded else { return };
        let n = study.sweeps.len();
        ui.monospace(format!("{} {n}/{} · {}", tr("Loaded sweeps"), lab::MAX_SWEEPS, loaded.pattern.name()));
        let p = loaded.parameters;
        ui.monospace(format!(
            "γ={} η={} R={} Y={} · {} {}",
            p.surface,
            p.regularization,
            p.resistance,
            p.barrier,
            tr("Face cap"),
            p.max_face
        ));
        ui.horizontal_wrapped(|ui| {
            ui.colored_label(FIXED, tr("Fixed stock"));
            ui.colored_label(MOBILE, tr("Mobile stock"));
            ui.weak(tr("Crossed cells lie outside the closed domain"));
        });
        // Identical height scale for both grids. Color is only a legend key.
        let scale = initial.cells().iter().chain(study.after.cells()).map(|c| c.height()).max().unwrap_or(0).max(1);
        ui.horizontal_wrapped(|ui| {
            map(ui, tr("Loaded seed"), initial, scale);
            map(ui, tr("Current replay"), &study.after, scale);
        });
        ui.small(format!(
            "{} 0–{scale} · {}",
            tr("Shared virtual height scale"),
            tr("Color is a stock-category key, not a rendered paint color")
        ));
        let before = initial.inventory();
        let after = study.after.inventory();
        ui.monospace(format!("{} {:?} → {:?}", tr("Mobile category units"), before.mobile, after.mobile));
        ui.monospace(format!("{} {:?} → {:?}", tr("Fixed category units"), before.fixed, after.fixed));
        ui.small(tr("Four illustrative pigment categories and one carrier are conserved independently; masked stock is retained. Each accepted face uses current local stock. A later face may move an earlier arrival within this sweep."));
        ui.separator();
        ui.label(format!("{} {} → {}", tr("Exact discrete energy"), study.initial_energy, study.energy()));
        ui.label(format!("{} {}", tr("Total moved units (all accepted faces)"), study.moved()));
        if let Some(last) = study.sweeps.last() {
            ui.small(format!(
                "{} {} → {} · {} {} · {} {}",
                tr("Last sweep energy"),
                last.energy_before,
                last.energy_after,
                tr("Moved"),
                last.moved,
                tr("Accepted faces"),
                last.faces
            ));
        }
        energy_plot(ui, study);
        ui.small(tr("Graph: energy relative to loaded value by model sweep. Alternating serial face order, not a continuous-time or isotropic flow prediction."));
    }
}
fn map(ui: &mut Ui, label: &str, g: &Grid, scale: u32) {
    ui.vertical(|ui| {
        ui.strong(label);
        let (w, h) = g.size();
        let side = (ui.available_width().clamp(1., 180.) / w as f32).max(0.1);
        let (r, response) = ui.allocate_exact_size(vec2(side * w as f32, side * h as f32), Sense::hover());
        let painter = ui.painter();
        for (i, (c, &writable)) in g.cells().iter().zip(g.writable()).enumerate() {
            let x = r.left() + side * (i % w) as f32;
            let y = r.top() + side * (i / w) as f32;
            let b = Rect::from_min_size(pos2(x, y), vec2((side - 1.).max(0.1), (side - 1.).max(0.1)));
            painter.rect_filled(b, 0., ui.visuals().extreme_bg_color);
            if !writable {
                let stroke = Stroke::new(1., ui.visuals().weak_text_color());
                painter.line_segment([b.left_top(), b.right_bottom()], stroke);
                painter.line_segment([b.right_top(), b.left_bottom()], stroke);
                continue;
            }
            let fixed = b.height() * c.fixed_height() as f32 / scale as f32;
            let mobile = b.height() * c.mobile_height() as f32 / scale as f32;
            if fixed > 0. {
                painter.rect_filled(
                    Rect::from_min_max(pos2(b.left(), b.bottom() - fixed), b.right_bottom()),
                    0.,
                    FIXED,
                );
            }
            if mobile > 0. {
                let y = b.bottom() - fixed;
                painter.rect_filled(
                    Rect::from_min_max(pos2(b.left(), (y - mobile).max(b.top())), pos2(b.right(), y)),
                    0.,
                    MOBILE,
                );
            }
        }
        if let Some(p) = response.hover_pos() {
            let x = ((p.x - r.left()) / side).floor().max(0.) as usize;
            let y = ((p.y - r.top()) / side).floor().max(0.) as usize;
            if x < w && y < h {
                let i = y * w + x;
                let (Some(c), Some(&writable)) = (g.cells().get(i), g.writable().get(i)) else { return };
                response.on_hover_text(format!(
                    "({}, {}) · {} {} · {} {}\n{} {:?}\n{} {:?}\n{}", // i18n: literal
                    x + 1,
                    y + 1,
                    tr("Mobile"),
                    c.mobile_height(),
                    tr("Fixed"),
                    c.fixed_height(),
                    tr("Mobile categories"),
                    c.mobile(),
                    tr("Fixed categories"),
                    c.fixed(),
                    if writable { tr("Inside domain") } else { tr("Outside closed domain") }
                ));
            }
        }
    });
}
fn energy_plot(ui: &mut Ui, s: &Study) {
    let width = ui.available_width().clamp(1., 380.);
    let (r, _) = ui.allocate_exact_size(vec2(width, 54.), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(r, 0., ui.visuals().extreme_bg_color);
    let base = s.initial_energy.max(1) as f64;
    let count = s.sweeps.len().max(1) as f32;
    let color = ui.visuals().text_color();
    let pos = |i: usize, e: u64| {
        pos2(r.left() + r.width() * i as f32 / count, r.bottom() - r.height() * (e as f64 / base).clamp(0., 1.) as f32)
    };
    let mut previous = pos(0, s.initial_energy);
    painter.circle_filled(previous, 1.5, color);
    for (i, row) in s.sweeps.iter().enumerate() {
        let next = pos(i + 1, row.energy_after);
        painter.line_segment([previous, next], Stroke::new(1.5, color));
        previous = next;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_curvature_replay_clicks_return_exact_virtual_study_and_reject_overfill() -> Result<(), &'static str> {
        let mut panel = CurvaturePanel::default();
        let ctx = egui::Context::default();
        let rect = Rect::from_min_size(egui::Pos2::ZERO, vec2(820., 1100.));
        let mut time = 0.;
        let mut run = |panel: &mut CurvaturePanel, events: Vec<egui::Event>| {
            time += 1. / 60.;
            let mut output = ctx.run_ui(
                egui::RawInput { screen_rect: Some(rect), time: Some(time), events, ..Default::default() },
                |ui| panel.show(ui),
            );
            output.textures_delta.clear();
            assert!(!output.shapes.is_empty());
        };
        run(&mut panel, vec![]);
        let original = panel.evidence().ok_or("missing initial study")?;
        let click = |panel: &mut CurvaturePanel,
                     which: fn(&CurvaturePanel) -> Option<Rect>,
                     run: &mut dyn FnMut(&mut CurvaturePanel, Vec<egui::Event>)| {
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
        click(&mut panel, |p| p.next_rect, &mut run);
        let one = panel.evidence().ok_or("missing replay")?;
        assert_eq!(one.2.sweeps.len(), 1);
        assert!(one.2.energy() < one.2.initial_energy && one.2.moved() > 0);
        assert_eq!(one.2.after.inventory(), original.0.inventory());
        click(&mut panel, |p| p.next_rect, &mut run);
        assert_eq!(panel.evidence().map(|(_, _, s)| s.sweeps.len()), Some(2));
        click(&mut panel, |p| p.previous_rect, &mut run);
        assert_eq!(panel.evidence().as_ref(), Some(&one));
        panel.draft.peak = u16::MAX;
        panel.draft.fixed = u16::MAX;
        run(&mut panel, vec![]);
        click(&mut panel, |p| p.apply_rect, &mut run);
        assert!(panel.notice.as_deref().unwrap().contains("No virtual study changed"));
        assert_eq!(panel.evidence().as_ref(), Some(&one));
        click(&mut panel, |p| p.reset_rect, &mut run);
        assert_eq!(panel.evidence(), Some(original));
        panel.draft = Draft { pattern: Pattern::TDomain, ..Draft::default() };
        panel.requested = 3;
        run(&mut panel, vec![]);
        click(&mut panel, |p| p.apply_rect, &mut run);
        let (initial, parameters, study) = panel.evidence().ok_or("missing T-domain study")?;
        assert_eq!(study.sweeps.len(), 3);
        assert!(study.after.writable().iter().any(|&b| !b));
        assert_eq!(study.after.inventory(), initial.inventory());
        assert_eq!(study, initial.relax(parameters, 3).unwrap());
        let current = panel.evidence();
        run(&mut panel, vec![]);
        assert_eq!(panel.evidence(), current, "idle redraw must not advance model time");
        Ok(())
    }
}
