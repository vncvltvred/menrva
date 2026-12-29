//! Virtual nonreactive film drying experiment. This owner cannot read
//! or modify painting, brush, curing history or measurement files.
#[cfg(test)]
use egui::Rect;
use egui::{Color32, Sense, Stroke, Ui, pos2, vec2};
use menrva_core::{
    paint_film_lab::drying_skin::{self as lab, Feedback, Profile, Rates, Study},
    tr,
};

const SEED: Color32 = Color32::from_rgb(150, 150, 150);
const EVOLVING: Color32 = Color32::from_rgb(218, 158, 88);
const FROZEN: Color32 = Color32::from_rgb(104, 174, 198);
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Layout {
    Equal,
    #[default]
    FineSurface,
    FineBacking,
}
impl Layout {
    const ALL: [Self; 3] = [Self::Equal, Self::FineSurface, Self::FineBacking];
    fn name(self) -> &'static str {
        match self {
            Self::Equal => tr("Equal depth bins"),
            Self::FineSurface => tr("Finer near surface"),
            Self::FineBacking => tr("Finer near backing"),
        }
    }
    fn weight(self, i: usize, n: usize) -> u8 {
        match self {
            Self::Equal => 1,
            Self::FineSurface => 1 << (4 * i / n),
            Self::FineBacking => 1 << (4 * (n - 1 - i) / n),
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Pattern {
    #[default]
    Uniform,
    SurfaceBand,
    Alternating,
}
impl Pattern {
    const ALL: [Self; 3] = [Self::Uniform, Self::SurfaceBand, Self::Alternating];
    fn name(self) -> &'static str {
        match self {
            Self::Uniform => tr("Uniform solvent loading"),
            Self::SurfaceBand => tr("Different surface band"),
            Self::Alternating => tr("Alternating solvent loading"),
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Draft {
    count: u16,
    layout: Layout,
    pattern: Pattern,
    band: u16,
    surface_loading: u16,
    other_loading: u16,
    rates: Rates,
}
impl Default for Draft {
    fn default() -> Self {
        Self {
            count: 16,
            layout: Layout::FineSurface,
            pattern: Pattern::Uniform,
            band: 4,
            surface_loading: 768,
            other_loading: 512,
            rates: Rates::default(),
        }
    }
}
impl Draft {
    fn seed(self) -> Result<Profile, lab::Error> {
        let n = usize::from(self.count);
        let band = usize::from(self.band);
        if !(2..=lab::MAX_CELLS).contains(&n) {
            return Err(lab::Error::Extent);
        }
        if self.pattern == Pattern::SurfaceBand && !(1..n).contains(&band) {
            return Err(lab::Error::Pattern);
        }
        let mut weights = Vec::with_capacity(n);
        let mut loading = Vec::with_capacity(n);
        for i in 0..n {
            weights.push(self.layout.weight(i, n));
            let first = match self.pattern {
                Pattern::Uniform => true,
                Pattern::SurfaceBand => i < band,
                Pattern::Alternating => i % 2 == 0,
            };
            loading.push(if first { self.surface_loading } else { self.other_loading });
        }
        Profile::from_loading(&weights, &loading)
    }
}
struct Loaded {
    draft: Draft,
    seed: Profile,
    evolving: Study,
    frozen: Study,
}
pub(super) struct DryingSkinPanel {
    draft: Draft,
    loaded: Option<Loaded>,
    requested: u16,
    low_threshold: u16,
    notice: Option<lab::Error>,
    #[cfg(test)]
    buttons: [Option<Rect>; 5],
}
impl Default for DryingSkinPanel {
    fn default() -> Self {
        let draft = Draft::default();
        let mut panel = Self {
            draft,
            loaded: None,
            requested: 0,
            low_threshold: 512,
            notice: None,
            #[cfg(test)]
            buttons: [None; 5],
        };
        panel.load();
        panel
    }
}
impl DryingSkinPanel {
    fn pair(seed: &Profile, rates: Rates, n: u16) -> Result<(Study, Study), lab::Error> {
        Ok((seed.replay(rates, n, Feedback::Evolving)?, seed.replay(rates, n, Feedback::FrozenSeed)?))
    }
    fn load(&mut self) {
        let result = (|| {
            let seed = self.draft.seed()?;
            let (evolving, frozen) = Self::pair(&seed, self.draft.rates, self.requested)?;
            Ok::<_, lab::Error>((seed, evolving, frozen))
        })();
        match result {
            Ok((seed, evolving, frozen)) => {
                self.loaded = Some(Loaded { draft: self.draft, seed, evolving, frozen });
                self.notice = None;
            }
            Err(e) => self.notice = Some(e),
        }
    }
    fn replay_loaded(&mut self, n: u16) {
        let Some(loaded) = self.loaded.as_mut() else { return };
        match Self::pair(&loaded.seed, loaded.draft.rates, n) {
            Ok((evolving, frozen)) => {
                loaded.evolving = evolving;
                loaded.frozen = frozen;
                self.requested = n;
                self.notice = None;
            }
            Err(e) => self.notice = Some(e),
        }
    }
    #[cfg(test)]
    pub(super) fn evidence(&self) -> (Profile, Rates, Study, Study) {
        let loaded = self.loaded.as_ref().expect("admitted initial sample"); // i18n: literal
        (loaded.seed.clone(), loaded.draft.rates, loaded.evolving.clone(), loaded.frozen.clone())
    }
    #[cfg(test)]
    pub(super) fn button_rect(&self, i: usize) -> Option<Rect> {
        self.buttons.get(i).copied().flatten()
    }
    pub(super) fn show(&mut self, ui: &mut Ui) {
        ui.strong(tr("Drying skin · solvent depletion and mobility"));
        ui.small(tr("Compare an evolving concentration-dependent diffusion barrier against the exact same initial mobility held fixed in each depth cell. The nonvolatile stock is inert, and only solvent can leave the exposed surface. This is distinct from the separate oxidative oil curing network, not real paint drying, chemistry or film thickness."));
        ui.separator();
        ui.strong(tr("Virtual depth draft"));
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Cells"));
            ui.add(egui::DragValue::new(&mut self.draft.count).range(2..=lab::MAX_CELLS as u16));
            for layout in Layout::ALL {
                ui.selectable_value(&mut self.draft.layout, layout, layout.name());
            }
        });
        ui.horizontal_wrapped(|ui| {
            for pattern in Pattern::ALL {
                ui.selectable_value(&mut self.draft.pattern, pattern, pattern.name());
            }
            ui.add_enabled_ui(self.draft.pattern == Pattern::SurfaceBand, |ui| {
                ui.label(tr("Surface band (cells)"));
                ui.add(egui::DragValue::new(&mut self.draft.band).range(1..=lab::MAX_CELLS as u16 - 1));
            });
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("First / uniform solvent loading"));
            ui.add(egui::DragValue::new(&mut self.draft.surface_loading).range(0..=lab::ONE).speed(4));
            ui.add_enabled_ui(self.draft.pattern != Pattern::Uniform, |ui| {
                ui.label(tr("Other solvent loading"));
                ui.add(egui::DragValue::new(&mut self.draft.other_loading).range(0..=lab::ONE).speed(4));
            });
        });
        ui.small(tr("A cell has fixed dry-reference depth w, 256w nonvolatile stock and up to 1024w solvent stock. Unequal cells use their exact weighted stock. Positions and lengths are virtual dry-reference depth, not predicted wet-film thickness."));
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Wet mobility ceiling"));
            ui.add(egui::DragValue::new(&mut self.draft.rates.wet).range(0..=lab::MAX_MOBILITY));
            ui.label(tr("Dry mobility floor"));
            ui.add(egui::DragValue::new(&mut self.draft.rates.dry).range(0..=lab::MAX_MOBILITY));
            ui.label(tr("Solvent-fraction exponent"));
            ui.add(egui::DragValue::new(&mut self.draft.rates.exponent).range(0..=lab::MAX_EXPONENT));
            ui.label(tr("Independent surface sink"));
            ui.add(egui::DragValue::new(&mut self.draft.rates.surface).range(0..=lab::MAX_SURFACE));
        });
        ui.small(tr("All responses are virtual integer weights. Exponent zero gives constant wet mobility. Zero surface sink closes the exterior but allows internal diffusion. A zero dry floor can block a depleted domain; it is not a measured glass transition."));
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Replay draft to model pulse"));
            ui.add(egui::DragValue::new(&mut self.requested).range(0..=lab::MAX_PULSES));
            let load = ui.button(tr("Load / replay drying draft"));
            #[cfg(test)]
            {
                self.buttons[0] = Some(load.rect);
            }
            if load.clicked() {
                self.load();
            }
        });
        if self.loaded.as_ref().is_some_and(|loaded| self.draft != loaded.draft) {
            ui.small(tr("Draft changed; load explicitly. Both profiles still use the loaded seed and rates."));
        }
        ui.separator();
        let Some(n) = self.loaded.as_ref().map(|loaded| loaded.evolving.receipts.len() as u16) else {
            if let Some(e) = self.notice {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    format!("{}: {}", tr("No virtual drying sample changed"), error_label(e)),
                );
            }
            return;
        };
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
            let reset = ui.button(tr("Reset loaded drying sample"));
            #[cfg(test)]
            {
                self.buttons[4] = Some(reset.rect);
            }
            if reset.clicked() {
                self.replay_loaded(0);
            }
        });
        if let Some(e) = self.notice {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                format!("{}: {}", tr("No virtual drying sample changed"), error_label(e)),
            );
        }
        let Some(loaded) = self.loaded.as_ref() else { return };
        ui.monospace(format!(
            "{} {}/{} · {} · {} {}",
            tr("Loaded pulses"),
            loaded.evolving.receipts.len(),
            lab::MAX_PULSES,
            loaded.draft.layout.name(),
            tr("Dry-reference depth"),
            loaded.seed.depth()
        ));
        ui.monospace(format!(
            "{} {} / {} · {} {} · {} {}",
            tr("Wet / dry mobility"),
            loaded.draft.rates.wet,
            loaded.draft.rates.dry,
            tr("Exponent"),
            loaded.draft.rates.exponent,
            tr("Surface sink"),
            loaded.draft.rates.surface
        ));
        ui.horizontal_wrapped(|ui| {
            ui.colored_label(SEED, tr("Loaded seed"));
            ui.colored_label(EVOLVING, tr("Evolving mobility"));
            ui.colored_label(FROZEN, tr("Frozen seed mobility"));
        });
        ui.small(tr("Compare identical initial states and surface sink. Only the evolving sample recalculates local mobility from the current solvent fraction. The frozen sample holds each cell's own seed index even if the seed differs with depth."));
        ui.label(tr("Solvent mass fraction · absolute virtual scale 0–1"));
        profile_chart(ui, loaded, self.low_threshold, false);
        ui.label(tr("Possible next-pulse mobility · fixed absolute index scale 0–256"));
        profile_chart(ui, loaded, self.low_threshold, true);
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Surface solvent threshold (display only)"));
            ui.add(egui::DragValue::new(&mut self.low_threshold).range(0..=lab::ONE));
            if let (Ok((a, b)), Ok((c, d))) = (
                loaded.evolving.after.low_solvent_surface(self.low_threshold),
                loaded.frozen.after.low_solvent_surface(self.low_threshold),
            ) {
                ui.monospace(format!(
                    "{} {} / {} · {} {} / {}",
                    tr("Contiguous cells"),
                    a,
                    c,
                    tr("Dry-reference depth"),
                    b,
                    d
                ));
            }
        });
        ui.small(tr("Threshold is q/1024 mass fraction. Counts start at the surface and stop at the first exceeding cell. Evolving / frozen; not a calibrated physical skin thickness, glass transition or dry-to-touch boundary."));
        let a = loaded.evolving.after.inventory();
        let b = loaded.frozen.after.inventory();
        ui.monospace(format!(
            "{} {} / {} · {} {}",
            tr("Nonvolatile stock"),
            a.nonvolatile,
            b.nonvolatile,
            tr("Initial solvent"),
            a.initial_solvent
        ));
        ui.monospace(format!(
            "{} {} / {} · {} {} / {}",
            tr("Retained solvent"),
            a.retained_solvent,
            b.retained_solvent,
            tr("Emitted solvent"),
            a.emitted_solvent,
            b.emitted_solvent
        ));
        ui.small(tr("Exact inventory: initial solvent = retained + emitted for each profile. The nonvolatile stock remains unchanged."));
        if let (Some(a), Some(b)) = (loaded.evolving.receipts.last(), loaded.frozen.receipts.last()) {
            ui.separator();
            ui.strong(tr("Last pulse · evolving / frozen"));
            ui.monospace(format!("{} {} / {}", tr("Surface loss"), a.emitted, b.emitted));
            ui.monospace(format!(
                "{} {} / {} · {} {} / {}",
                tr("Toward surface"),
                a.toward_surface,
                b.toward_surface,
                tr("Toward backing"),
                a.toward_backing,
                b.toward_backing
            ));
            ui.small(tr("Interior exchange uses previous weighted loading and previous local mobility, with a closed backing. Newly arrived solvent cannot be emitted in that pulse."));
        }
        ui.small(tr("The polymer/solvent literature motivates this virtual concentration response but does not assign its rates. No film shrinkage, moving interface, volatility of a real medium, airflow, glass-transition temperature, trapping defects or handling time is inferred."));
        ui.horizontal_wrapped(|ui| {
            ui.hyperlink_to(
                tr("Solvent evaporation and skin model (2017)"),
                "https://doi.org/10.1016/j.jcis.2016.10.074",
            );
            ui.hyperlink_to(
                tr("Composition-dependent diffusion experiment (2020)"),
                "https://doi.org/10.1016/j.polymer.2020.122595",
            );
            ui.hyperlink_to(
                tr("Depth-resolved NMR experiment (2013)"),
                "https://doi.org/10.1016/j.micromeso.2013.03.036",
            );
        });
    }
}
fn error_label(e: lab::Error) -> &'static str {
    match e {
        lab::Error::Extent => tr("Virtual depth profile must have 2–64 matching cells"),
        lab::Error::Pattern => tr("Virtual surface band must be shorter than the profile"),
        lab::Error::Weight => tr("Virtual dry-reference cell depth must be in 1–8"),
        lab::Error::Stock => tr("Virtual solid and solvent stocks outside their cell bounds"),
        lab::Error::Rates => tr("Virtual mobility and evaporation weights outside their bounded ranges"),
        lab::Error::Pulses => tr("Virtual replay exceeds 256 pulses"),
        lab::Error::Custody => tr("Virtual solvent or nonvolatile stock conservation failed"),
    }
}
fn profile_chart(ui: &mut Ui, p: &Loaded, low_threshold: u16, mobility: bool) {
    let width = ui.available_width().clamp(1., 640.);
    if width < 60. {
        ui.small(tr("Widen the study to show depth profiles."));
        return;
    }
    let (r, response) = ui.allocate_exact_size(vec2(width, 92.), Sense::hover());
    let painter = ui.painter_at(r);
    painter.rect_filled(r, 0., ui.visuals().extreme_bg_color);
    let total = p.seed.depth() as f32;
    let x = |z: u32| r.left() + r.width() * z as f32 / total;
    let y = |v: f64| r.bottom() - r.height() * v as f32;
    for (field, indices, color) in [
        (&p.seed, &p.frozen.next_mobility, SEED),
        (&p.frozen.after, &p.frozen.next_mobility, FROZEN),
        (&p.evolving.after, &p.evolving.next_mobility, EVOLVING),
    ] {
        if mobility && color == SEED {
            continue; // seed mobility and frozen mobility are identical
        }
        let mut z = 0;
        let mut previous = None;
        for (i, c) in field.cells().iter().enumerate() {
            let v = if mobility {
                let Some(index) = indices.get(i) else { break };
                f64::from(*index) / f64::from(lab::MAX_MOBILITY)
            } else {
                c.solvent_fraction()
            };
            let start = pos2(x(z), y(v));
            if let Some(prev) = previous {
                painter.line_segment([prev, start], Stroke::new(1.5, color));
            }
            z += u32::from(c.weight);
            let end = pos2(x(z), y(v));
            painter.line_segment([start, end], Stroke::new(1.5, color));
            previous = Some(end);
        }
    }
    if !mobility {
        let y = y(f64::from(low_threshold) / f64::from(lab::ONE));
        painter
            .line_segment([pos2(r.left(), y), pos2(r.right(), y)], Stroke::new(0.75, ui.visuals().weak_text_color()));
    }
    if let Some(at) = response.hover_pos().filter(|a| r.contains(*a)) {
        let z = ((at.x - r.left()) / r.width()).clamp(0., 1.) * total;
        let mut left = 0u32;
        let mut i = p.seed.cells().len().saturating_sub(1);
        for (j, c) in p.seed.cells().iter().enumerate() {
            i = j;
            if z < (left + u32::from(c.weight)) as f32 || i == p.seed.cells().len().saturating_sub(1) {
                break;
            }
            left += u32::from(c.weight);
        }
        let Some(c) = p.seed.cells().get(i) else { return };
        let mut tip = format!(
            "{} {} · {} {}–{}\n{} {}",
            tr("Cell from surface"),
            i + 1,
            tr("Dry-reference depth"),
            left,
            left + u32::from(c.weight),
            tr("Fixed nonvolatile stock"),
            c.nonvolatile
        ); // i18n: literal
        for (label, field, index) in [
            (tr("Loaded seed"), &p.seed, &p.frozen.next_mobility),
            (tr("Evolving mobility"), &p.evolving.after, &p.evolving.next_mobility),
            (tr("Frozen seed mobility"), &p.frozen.after, &p.frozen.next_mobility),
        ] {
            let (Some(cell), Some(mobility_index)) = (field.cells().get(i), index.get(i)) else { return };
            tip.push_str(&format!(
                "\n{label}: {} {} · {} {:.6} · {} {}",
                tr("Solvent stock"),
                cell.solvent,
                tr("Fraction"),
                cell.solvent_fraction(),
                tr("Mobility index"),
                mobility_index
            )); // i18n: literal
        }
        if let Some(face) = p.evolving.last_faces.get(i) {
            tip.push_str(&format!(
                "\n{} {:+} · {} {}",
                tr("Current lower-face transfer (last pulse)"),
                face.transferred,
                tr("Face mobility"),
                face.mobility
            )); // i18n: literal
        }
        let marker = (x(left) + x(left + u32::from(c.weight))) / 2.;
        painter.line_segment(
            [pos2(marker, r.top()), pos2(marker, r.bottom())],
            Stroke::new(1., ui.visuals().text_color()),
        );
        response.on_hover_text(tip);
    }
    ui.horizontal(|ui| {
        ui.small(tr("Exposed surface"));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.small(tr("Closed backing"));
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_drying_load_replay_feedback_comparison_and_draft_refusal() {
        let mut p = DryingSkinPanel::default();
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(1000., 1600.));
        let mut time = 0.;
        let mut frame = |p: &mut DryingSkinPanel, events: Vec<egui::Event>| {
            time += 1. / 60.;
            let mut out = ctx.run_ui(
                egui::RawInput { screen_rect: Some(screen), time: Some(time), events, ..Default::default() },
                |ui| p.show(ui),
            );
            out.textures_delta.clear();
            assert!(!out.shapes.is_empty());
        };
        let click =
            |p: &mut DryingSkinPanel, button: usize, frame: &mut dyn FnMut(&mut DryingSkinPanel, Vec<egui::Event>)| {
                frame(p, vec![]);
                let at = p.button_rect(button).unwrap().center();
                assert!(screen.contains(at));
                let event = |pressed| {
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
                frame(p, event(true));
                frame(p, event(false));
                frame(p, vec![]);
            };
        frame(&mut p, vec![]);
        let initial = p.evidence();
        click(&mut p, 1, &mut frame);
        let one = p.evidence();
        assert_eq!(one.2.after, one.3.after);
        assert_ne!(one.2.next_mobility, one.3.next_mobility);
        assert_eq!(one.2.receipts.len(), 1);
        click(&mut p, 1, &mut frame);
        let two = p.evidence();
        assert_ne!(two.2.after, two.3.after);
        click(&mut p, 2, &mut frame);
        assert_eq!(p.evidence(), one);
        p.draft.rates.wet = 0;
        click(&mut p, 0, &mut frame);
        assert_eq!(p.notice, Some(lab::Error::Rates));
        assert_eq!(p.evidence(), one);
        click(&mut p, 4, &mut frame);
        assert_eq!(p.evidence(), initial);
        p.draft = Draft {
            count: 3,
            layout: Layout::Equal,
            pattern: Pattern::SurfaceBand,
            band: 1,
            surface_loading: 0,
            other_loading: 768,
            rates: Rates { wet: lab::MAX_MOBILITY, dry: lab::MAX_MOBILITY, exponent: 0, surface: 0 },
        };
        p.requested = 1;
        click(&mut p, 0, &mut frame);
        let evaluated = p.evidence();
        let a = evaluated.2.after.inventory();
        assert_eq!(a.retained_solvent, a.initial_solvent);
        assert_eq!(a.emitted_solvent, 0);
        assert_eq!(evaluated.2.after.cells()[0].solvent, 192);
        assert_eq!(evaluated.2, evaluated.3);
        let loaded = p.evidence();
        p.low_threshold = 0;
        p.draft.rates.surface = lab::MAX_SURFACE;
        frame(&mut p, vec![]);
        assert_eq!(p.evidence(), loaded);
        click(&mut p, 3, &mut frame);
        let (seed, rates, evolving, frozen) = p.evidence();
        assert_eq!(evolving, seed.replay(rates, 9, Feedback::Evolving).unwrap());
        assert_eq!(evolving, frozen);
    }
}
