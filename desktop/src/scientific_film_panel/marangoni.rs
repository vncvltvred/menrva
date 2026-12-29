//! Detached surface-tension-gradient study. True area-weighted states are
//! local virtual fields; no painting, brush, actual layer or file owner.
#[cfg(test)]
use egui::Rect;
use egui::{Color32, Sense, Stroke, Ui, pos2, vec2};
use menrva_core::{
    paint_film_lab::marangoni::{self as lab, Field, Geometry, Rates, Study},
    tr,
};

const LOADED: Color32 = Color32::from_rgb(150, 150, 150);
const MAIN: Color32 = Color32::from_rgb(218, 158, 88);
const DIFFUSION: Color32 = Color32::from_rgb(104, 174, 198);
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Pattern {
    #[default]
    Outward,
    Inward,
    Band,
    Uniform,
    HeightOnly,
}
impl Pattern {
    const ALL: [Self; 5] = [Self::Outward, Self::Inward, Self::Band, Self::Uniform, Self::HeightOnly];
    fn name(self) -> &'static str {
        match self {
            Self::Outward => tr("Outward surface patch"),
            Self::Inward => tr("Clean center / inward"),
            Self::Band => tr("Surface band"),
            Self::Uniform => tr("Uniform surface tracer"),
            Self::HeightOnly => tr("Height step / uniform tracer"),
        }
    }
}
fn geometry_name(g: Geometry) -> &'static str {
    match g {
        Geometry::Annular => tr("Annular"),
        Geometry::Planar => tr("Planar"),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Draft {
    geometry: Geometry,
    pattern: Pattern,
    count: u16,
    patch: u16,
    base: u16,
    raised: u16,
    inside: u16,
    outside: u16,
    rates: Rates,
}
impl Default for Draft {
    fn default() -> Self {
        Self {
            geometry: Geometry::Annular,
            pattern: Pattern::Outward,
            count: 16,
            patch: 4,
            base: 512,
            raised: 768,
            inside: lab::ONE,
            outside: 0,
            rates: Rates::default(),
        }
    }
}
impl Draft {
    fn seed(self) -> Result<Field, lab::Error> {
        let n = usize::from(self.count);
        let split = usize::from(self.patch);
        if !(2..=lab::MAX_CELLS).contains(&n) || !(1..n).contains(&split) {
            return Err(lab::Error::Extent);
        }
        let mut heights = Vec::with_capacity(n);
        let mut tracer = Vec::with_capacity(n);
        for i in 0..n {
            let covered = match self.pattern {
                Pattern::Outward => i < split,
                Pattern::Inward => i >= split,
                Pattern::Band => i >= split && i < (2 * split).min(n),
                Pattern::Uniform | Pattern::HeightOnly => true,
            };
            heights.push(if self.pattern == Pattern::HeightOnly && i < split { self.raised } else { self.base });
            tracer.push(if covered { self.inside } else { self.outside });
        }
        Field::from_profile(self.geometry, &heights, &tracer)
    }
    fn diffusion_only(self) -> Rates {
        Rates { marangoni: 0, ..self.rates }
    }
}
/// The built-in example is admitted by the same checked core constructor as user drafts.
pub(super) struct MarangoniPanel(Result<LoadedMarangoniPanel, lab::Error>);

impl Default for MarangoniPanel {
    fn default() -> Self {
        Self(LoadedMarangoniPanel::try_new())
    }
}

impl MarangoniPanel {
    pub(super) fn show(&mut self, ui: &mut Ui) {
        match &mut self.0 {
            Ok(panel) => panel.show(ui),
            Err(error) => {
                ui.colored_label(ui.visuals().warn_fg_color, error.to_string());
            }
        }
    }

    #[cfg(test)]
    pub(super) fn evidence(&self) -> (Field, Rates, Study, Study) {
        self.0.as_ref().unwrap().evidence()
    }
}

struct LoadedMarangoniPanel {
    draft: Draft,
    loaded: Draft,
    initial: Field,
    study: Study,
    diffusion: Study,
    requested: u16,
    marker_threshold: u16,
    notice: Option<String>,
    #[cfg(test)]
    load_rect: Option<Rect>,
    #[cfg(test)]
    next_rect: Option<Rect>,
    #[cfg(test)]
    previous_rect: Option<Rect>,
    #[cfg(test)]
    reset_rect: Option<Rect>,
}
impl LoadedMarangoniPanel {
    fn try_new() -> Result<Self, lab::Error> {
        let draft = Draft::default();
        let initial = draft.seed()?;
        let study = initial.replay(draft.rates, 0)?;
        let diffusion = initial.replay(draft.diffusion_only(), 0)?;
        Ok(Self {
            draft,
            loaded: draft,
            initial,
            study,
            diffusion,
            requested: 0,
            marker_threshold: 32,
            notice: None,
            #[cfg(test)]
            load_rect: None,
            #[cfg(test)]
            next_rect: None,
            #[cfg(test)]
            previous_rect: None,
            #[cfg(test)]
            reset_rect: None,
        })
    }
}
impl LoadedMarangoniPanel {
    fn load(&mut self) {
        let result = (|| {
            let seed = self.draft.seed()?;
            let study = seed.replay(self.draft.rates, self.requested)?;
            let diffusion = seed.replay(self.draft.diffusion_only(), self.requested)?;
            Ok::<_, lab::Error>((seed, study, diffusion))
        })();
        match result {
            Ok((seed, study, diffusion)) => {
                self.initial = seed;
                self.study = study;
                self.diffusion = diffusion;
                self.loaded = self.draft;
                self.notice = None;
            }
            Err(e) => self.notice = Some(format!("{}: {e}", tr("No virtual study changed"))),
        }
    }
    fn replay_loaded(&mut self, n: u16) {
        let result = (|| {
            let study = self.initial.replay(self.loaded.rates, n)?;
            let diffusion = self.initial.replay(self.loaded.diffusion_only(), n)?;
            Ok::<_, lab::Error>((study, diffusion))
        })();
        match result {
            Ok((study, diffusion)) => {
                self.study = study;
                self.diffusion = diffusion;
                self.requested = n;
                self.notice = None;
            }
            Err(e) => self.notice = Some(format!("{}: {e}", tr("No virtual study changed"))),
        }
    }
    #[cfg(test)]
    fn evidence(&self) -> (Field, Rates, Study, Study) {
        (self.initial.clone(), self.loaded.rates, self.study.clone(), self.diffusion.clone())
    }
    fn show(&mut self, ui: &mut Ui) {
        ui.strong(tr("Surface-tension gradient · ridge"));
        ui.small(tr("A closed virtual film with separate finite volume and areal surface tracer. Higher tracer density lowers a bounded virtual surface-tension index; its gradient may move the film and the surface marker in the same direction. Diffusion alone moves only the tracer. This is not measured paint, pigment mixing, physical time, or a calibrated thin-film solver."));
        ui.separator();
        ui.strong(tr("Virtual sample draft"));
        ui.horizontal_wrapped(|ui| {
            for g in [Geometry::Annular, Geometry::Planar] {
                ui.selectable_value(&mut self.draft.geometry, g, geometry_name(g));
            }
            ui.label(tr("Cells"));
            ui.add(egui::DragValue::new(&mut self.draft.count).range(2..=lab::MAX_CELLS as u16));
            ui.label(tr("Patch radius / strip width (cells)"));
            ui.add(egui::DragValue::new(&mut self.draft.patch).range(1..=lab::MAX_CELLS as u16 - 1));
        });
        ui.small(tr("Annular cell i has projected area 2i+1 and outer face length 2(i+1), zero-based, with the common π factor omitted. Planar cells and faces have unit area/length. The horizontal profile axis is cell/radius position, not equal mass."));
        ui.horizontal_wrapped(|ui| {
            for p in Pattern::ALL {
                ui.selectable_value(&mut self.draft.pattern, p, p.name());
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Base virtual liquid height"));
            ui.add(egui::DragValue::new(&mut self.draft.base).range(lab::MIN_HEIGHT..=lab::ONE).speed(4));
            ui.add_enabled_ui(self.draft.pattern == Pattern::HeightOnly, |ui| {
                ui.label(tr("Raised height"));
                ui.add(egui::DragValue::new(&mut self.draft.raised).range(lab::MIN_HEIGHT..=lab::ONE).speed(4));
            });
            ui.label(tr("Covered surface tracer density"));
            ui.add(egui::DragValue::new(&mut self.draft.inside).range(0..=lab::ONE).speed(4));
            ui.label(tr("Other surface tracer density"));
            ui.add(egui::DragValue::new(&mut self.draft.outside).range(0..=lab::ONE).speed(4));
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Virtual tension response"));
            ui.add(egui::DragValue::new(&mut self.draft.rates.tension).range(0..=lab::MAX_TENSION_RESPONSE));
            ui.label(tr("Marangoni response"));
            ui.add(egui::DragValue::new(&mut self.draft.rates.marangoni).range(0..=lab::ONE));
            ui.label(tr("Independent surface diffusion"));
            ui.add(egui::DragValue::new(&mut self.draft.rates.diffusion).range(0..=lab::ONE));
        });
        ui.small(tr("All coefficients are virtual integer weights. Film and tracer can transport different amounts; receiver caps are separately admitted. No actual pressure, capillary/gravity relaxation, solubility, evaporation, rupture or chemical history."));
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Replay draft to model pulse"));
            ui.add(egui::DragValue::new(&mut self.requested).range(0..=lab::MAX_PULSES));
            let load = ui.button(tr("Load / replay surface draft"));
            #[cfg(test)]
            {
                self.load_rect = Some(load.rect);
            }
            if load.clicked() {
                self.load();
            }
        });
        if self.draft != self.loaded {
            ui.small(tr("Draft changed; load explicitly. Current replay and comparison retain the loaded source."));
        }
        ui.separator();
        let n = self.study.receipts.len() as u16;
        ui.horizontal_wrapped(|ui| {
            let previous = ui.add_enabled(n > 0, egui::Button::new(tr("Return one pulse")));
            #[cfg(test)]
            {
                self.previous_rect = Some(previous.rect);
            }
            if previous.clicked() {
                self.replay_loaded(n - 1);
            }
            let next = ui.add_enabled(n < lab::MAX_PULSES, egui::Button::new(tr("Advance one pulse")));
            #[cfg(test)]
            {
                self.next_rect = Some(next.rect);
            }
            if next.clicked() {
                self.replay_loaded(n + 1);
            }
            if ui.add_enabled(n < lab::MAX_PULSES, egui::Button::new(tr("Advance eight pulses"))).clicked() {
                self.replay_loaded((n + 8).min(lab::MAX_PULSES));
            }
            let reset = ui.button(tr("Reset loaded surface sample"));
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
        let n = self.study.receipts.len();
        ui.monospace(format!(
            "{} {n}/{} · {} / {} · {} {}",
            tr("Loaded pulses"),
            lab::MAX_PULSES,
            geometry_name(self.loaded.geometry),
            self.loaded.pattern.name(),
            tr("Projected area sum"),
            self.initial.area_total()
        ));
        let r = self.loaded.rates;
        ui.monospace(format!(
            "{} {} · {} {} · {} {}",
            tr("Virtual tension response"),
            r.tension,
            tr("Marangoni response"),
            r.marangoni,
            tr("Surface diffusion"),
            r.diffusion
        ));
        ui.horizontal_wrapped(|ui| {
            ui.colored_label(LOADED, tr("Loaded seed"));
            ui.colored_label(MAIN, tr("Current replay"));
            ui.colored_label(DIFFUSION, tr("Diffusion-only comparison"));
        });
        ui.small(tr("The comparison uses the exact same seed, geometry, pulse count and diffusion coefficient, with only Marangoni response set to zero."));
        profile(ui, tr("Liquid height (volume / projected area)"), self, false);
        profile(ui, tr("Surface tracer density (tracer mass / projected area)"), self, true);
        ui.small(format!(
            "{} 0–{} · {}",
            tr("Independent fixed plot scales"),
            lab::ONE,
            tr("The colors distinguish numerical profiles, not paint colors")
        ));
        let initial = self.initial.inventory();
        let current = self.study.after.inventory();
        let diffusion = self.diffusion.after.inventory();
        ui.monospace(format!(
            "{} {} → {} / {}",
            tr("Exact area-weighted liquid volume"),
            initial.volume,
            current.volume,
            diffusion.volume
        ));
        ui.monospace(format!(
            "{} {} → {} / {}",
            tr("Exact area-weighted surface tracer"),
            initial.tracer,
            current.tracer,
            diffusion.tracer
        ));
        ui.small(tr("Seed → current / diffusion-only. Each inventory is conserved separately; equal height/tracer density in unequal annuli need not mean equal stock."));
        let peaks = self.study.after.height_peaks();
        let peak_text = if peaks.len() == self.study.after.cells().len() {
            tr("All cells have equal height").to_owned()
        } else {
            format!("{:?}", peaks.into_iter().map(|i| i + 1).collect::<Vec<_>>())
        };
        ui.label(format!("{}: {peak_text}", tr("Maximum-height cells (ties shown)")));
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Surface marker threshold (display only)"));
            ui.add(egui::DragValue::new(&mut self.marker_threshold).range(1..=lab::ONE));
            let span = self
                .study
                .after
                .marker_span(self.marker_threshold)
                .map_or_else(|| tr("None").to_owned(), |(a, b)| format!("{} – {}", a + 1, b + 1));
            ui.monospace(format!("{}: {span}", tr("First / last at or above threshold")));
        });
        ui.small(tr("The reported interval can include gaps. Diffusion does not give an exact physical leading edge."));
        if let Some(last) = self.study.receipts.last() {
            ui.separator();
            ui.strong(tr("Last explicit pulse"));
            ui.monospace(format!(
                "{} {} · {} {} · {} {} / {}",
                tr("Liquid offered"),
                last.volume_offered,
                tr("Moved"),
                last.volume_moved,
                tr("Retained by donor floor / receiving cap"),
                last.volume_offered - last.volume_donor_admitted,
                last.volume_donor_admitted - last.volume_moved
            ));
            ui.monospace(format!(
                "{} {} / {} · {} {} · {} {} / {}",
                tr("Surface advection / diffusion offered"),
                last.tracer_advection_offered,
                last.tracer_diffusion_offered,
                tr("Surface mass moved"),
                last.tracer_moved,
                tr("Retained by donor / receiving cap"),
                last.tracer_offered() - last.tracer_donor_admitted,
                last.tracer_donor_admitted - last.tracer_moved
            ));
            ui.small(format!("{} {} / {}", tr("Accepted liquid / tracer faces"), last.volume_faces, last.tracer_faces));
        }
        ui.small(tr("An artificial positive film floor and bounded capacity keep this study admitted. A stopped or capped ridge is not a prediction of physical film failure or later relaxation. Returning to an earlier pulse replays the immutable loaded seed, not real material time."));
    }
}

fn profile(ui: &mut Ui, label: &str, p: &LoadedMarangoniPanel, tracer: bool) {
    ui.label(label);
    let n = p.initial.cells().len();
    if n == 0 || p.study.after.cells().len() != n || p.diffusion.after.cells().len() != n {
        return;
    }
    let width = ui.available_width().clamp(1., 560.);
    let (r, response) = ui.allocate_exact_size(vec2(width, 96.), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(r, 0., ui.visuals().extreme_bg_color);
    let pos = |i: usize, f: &Field| {
        let sample = f.sample(i)?;
        let value = if tracer { sample.concentration() } else { sample.height() };
        Some(pos2(
            r.left() + r.width() * (i as f32 + 0.5) / n as f32,
            r.bottom() - r.height() * (value / f64::from(lab::ONE)) as f32,
        ))
    };
    for (field, color) in [(&p.initial, LOADED), (&p.diffusion.after, DIFFUSION), (&p.study.after, MAIN)] {
        let Some(mut previous) = pos(0, field) else { return };
        for i in 1..n {
            let Some(next) = pos(i, field) else { return };
            painter.line_segment([previous, next], Stroke::new(1.8, color));
            previous = next;
        }
    }
    if let Some(at) = response.hover_pos() {
        let i = (((at.x - r.left()) / r.width()).clamp(0., 1.) * n as f32).floor() as usize;
        let i = i.min(n - 1);
        let (Some(a), Some(b), Some(d)) = (p.initial.sample(i), p.study.after.sample(i), p.diffusion.after.sample(i))
        else {
            return;
        };
        let measure = |s: lab::Sample| {
            format!(
                "{} {}/{} ({:.3}) · {} {}/{} ({:.3})",
                tr("Height"),
                s.volume,
                s.area,
                s.height(),
                tr("Surface density"),
                s.tracer,
                s.area,
                s.concentration()
            )
        };
        let mut tip = format!(
            "{} {} · {} {}\n{}: {}\n{}: {}\n{}: {}",
            tr("Cell"),
            i + 1,
            tr("Projected area"),
            b.area,
            tr("Loaded seed"),
            measure(a),
            tr("Current replay"),
            measure(b),
            tr("Diffusion-only comparison"),
            measure(d)
        );
        if let Ok(index) = b.tension_proxy(p.loaded.rates) {
            tip.push_str(&format!("\n{} {:.3}", tr("Virtual tension index"), index));
        }
        if let Some(face) = p.study.last_faces.get(i) {
            tip.push_str(&format!(
                "\n{}: {:+} / {:+}",
                tr("Right / outward face: liquid / tracer"),
                face.volume_accepted,
                face.tracer_accepted
            ));
        }
        painter.line_segment(
            [
                pos2(r.left() + r.width() * (i as f32 + 0.5) / n as f32, r.top()),
                pos2(r.left() + r.width() * (i as f32 + 0.5) / n as f32, r.bottom()),
            ],
            Stroke::new(1., ui.visuals().weak_text_color()),
        );
        response.on_hover_text(tip);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_surface_study_load_replay_comparison_invalid_draft_and_idle() {
        let mut panel = LoadedMarangoniPanel::try_new().unwrap();
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(820., 1400.));
        let mut now = 0.;
        let mut run = |p: &mut LoadedMarangoniPanel, events: Vec<egui::Event>| {
            now += 1. / 60.;
            let mut out = ctx.run_ui(
                egui::RawInput { screen_rect: Some(screen), time: Some(now), events, ..Default::default() },
                |ui| p.show(ui),
            );
            out.textures_delta.clear();
            assert!(!out.shapes.is_empty());
        };
        run(&mut panel, vec![]);
        let original = panel.evidence();
        let click = |p: &mut LoadedMarangoniPanel,
                     which: fn(&LoadedMarangoniPanel) -> Option<Rect>,
                     run: &mut dyn FnMut(&mut LoadedMarangoniPanel, Vec<egui::Event>)| {
            let at = which(p).unwrap().center();
            let pointer = |pressed| egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            run(p, vec![egui::Event::PointerMoved(at)]);
            run(p, vec![pointer(true)]);
            run(p, vec![pointer(false)]);
        };
        click(&mut panel, |p| p.next_rect, &mut run);
        let one = panel.evidence();
        assert_eq!(one.2.receipts.len(), 1);
        assert_eq!(one.2.after.height_peaks(), [4]);
        assert!(one.2.receipts[0].volume_moved > 0 && one.2.receipts[0].tracer_moved > 0);
        assert_eq!(one.2.after.inventory(), original.0.inventory());
        assert_eq!(one.3.after.inventory(), original.0.inventory());
        assert_eq!(
            one.3.after.cells().iter().map(|c| c.volume).collect::<Vec<_>>(),
            original.0.cells().iter().map(|c| c.volume).collect::<Vec<_>>()
        );
        assert_eq!(one.3.receipts[0].volume_moved, 0);
        click(&mut panel, |p| p.next_rect, &mut run);
        assert_eq!(panel.study.receipts.len(), 2);
        click(&mut panel, |p| p.previous_rect, &mut run);
        assert_eq!(panel.evidence(), one);
        panel.draft.patch = panel.draft.count; // valid independent control, invalid combined geometry
        run(&mut panel, vec![]);
        click(&mut panel, |p| p.load_rect, &mut run);
        assert!(panel.notice.as_deref().unwrap().contains("No virtual study changed"));
        assert_eq!(panel.evidence(), one);
        click(&mut panel, |p| p.reset_rect, &mut run);
        assert_eq!(panel.evidence(), original);
        panel.draft = Draft { geometry: Geometry::Planar, pattern: Pattern::Inward, ..Draft::default() };
        panel.requested = 1;
        run(&mut panel, vec![]);
        click(&mut panel, |p| p.load_rect, &mut run);
        assert_eq!(panel.initial.geometry(), Geometry::Planar);
        assert_eq!(panel.initial.area_total(), u32::from(panel.draft.count));
        assert_eq!(panel.study.after.height_peaks(), [3]);
        assert_eq!(panel.study, panel.initial.replay(panel.loaded.rates, 1).unwrap());
        assert_eq!(panel.diffusion, panel.initial.replay(panel.loaded.diffusion_only(), 1).unwrap());
        let loaded = panel.evidence();
        panel.marker_threshold = lab::ONE;
        run(&mut panel, vec![]);
        assert_eq!(panel.evidence(), loaded, "display-only marker threshold and idle never update either stock");
    }
}
