//! The native UI owns only a transient virtual homogeneous strip. It never
//! sees the painting's CanvasSession, wet material, age book, brush or ICC.
use egui::{Color32, Rect, Sense, Ui, pos2, vec2};
use menrva_core::{
    paint_film_lab::sag::{self, Cell, Rates, Report, Strip},
    tr,
};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum Pattern {
    #[default]
    NearPatch,
    FarPatch,
    Uniform,
    TwinRidges,
    FixedIsland,
}
impl Pattern {
    const ALL: [Self; 5] = [Self::NearPatch, Self::FarPatch, Self::Uniform, Self::TwinRidges, Self::FixedIsland];
    fn label(self) -> &'static str {
        match self {
            Self::NearPatch => tr("Patch at first row"),
            Self::FarPatch => tr("Patch at last row"),
            Self::Uniform => tr("Uniform film"),
            Self::TwinRidges => tr("Two ridges"),
            Self::FixedIsland => tr("Patch & fixed island"),
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Draft {
    rows: u32,
    mobile: u32,
    fixed: u32,
    pattern: Pattern,
}
impl Default for Draft {
    fn default() -> Self {
        Self { rows: 12, mobile: sag::HEIGHT, fixed: 0, pattern: Pattern::NearPatch }
    }
}
impl Draft {
    fn load(self) -> Result<Strip, sag::Error> {
        let n = self.rows as usize;
        if !(3..=32).contains(&n) {
            return Err(sag::Error::Extent);
        }
        let mut cells = Vec::with_capacity(n);
        for i in 0..n {
            let loaded = match self.pattern {
                Pattern::NearPatch | Pattern::FixedIsland => i == 0,
                Pattern::FarPatch => i == n - 1,
                Pattern::Uniform => true,
                Pattern::TwinRidges => i == n / 4 || i == 3 * n / 4,
            };
            let fixed =
                if self.pattern == Pattern::FixedIsland { if i == n / 2 { self.fixed } else { 0 } } else { self.fixed };
            cells.push(Cell::new(if loaded { self.mobile } else { 0 }, fixed)?);
        }
        Strip::new(cells)
    }
}

/// The built-in example is admitted by the same checked core constructor as user drafts.
pub(super) struct SagPanel(Result<LoadedSagPanel, sag::Error>);

impl Default for SagPanel {
    fn default() -> Self {
        Self(LoadedSagPanel::try_new())
    }
}

impl SagPanel {
    pub(super) fn show(&mut self, ui: &mut Ui) {
        match &mut self.0 {
            Ok(panel) => panel.show(ui),
            Err(error) => {
                ui.colored_label(ui.visuals().warn_fg_color, error.to_string());
            }
        }
    }
}

struct LoadedSagPanel {
    draft: Draft,
    loaded: Draft,
    initial: Strip,
    current: Strip,
    rates: Rates,
    last: Option<Report>,
    status: Option<String>,
    #[cfg(test)]
    step_rect: Option<Rect>,
    #[cfg(test)]
    load_rect: Option<Rect>,
    #[cfg(test)]
    reset_rect: Option<Rect>,
}
impl LoadedSagPanel {
    fn try_new() -> Result<Self, sag::Error> {
        let draft = Draft::default();
        let initial = draft.load()?;
        Ok(Self {
            draft,
            loaded: draft,
            current: initial.clone(),
            initial,
            rates: Rates::default(),
            last: None,
            status: None,
            #[cfg(test)]
            step_rect: None,
            #[cfg(test)]
            load_rect: None,
            #[cfg(test)]
            reset_rect: None,
        })
    }
}
impl LoadedSagPanel {
    fn load(&mut self) {
        match self.draft.load() {
            Ok(initial) => {
                self.current = initial.clone();
                self.initial = initial;
                self.loaded = self.draft;
                self.last = None;
                self.status = Some(tr("Loaded a new virtual strip. Nothing was applied to the painting.").into());
            }
            Err(e) => self.status = Some(format!("{}: {e}", tr("No virtual strip changed"))),
        }
    }
    fn step(&mut self, pulses: u32) {
        match self.current.advance(self.rates, pulses) {
            Ok(r) => {
                self.last = Some(r);
                self.status = None;
            }
            Err(e) => self.status = Some(format!("{}: {e}", tr("No virtual pulse applied"))),
        }
    }
    fn reset(&mut self) {
        self.current = self.initial.clone();
        self.last = None;
        self.status = None;
    }
    fn show(&mut self, ui: &mut Ui) {
        ui.strong(tr("Inclined film sag"));
        ui.small(tr("One homogeneous virtual mixture on a closed, flat-supported strip. Gravity can move yielded mobile volume; fixed material never moves. No real hours, pigment, chemical aging, surface-tension or viscosity calibration. Nothing is applied to the artwork."));
        ui.separator();
        ui.strong(tr("Initial strip draft"));
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Profile"));
            for pattern in Pattern::ALL {
                ui.selectable_value(&mut self.draft.pattern, pattern, pattern.label());
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Rows"));
            ui.add(egui::DragValue::new(&mut self.draft.rows).range(3..=32));
            ui.label(tr("Mobile height"));
            ui.add(egui::DragValue::new(&mut self.draft.mobile).range(0..=sag::HEIGHT).speed(16));
            ui.label(if self.draft.pattern == Pattern::FixedIsland {
                tr("Fixed island height")
            } else {
                tr("Fixed underlay")
            });
            ui.add(egui::DragValue::new(&mut self.draft.fixed).range(0..=sag::HEIGHT).speed(16));
        });
        ui.horizontal_wrapped(|ui| {
            let load = ui.button(tr("Load virtual strip"));
            #[cfg(test)]
            {
                self.load_rect = Some(load.rect);
            }
            if load.clicked() {
                self.load();
            }
            let reset = ui.button(tr("Reset to loaded strip"));
            #[cfg(test)]
            {
                self.reset_rect = Some(reset.rect);
            }
            if reset.clicked() {
                self.reset();
            }
        });
        if self.draft != self.loaded {
            ui.small(tr("Draft changed; press Load to replace the virtual strip explicitly."));
        }
        ui.small(format!(
            "{} {} · {}",
            tr("Combined virtual height limit per cell"),
            sag::HEIGHT,
            tr("Refuse an overfilled setup; neither load nor advance silently clamps it.")
        ));
        ui.separator();
        ui.strong(tr("Next explicit pulse controls"));
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Signed inclination (sine × 1024)"));
            ui.add(egui::DragValue::new(&mut self.rates.incline).range(-(sag::ONE as i16)..=sag::ONE as i16).speed(4));
            let angle = (f64::from(self.rates.incline) / f64::from(sag::ONE)).asin().to_degrees();
            ui.monospace(format!("{angle:+.1}°"));
            if ui.small_button(tr("Horizontal")).clicked() {
                self.rates.incline = 0;
            }
            if ui.small_button(tr("Vertical down")).clicked() {
                self.rates.incline = sag::ONE as i16;
            }
            if ui.small_button(tr("Vertical up")).clicked() {
                self.rates.incline = -(sag::ONE as i16);
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Virtual yield resistance × 1024"));
            ui.add(egui::DragValue::new(&mut self.rates.yield_stress).range(0..=sag::ONE).speed(4));
            ui.label(tr("Step coefficient × 1024"));
            ui.add(egui::DragValue::new(&mut self.rates.step).range(0..=sag::MAX_STEP).speed(2));
        });
        ui.small(format!(
            "Y = {:.4} · C = {:.4} · {}",
            f64::from(self.rates.yield_stress) / f64::from(sag::ONE),
            f64::from(self.rates.step) / f64::from(sag::ONE),
            tr("C is bounded below one third. Controls affect only subsequent requested pulses.")
        ));
        ui.horizontal_wrapped(|ui| {
            let button = ui.button(tr("Advance 1 pulse"));
            #[cfg(test)]
            {
                self.step_rect = Some(button.rect);
            }
            if button.clicked() {
                self.step(1);
            }
            if ui.button(tr("Advance 16 pulses")).clicked() {
                self.step(16);
            }
            if ui.button(tr("Advance 64 pulses")).clicked() {
                self.step(64);
            }
            ui.monospace(format!("{} {} / {}", tr("Pulses"), self.current.pulses(), sag::MAX_PULSES));
        });
        if let Some(status) = &self.status {
            ui.label(status);
        }
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            ui.colored_label(FIXED, tr("Fixed stock"));
            ui.colored_label(MOBILE, tr("Mobile stock"));
        });
        ui.small(tr("Each row is one numerical cell. Positive inclination moves toward the last row; negative reverses it. Both ends retain stock; a filled receiver cannot lend room from its outgoing flux."));
        ui.horizontal_wrapped(|ui| {
            graph(ui, tr("Loaded strip"), &self.initial);
            graph(ui, tr("Current strip"), &self.current);
        });
        let total = self.current.inventory();
        ui.monospace(format!("{} {} · {} {}", tr("Mobile units"), total.mobile, tr("Fixed units"), total.fixed));
        let center = |strip: &Strip| {
            strip.mobile_centroid().map_or_else(|| tr("undefined").to_owned(), |c| format!("{:.3}", c + 1.))
        };
        ui.label(format!("{} {} → {}", tr("Mobile centroid row"), center(&self.initial), center(&self.current)));
        if let Some(r) = self.last {
            ui.label(format!(
                "{} {} · {} {} · {} {}",
                tr("Last offered units"),
                r.requested,
                tr("Moved"),
                r.moved,
                tr("Retained by space / closed end"),
                r.blocked
            ));
            ui.small(format!(
                "{} {} · {} {} · {} {:+}",
                tr("Yielded cell-pulses"),
                r.yielded_cell_pulses,
                tr("Moving face-pulses"),
                r.flowing_face_pulses,
                tr("Signed mobile moment change"),
                r.signed_moment
            ));
        }
    }
}
const FIXED: Color32 = Color32::from_rgb(118, 135, 157);
const MOBILE: Color32 = Color32::from_rgb(218, 158, 88);
fn graph(ui: &mut Ui, label: &str, strip: &Strip) {
    ui.vertical(|ui| {
        ui.strong(label);
        let available = ui.available_width();
        let width = if available.is_nan() { 176. } else { available.clamp(1., 176.) };
        let row = 12.;
        let (r, response) = ui.allocate_exact_size(vec2(width, row * strip.cells().len() as f32), Sense::hover());
        let painter = ui.painter();
        for (i, &cell) in strip.cells().iter().enumerate() {
            let y = r.top() + row * i as f32;
            let b = Rect::from_min_max(pos2(r.left(), y), pos2(r.right(), y + row - 1.));
            painter.rect_filled(b, 0., ui.visuals().extreme_bg_color);
            let fixed = width * cell.fixed() as f32 / sag::HEIGHT as f32;
            let mobile = width * cell.mobile() as f32 / sag::HEIGHT as f32;
            if fixed > 0. {
                painter.rect_filled(Rect::from_min_max(b.min, pos2(b.left() + fixed, b.bottom())), 0., FIXED);
            }
            if mobile > 0. {
                painter.rect_filled(
                    Rect::from_min_max(
                        pos2(b.left() + fixed, b.top()),
                        pos2((b.left() + fixed + mobile).min(b.right()), b.bottom()),
                    ),
                    0.,
                    MOBILE,
                );
            }
        }
        if let Some(p) = response.hover_pos() {
            let i = ((p.y - r.top()) / row).floor().max(0.) as usize;
            if let Some(c) = strip.cells().get(i) {
                response.on_hover_text(format!(
                    "{} {} · {} {} · {} {}",
                    tr("Row"),
                    i + 1,
                    tr("Fixed"),
                    c.fixed(),
                    tr("Mobile"),
                    c.mobile()
                ));
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn actual_sag_panel_native_click_advances_only_the_virtual_strip_and_refuses_overfill() {
        let mut panel = LoadedSagPanel::try_new().unwrap();
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(820., 1100.));
        let mut time = 0.;
        let mut run = |panel: &mut LoadedSagPanel, events: Vec<egui::Event>| {
            time += 1. / 60.;
            let mut output = ctx.run_ui(
                egui::RawInput { screen_rect: Some(screen), time: Some(time), events, ..Default::default() },
                |ui| panel.show(ui),
            );
            // This input-only fixture intentionally has no GPU painter.
            output.textures_delta.clear();
            assert!(!output.shapes.is_empty());
        };
        run(&mut panel, vec![]);
        let original = panel.initial.clone();
        assert_eq!(panel.current, original);
        let click = |panel: &mut LoadedSagPanel,
                     which: fn(&LoadedSagPanel) -> Option<Rect>,
                     run: &mut dyn FnMut(&mut LoadedSagPanel, Vec<egui::Event>)| {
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
        click(&mut panel, |p| p.step_rect, &mut run);
        assert_eq!(panel.current.pulses(), 1);
        assert_eq!(panel.current.cells()[0].mobile(), 3776);
        assert_eq!(panel.current.cells()[1].mobile(), 320);
        assert_eq!(panel.last.unwrap().moved, 320);
        click(&mut panel, |p| p.step_rect, &mut run);
        assert_eq!(panel.current.pulses(), 2);
        assert_eq!(panel.current.cells()[0].mobile(), 3563);
        assert_eq!(panel.current.cells()[1].mobile(), 533);
        assert_eq!(panel.initial, original);
        let advanced = panel.current.clone();
        panel.draft.mobile = sag::HEIGHT;
        panel.draft.fixed = sag::HEIGHT;
        run(&mut panel, vec![]);
        click(&mut panel, |p| p.load_rect, &mut run);
        assert!(panel.status.as_deref().unwrap().contains("No virtual strip changed"));
        assert_eq!(panel.current, advanced);
        assert_eq!(panel.initial, original);
        panel.draft.mobile = 2048;
        panel.draft.fixed = 512;
        panel.draft.pattern = Pattern::TwinRidges;
        run(&mut panel, vec![]);
        click(&mut panel, |p| p.load_rect, &mut run);
        assert_eq!(panel.current.inventory(), sag::Inventory { mobile: 4096, fixed: 12 * 512 });
        let loaded = panel.current.clone();
        assert_eq!(panel.current.pulses(), 0);
        panel.rates.incline = 0;
        run(&mut panel, vec![]);
        click(&mut panel, |p| p.step_rect, &mut run);
        assert_eq!(panel.current.cells(), loaded.cells());
        assert_eq!(panel.current.pulses(), 1);
        assert_eq!(panel.last.unwrap().moved, 0);
        click(&mut panel, |p| p.reset_rect, &mut run);
        assert_eq!(panel.current, loaded);
    }
}
