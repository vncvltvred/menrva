//! Detached storage-column experiment. No painting or measured pigment
//! can be reached. The charts distinguish exact virtual stocks, not colors.
use egui::{Color32, Rect, Sense, Stroke, Ui, pos2, vec2};
use menrva_core::{
    paint_film_lab::settling::{self as lab, Column, Rates, Study},
    tr,
};

const PIGMENT: Color32 = Color32::from_rgb(218, 158, 88);
const CARRIER: Color32 = Color32::from_rgb(104, 174, 198);
const CAP: Color32 = Color32::from_rgb(172, 172, 172);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Pattern {
    #[default]
    Uniform,
    Top,
    Bottom,
    Alternating,
}
impl Pattern {
    const ALL: [Self; 4] = [Self::Uniform, Self::Top, Self::Bottom, Self::Alternating];
    fn name(self) -> &'static str {
        match self {
            Self::Uniform => tr("Uniform suspension"),
            Self::Top => tr("Pigment-rich upper band"),
            Self::Bottom => tr("Pigment-rich lower band"),
            Self::Alternating => tr("Alternating layers"),
        }
    }
    fn has_band(self) -> bool {
        matches!(self, Self::Top | Self::Bottom)
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Draft {
    count: u16,
    pattern: Pattern,
    band: u16,
    rich: u16,
    other: u16,
    packing: u16,
    rates: Rates,
}
impl Default for Draft {
    fn default() -> Self {
        Self {
            count: 16,
            pattern: Pattern::Uniform,
            band: 4,
            rich: 300,
            other: 0,
            packing: 800,
            rates: Rates::default(),
        }
    }
}
impl Draft {
    fn seed(self) -> Result<Column, lab::Error> {
        let n = usize::from(self.count);
        let band = usize::from(self.band);
        if !(2..=lab::MAX_CELLS).contains(&n) {
            return Err(lab::Error::Extent);
        }
        if self.pattern.has_band() && !(1..n).contains(&band) {
            return Err(lab::Error::Pattern);
        }
        let mut cells = Vec::with_capacity(n);
        for i in 0..n {
            let rich = match self.pattern {
                Pattern::Uniform => true,
                Pattern::Top => i < band,
                Pattern::Bottom => i >= n - band,
                Pattern::Alternating => i % 2 == 0,
            };
            cells.push(if rich { self.rich } else { self.other });
        }
        Column::from_pigment(self.packing, &cells)
    }
}
pub(super) struct SettlingPanel {
    draft: Draft,
    loaded: Draft,
    initial: Column,
    current: Study,
    without_diffusion: Study,
    requested: u16,
    notice: Option<lab::Error>,
    #[cfg(test)]
    buttons: [Option<Rect>; 5],
}
impl Default for SettlingPanel {
    fn default() -> Self {
        let draft = Draft::default();
        let initial = draft.seed().expect("bounded default virtual column"); // i18n: literal
        let current = initial.replay(draft.rates, 0).expect("bounded replay"); // i18n: literal
        let without_diffusion = initial.replay(draft.rates.without_diffusion(), 0).expect("bounded comparison"); // i18n: literal
        Self {
            draft,
            loaded: draft,
            initial,
            current,
            without_diffusion,
            requested: 0,
            notice: None,
            #[cfg(test)]
            buttons: [None; 5],
        }
    }
}
impl SettlingPanel {
    fn pair(seed: &Column, rates: Rates, pulses: u16) -> Result<(Study, Study), lab::Error> {
        Ok((seed.replay(rates, pulses)?, seed.replay(rates.without_diffusion(), pulses)?))
    }
    fn load(&mut self) {
        let result = (|| {
            let initial = self.draft.seed()?;
            let (current, comparator) = Self::pair(&initial, self.draft.rates, self.requested)?;
            Ok::<_, lab::Error>((initial, current, comparator))
        })();
        match result {
            Ok((initial, current, comparator)) => {
                self.initial = initial;
                self.current = current;
                self.without_diffusion = comparator;
                self.loaded = self.draft;
                self.notice = None;
            }
            Err(e) => self.notice = Some(e),
        }
    }
    fn replay_loaded(&mut self, pulses: u16) {
        match Self::pair(&self.initial, self.loaded.rates, pulses) {
            Ok((current, comparator)) => {
                self.current = current;
                self.without_diffusion = comparator;
                self.requested = pulses;
                self.notice = None;
            }
            Err(e) => self.notice = Some(e),
        }
    }
    #[cfg(test)]
    pub(super) fn button_rect(&self, n: usize) -> Option<Rect> {
        self.buttons[n]
    }
    #[cfg(test)]
    pub(super) fn evidence(&self) -> (Column, Rates, Study, Study) {
        (self.initial.clone(), self.loaded.rates, self.current.clone(), self.without_diffusion.clone())
    }

    pub(super) fn show(&mut self, ui: &mut Ui) {
        ui.strong(tr("Pigment settling · storage column"));
        ui.small(tr("Explore downward segregation, optional concentration-gradient diffusion and equal oppositely directed carrier displacement. Equal-volume, closed virtual cells retain their separate pigment and carrier stocks. No real paint formulation, elapsed storage time, physical sedimentation rate or artwork change."));
        ui.separator();
        ui.strong(tr("Virtual column draft"));
        ui.horizontal_wrapped(|ui| {
            for p in Pattern::ALL {
                ui.selectable_value(&mut self.draft.pattern, p, p.name());
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Cells"));
            ui.add(egui::DragValue::new(&mut self.draft.count).range(2..=lab::MAX_CELLS as u16));
            ui.add_enabled_ui(self.draft.pattern.has_band(), |ui| {
                ui.label(tr("Band height (cells)"));
                ui.add(egui::DragValue::new(&mut self.draft.band).range(1..=lab::MAX_CELLS as u16 - 1));
            });
            ui.label(tr("Packing cap"));
            ui.add(egui::DragValue::new(&mut self.draft.packing).range(0..=lab::ONE).speed(4));
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Pigment in rich cells"));
            ui.add(egui::DragValue::new(&mut self.draft.rich).range(0..=lab::ONE).speed(4));
            ui.add_enabled_ui(self.draft.pattern != Pattern::Uniform, |ui| {
                ui.label(tr("Pigment in other cells"));
                ui.add(egui::DragValue::new(&mut self.draft.other).range(0..=lab::ONE).speed(4));
            });
        });
        ui.small(tr("Each cell contains exactly 1024 virtual volume units. Initial carrier fills the remainder; every accepted pigment exchange transports the same carrier volume oppositely. A loaded packing cap must not be exceeded. Invalid drafts are refused, not clamped."));
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Downward settling response"));
            ui.add(egui::DragValue::new(&mut self.draft.rates.settling).range(0..=lab::ONE).speed(4));
            ui.label(tr("Virtual hindrance exponent"));
            ui.add(egui::DragValue::new(&mut self.draft.rates.hindrance).range(0..=lab::MAX_HINDRANCE));
            ui.label(tr("Independent diffusion"));
            ui.add(egui::DragValue::new(&mut self.draft.rates.diffusion).range(0..=lab::MAX_DIFFUSION).speed(4));
        });
        ui.small(tr("Exponent zero removes the virtual concentration slowdown. The alternative exponents are illustrative integer powers, not fitted Richardson–Zaki values. A settling response of zero isolates diffusion, whose zero weight disables it entirely."));
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Replay draft to model pulse"));
            ui.add(egui::DragValue::new(&mut self.requested).range(0..=lab::MAX_PULSES));
            let load = ui.button(tr("Load / replay column draft"));
            #[cfg(test)]
            {
                self.buttons[0] = Some(load.rect);
            }
            if load.clicked() {
                self.load();
            }
        });
        if self.draft != self.loaded {
            ui.small(tr(
                "Draft changed; load explicitly. Both columns still use the original loaded sample and rates.",
            ));
        }
        ui.separator();
        let n = self.current.receipts.len() as u16;
        ui.horizontal_wrapped(|ui| {
            let previous = ui.add_enabled(n > 0, egui::Button::new(tr("Return one pulse")));
            #[cfg(test)]
            {
                self.buttons[2] = Some(previous.rect);
            }
            if previous.clicked() {
                self.replay_loaded(n - 1);
            }
            let next = ui.add_enabled(n < lab::MAX_PULSES, egui::Button::new(tr("Advance one pulse")));
            #[cfg(test)]
            {
                self.buttons[1] = Some(next.rect);
            }
            if next.clicked() {
                self.replay_loaded(n + 1);
            }
            let eight = ui.add_enabled(n < lab::MAX_PULSES, egui::Button::new(tr("Advance eight pulses")));
            #[cfg(test)]
            {
                self.buttons[3] = Some(eight.rect);
            }
            if eight.clicked() {
                self.replay_loaded((n + 8).min(lab::MAX_PULSES));
            }
            let reset = ui.button(tr("Reset loaded column"));
            #[cfg(test)]
            {
                self.buttons[4] = Some(reset.rect);
            }
            if reset.clicked() {
                self.replay_loaded(0);
            }
        });
        if let Some(error) = self.notice {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                format!("{}: {}", tr("No virtual column changed"), error_label(error)),
            );
        }
        let n = self.current.receipts.len();
        let rates = self.loaded.rates;
        ui.monospace(format!(
            "{} {n}/{} · {} · {} {}",
            tr("Loaded pulses"),
            lab::MAX_PULSES,
            self.loaded.pattern.name(),
            tr("Packing cap"),
            self.initial.packing()
        ));
        ui.monospace(format!(
            "{} {} · {} {} · {} {}",
            tr("Virtual settling"),
            rates.settling,
            tr("Hindrance"),
            rates.hindrance,
            tr("Diffusion"),
            rates.diffusion
        ));
        ui.small(tr("The comparator always replays the exact same loaded sample with diffusion alone disabled, not a new or manually altered composition."));
        ui.horizontal_wrapped(|ui| {
            ui.colored_label(PIGMENT, tr("Pigment stock"));
            ui.colored_label(CARRIER, tr("Carrier stock"));
            ui.colored_label(CAP, tr("Packing cap marker"));
        });
        profiles(ui, self);
        ui.small(tr("Columns read top to bottom; row fractions sum to one. Colors identify numerical stocks, not actual opacity or paint color."));
        let initial = self.initial.inventory();
        let current = self.current.after.inventory();
        let comparator = self.without_diffusion.after.inventory();
        ui.monospace(format!(
            "{} {} → {} / {}",
            tr("Exact pigment stock"),
            initial.pigment,
            current.pigment,
            comparator.pigment
        ));
        ui.monospace(format!(
            "{} {} → {} / {}",
            tr("Exact carrier stock"),
            initial.carrier,
            current.carrier,
            comparator.carrier
        ));
        let depth = |c: &Column| c.mean_depth().map_or_else(|| tr("Undefined").to_owned(), |d| format!("{d:.3}"));
        ui.monospace(format!(
            "{} {} → {} / {}",
            tr("Average pigment depth (cell units)"),
            depth(&self.initial),
            depth(&self.current.after),
            depth(&self.without_diffusion.after)
        ));
        ui.small(tr("Seed → current / no diffusion. Larger depth means nearer the bottom; an all-carrier column has no pigment depth."));
        if let Some(last) = self.current.receipts.last() {
            ui.separator();
            ui.strong(tr("Current column · last explicit pulse"));
            ui.monospace(format!(
                "{} {} / {} · {} {}",
                tr("Settling / diffusion offered"),
                last.settling_offered,
                last.diffusion_offered,
                tr("Net offered"),
                last.net_offered
            ));
            ui.monospace(format!(
                "{} {} / {} · {} {}",
                tr("Pigment down / up"),
                last.down,
                last.up,
                tr("Accepted moving faces"),
                last.moving_faces
            ));
            ui.monospace(format!(
                "{} {} / {}",
                tr("Opposing offer units canceled / retained by admission"),
                last.opposed_offers(),
                last.restrained()
            ));
            ui.small(tr("Opposed offer units count both canceled components; admitted movement is the combined exchange, not separately attributed to settling or diffusion."));
        }
        ui.small(tr("Every pulse uses the prior cell stocks and prior packing headroom. No newly arrived pigment or newly freed capacity can be reused until a later pulse. Integer rounding and caps may arrest motion; this is not a shelf-life, compaction, resuspension, aging or particle-chemistry prediction."));
        ui.horizontal_wrapped(|ui| {
            ui.hyperlink_to(tr("Pigment concentration experiment"), "https://doi.org/10.1016/j.jpba.2007.04.003");
            ui.hyperlink_to(tr("Concentration-front experiment"), "https://doi.org/10.1016/j.powtec.2014.03.037");
        });
    }
}
fn error_label(error: lab::Error) -> &'static str {
    match error {
        lab::Error::Extent => tr("Virtual column must contain 2–64 equal-volume cells"),
        lab::Error::Pattern => tr("Virtual band must be at least one cell and shorter than the column"),
        lab::Error::Packing => tr("Virtual pigment packing cap must be in 0–1024"),
        lab::Error::Stock => tr("Cell must have 1024 total stock units and pigment within its packing cap"),
        lab::Error::Rates => tr("Virtual response rates outside their bounded ranges"),
        lab::Error::Pulses => tr("Virtual replay exceeds 256 pulses"),
        lab::Error::Custody => tr("Virtual pigment or carrier conservation failed"),
    }
}
fn profiles(ui: &mut Ui, p: &SettlingPanel) {
    let width = ui.available_width().clamp(1., 640.);
    let n = p.initial.cells().len();
    let (r, response) = ui.allocate_exact_size(vec2(width, 204.), Sense::hover());
    let painter = ui.painter();
    let font = egui::TextStyle::Small.resolve(ui.style());
    let text = ui.visuals().text_color();
    let stroke = 1.;
    let track = Rect::from_min_max(pos2(r.left(), r.top() + 22.), r.right_bottom());
    let col_w = r.width() / 3.;
    let row_h = track.height() / n as f32;
    for (j, (label, field)) in
        [(tr("Seed"), &p.initial), (tr("Current"), &p.current.after), (tr("No diffusion"), &p.without_diffusion.after)]
            .into_iter()
            .enumerate()
    {
        let origin = track.left() + j as f32 * col_w;
        let pad = (col_w * 0.04).min(4.);
        let col = Rect::from_min_max(pos2(origin + pad, track.top()), pos2(origin + col_w - pad, track.bottom()));
        painter.text(pos2(col.center().x, r.top() + 9.), egui::Align2::CENTER_CENTER, label, font.clone(), text);
        for (i, cell) in field.cells().iter().enumerate() {
            let y = col.top() + i as f32 * row_h;
            let row = Rect::from_min_max(pos2(col.left(), y), pos2(col.right(), y + row_h));
            let edge = row.left() + row.width() * f32::from(cell.pigment) / f32::from(lab::ONE);
            painter.rect_filled(row, 0., CARRIER);
            if cell.pigment > 0 {
                painter.rect_filled(Rect::from_min_max(row.min, pos2(edge, row.bottom())), 0., PIGMENT);
            }
            painter.line_segment([row.left_bottom(), row.right_bottom()], Stroke::new(0.5, ui.visuals().panel_fill));
        }
        let cap_at = col.left() + col.width() * f32::from(field.packing()) / f32::from(lab::ONE);
        painter.line_segment([pos2(cap_at, col.top()), pos2(cap_at, col.bottom())], Stroke::new(stroke, CAP));
    }
    if let Some(at) = response.hover_pos().filter(|&at| track.contains(at)) {
        let i = (((at.y - track.top()) / track.height()).clamp(0., 1.) * n as f32).floor() as usize;
        let i = i.min(n - 1);
        let mut tip = format!("{} {} / {}", tr("Cell from top"), i + 1, n);
        for (name, f) in [
            (tr("Seed"), &p.initial),
            (tr("Current"), &p.current.after),
            (tr("No diffusion"), &p.without_diffusion.after),
        ] {
            let c = f.cells()[i];
            tip.push_str(&format!("\n{name}: {} {} / {} {}", tr("Pigment"), c.pigment, tr("Carrier"), c.carrier));
        }
        if let Some(face) = p.current.last_faces.get(i) {
            tip.push_str(&format!(
                "\n{} {:+} / {:+}",
                tr("Lower face pigment / carrier accepted"),
                face.accepted,
                -face.accepted
            ));
        }
        let y = track.top() + (i as f32 + 0.5) * row_h;
        painter.line_segment([pos2(track.left(), y), pos2(track.right(), y)], Stroke::new(1., text));
        response.on_hover_text(tip);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_column_load_replay_custody_refusal_and_navigation_targets() {
        let mut panel = SettlingPanel::default();
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(1000., 1500.));
        let mut time = 0.;
        let mut frame = |p: &mut SettlingPanel, events: Vec<egui::Event>| {
            time += 1. / 60.;
            let mut out = ctx.run_ui(
                egui::RawInput { screen_rect: Some(screen), time: Some(time), events, ..Default::default() },
                |ui| p.show(ui),
            );
            out.textures_delta.clear();
            assert!(!out.shapes.is_empty());
        };
        let click =
            |p: &mut SettlingPanel, button: usize, frame: &mut dyn FnMut(&mut SettlingPanel, Vec<egui::Event>)| {
                frame(p, vec![]);
                let at = p.button_rect(button).unwrap().center();
                assert!(screen.contains(at));
                let pointer = |pressed| {
                    vec![
                        egui::Event::PointerMoved(at),
                        egui::Event::PointerButton {
                            pos: at,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: Default::default(),
                        },
                    ]
                };
                frame(p, pointer(true));
                frame(p, pointer(false));
                frame(p, vec![]);
            };
        frame(&mut panel, vec![]);
        let original = panel.evidence();
        click(&mut panel, 1, &mut frame);
        let one = panel.evidence();
        assert_eq!(one.2.receipts.len(), 1);
        assert_eq!(one.2.after, one.3.after, "uniform initial concentration has no first-pulse diffusion");
        assert!(one.2.after.mean_depth() > original.0.mean_depth());
        click(&mut panel, 1, &mut frame);
        let two = panel.evidence();
        assert_eq!(two.2.receipts.len(), 2);
        assert_ne!(two.2.after, two.3.after);
        assert_eq!(two.2.after.inventory(), original.0.inventory());
        assert_eq!(two.3.after.inventory(), original.0.inventory());
        click(&mut panel, 2, &mut frame);
        assert_eq!(panel.evidence(), one);
        panel.draft.packing = 100; // separately valid input, invalid loaded seed
        frame(&mut panel, vec![]);
        click(&mut panel, 0, &mut frame);
        assert_eq!(panel.notice, Some(lab::Error::Stock));
        assert_eq!(panel.evidence(), one);
        click(&mut panel, 4, &mut frame);
        assert_eq!(panel.evidence(), original);

        panel.draft = Draft {
            count: 3,
            pattern: Pattern::Top,
            band: 1,
            rich: 300,
            other: 0,
            packing: lab::ONE,
            rates: Rates { settling: lab::ONE, hindrance: 0, diffusion: 0 },
        };
        panel.requested = 1;
        click(&mut panel, 0, &mut frame);
        assert_eq!(panel.current.after.cells().iter().map(|c| c.pigment).collect::<Vec<_>>(), [0, 300, 0]);
        assert_eq!(panel.current.after, panel.without_diffusion.after);
        let loaded = panel.evidence();
        panel.draft.rates.diffusion = lab::MAX_DIFFUSION;
        frame(&mut panel, vec![]);
        assert_eq!(panel.evidence(), loaded, "draft edits and idle cannot change either loaded column");
        click(&mut panel, 3, &mut frame);
        assert_eq!(panel.current.receipts.len(), 9);
        assert_eq!(panel.current, panel.initial.replay(panel.loaded.rates, 9).unwrap());
        assert_eq!(panel.current, panel.without_diffusion);
    }
}
