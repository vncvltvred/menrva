//! Detached evaporative annular pigment redistribution. Numerical
//! density diagrams are not actual artwork or pigment optics.
use egui::{Color32, Rect, Sense, Stroke, Ui, pos2, vec2};
use menrva_core::{
    paint_film_lab::rim_deposit::{self as lab, Field, Rates, Study},
    tr,
};

const ACTIVE: Color32 = Color32::from_rgb(218, 158, 88);
const NO_FLOW: Color32 = Color32::from_rgb(104, 174, 198);
const SEED: Color32 = Color32::from_rgb(150, 150, 150);

#[cfg(test)]
std::thread_local! {
    // Exact x-edge transforms, annular y-level transforms, hovered markers.
    static RIM_CHART_WORK: std::cell::Cell<[usize; 3]> = const { std::cell::Cell::new([0; 3]) };
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Shape {
    Flat,
    #[default]
    Tapered,
}
impl Shape {
    const ALL: [Self; 2] = [Self::Flat, Self::Tapered];
    fn name(self) -> &'static str {
        match self {
            Self::Flat => tr("Uniform-height reference"),
            Self::Tapered => tr("Tapered reference"),
        }
    }
    fn receipt_name(self) -> &'static str {
        match self {
            Self::Flat => "flat",       // i18n: literal — canonical TSV selector.
            Self::Tapered => "tapered", // i18n: literal — canonical TSV selector.
        }
    }
    fn height(self, peak: u16, i: usize, n: usize) -> u16 {
        match self {
            Self::Flat => peak,
            Self::Tapered => (u32::from(peak) * (n * n - i * i) as u32 / (n * n) as u32) as u16,
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Pigment {
    #[default]
    Uniform,
    Center,
    Rim,
}
impl Pigment {
    const ALL: [Self; 3] = [Self::Uniform, Self::Center, Self::Rim];
    fn name(self) -> &'static str {
        match self {
            Self::Uniform => tr("Uniform pigment ratio"),
            Self::Center => tr("Pigment-rich center"),
            Self::Rim => tr("Pigment-rich rim"),
        }
    }
    fn receipt_name(self) -> &'static str {
        match self {
            Self::Uniform => "uniform", // i18n: literal — canonical TSV selector.
            Self::Center => "center",   // i18n: literal — canonical TSV selector.
            Self::Rim => "rim",         // i18n: literal — canonical TSV selector.
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Draft {
    count: u16,
    shape: Shape,
    peak: u16,
    pigment: Pigment,
    rich: u16,
    other: u16,
    retention: u16,
    rates: Rates,
}
impl Default for Draft {
    fn default() -> Self {
        Self {
            count: 16,
            shape: Shape::Tapered,
            peak: 768,
            pigment: Pigment::Uniform,
            rich: 96,
            other: 32,
            retention: 256,
            rates: Rates::default(),
        }
    }
}
impl Draft {
    fn ratio_at(self, i: usize, n: usize) -> u16 {
        let rich = match self.pigment {
            Pigment::Uniform => true,
            Pigment::Center => i < n.div_ceil(2),
            Pigment::Rim => i >= n.div_ceil(2),
        };
        if rich { self.rich } else { self.other }
    }

    fn seed(self) -> Result<Field, lab::Error> {
        let n = usize::from(self.count);
        if !(2..=lab::MAX_CELLS).contains(&n) {
            return Err(lab::Error::Extent);
        }
        let mut hs = Vec::with_capacity(n);
        let mut ps = Vec::with_capacity(n);
        for i in 0..n {
            hs.push(self.shape.height(self.peak, i, n));
            ps.push(self.ratio_at(i, n));
        }
        Field::from_profile(&hs, &ps, self.retention)
    }
}
/// The validated source beside the chart, not the editable draft.
/// Authored ratios and actual rounded integer stocks are distinct.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct LoadedSource {
    annuli: usize,
    shape: Shape,
    peak: u32,
    retention: u16,
    pigment: Pigment,
    rich: u16,
    other: Option<u16>,
}

#[cfg(test)]
#[derive(Default)]
struct SourceHits {
    shape: [Option<Rect>; 2],
    pigment: [Option<Rect>; 3],
    // Count, peak, rich, other, retention.
    values: [Option<egui::Id>; 5],
    copy: Option<Rect>,
}
struct Admitted {
    loaded: Draft,
    seed: Field,
    current: Study,
    control: Study,
}
pub(super) struct RimDepositPanel {
    draft: Draft,
    admitted: Option<Admitted>,
    requested: u16,
    notice: Option<lab::Error>,
    #[cfg(test)]
    buttons: [Option<Rect>; 5],
    #[cfg(test)]
    source_hits: SourceHits,
}
impl Default for RimDepositPanel {
    fn default() -> Self {
        let draft = Draft::default();
        let admitted = draft.seed().and_then(|seed| {
            let (current, control) = Self::pair(&seed, draft.rates, 0)?;
            Ok(Admitted { loaded: draft, seed, current, control })
        });
        Self {
            draft,
            notice: admitted.as_ref().err().copied(),
            admitted: admitted.ok(),
            requested: 0,
            #[cfg(test)]
            buttons: [None; 5],
            #[cfg(test)]
            source_hits: SourceHits::default(),
        }
    }
}
impl RimDepositPanel {
    fn pair(seed: &Field, rates: Rates, n: u16) -> Result<(Study, Study), lab::Error> {
        Ok((seed.replay(rates, n)?, seed.replay(rates.without_replenishment(), n)?))
    }
    fn load(&mut self) {
        let result = (|| {
            let seed = self.draft.seed()?;
            let (current, control) = Self::pair(&seed, self.draft.rates, self.requested)?;
            Ok::<_, lab::Error>((seed, current, control))
        })();
        match result {
            Ok((seed, current, control)) => {
                self.admitted = Some(Admitted { loaded: self.draft, seed, current, control });
                self.notice = None;
            }
            Err(e) => self.notice = Some(e),
        }
    }
    fn replay(&mut self, n: u16) {
        let Some(admitted) = self.admitted.as_mut() else {
            return;
        };
        match Self::pair(&admitted.seed, admitted.loaded.rates, n) {
            Ok((current, control)) => {
                admitted.current = current;
                admitted.control = control;
                self.requested = n;
                self.notice = None;
            }
            Err(e) => self.notice = Some(e),
        }
    }
}
impl Admitted {
    fn loaded_height(&self, i: usize) -> Option<u32> {
        Some(self.seed.reference().get(i)? / self.seed.annular_area(i)?)
    }

    fn loaded_source(&self) -> Option<LoadedSource> {
        let annuli = self.seed.cells().len();
        let peak = (0..annuli).try_fold(0_u32, |peak, i| Some(peak.max(self.loaded_height(i)?)))?;
        Some(LoadedSource {
            annuli,
            shape: self.loaded.shape,
            peak,
            retention: self.seed.retention(),
            pigment: self.loaded.pigment,
            rich: self.loaded.rich,
            other: (self.loaded.pigment != Pigment::Uniform).then_some(self.loaded.other),
        })
    }

    fn loaded_chart_receipt(&self) -> Option<String> {
        use std::fmt::Write as _;
        let source = self.loaded_source()?;
        let rates = self.loaded.rates;
        let other = source.other.map_or_else(|| "inactive".to_owned(), |v| v.to_string()); // i18n: literal — canonical TSV value.
        let mut out = format!(
            "Evaporative rim — loaded source and chart data, exact virtual stock units; not artwork, measured time, height or pigment chemistry.\nLoaded pulses\t{}\nAnnuli\t{}\nProjected total area (pi omitted)\t{}\nHeight profile\t{}\nInitial peak height (virtual)\t{}\nMobile retention ratio (per 1024 solvent)\t{}\nPigment distribution\t{}\nAuthored rich/uniform pigment ratio (per 1024 solvent)\t{}\nAuthored other pigment ratio (per 1024 solvent)\t{}\nBase loss demand per area\t{}\nAdditional rim loss demand per area\t{}\nActive replenishment weight (per 1024)\t{}\nControl replenishment weight (per 1024)\t0\nShared deposit density scale\t{}\n", // i18n: literal — canonical scientific TSV schema.
            self.current.receipts.len(),
            source.annuli,
            self.seed.total_area(),
            source.shape.receipt_name(),
            source.peak,
            source.retention,
            source.pigment.receipt_name(),
            source.rich,
            other,
            rates.base,
            rates.edge,
            rates.replenishment,
            shared_deposit_scale(&self.current.after, &self.control.after)
        );
        out.push_str("Authored initial ratio is not re-inferred from floored initial mobile stock. Both columns use the same admitted seed and loss demand; the control removes replenishment alone.\n"); // i18n: literal — canonical scientific TSV provenance.
        out.push_str("annulus_from_center\tarea\tinitial_height\tauthored_pigment_ratio_per_1024\tseed_solvent\tseed_mobile\tseed_deposit\tactive_solvent\tactive_mobile\tactive_deposit\tcontrol_solvent\tcontrol_mobile\tcontrol_deposit\n"); // i18n: literal — canonical scientific TSV schema.
        for i in 0..source.annuli {
            let s = self.seed.cells().get(i)?;
            let a = self.current.after.cells().get(i)?;
            let b = self.control.after.cells().get(i)?;
            writeln!(
                out,
                "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                i + 1,
                self.seed.annular_area(i)?,
                self.loaded_height(i)?,
                self.loaded.ratio_at(i, source.annuli),
                s.solvent,
                s.mobile,
                s.deposited,
                a.solvent,
                a.mobile,
                a.deposited,
                b.solvent,
                b.mobile,
                b.deposited
            )
            .ok()?;
        }
        out.push_str("inventory\tinitial_solvent\tretained_solvent\temitted_solvent\tinitial_pigment\tmobile_pigment\tdeposited_pigment\n"); // i18n: literal — canonical scientific TSV schema.
        for (label, field) in [
            ("seed", &self.seed),
            ("with_replenishment", &self.current.after),
            ("without_replenishment", &self.control.after),
        ] {
            let i = field.inventory();
            writeln!(
                out,
                "{label}\t{}\t{}\t{}\t{}\t{}\t{}",
                i.initial_solvent,
                i.retained_solvent,
                i.emitted_solvent,
                i.initial_pigment,
                i.mobile_pigment,
                i.deposited_pigment
            )
            .ok()?;
        }
        Some(out)
    }
}
impl RimDepositPanel {
    #[cfg(test)]
    fn admitted(&self) -> &Admitted {
        self.admitted.as_ref().expect("admitted test rim profile") // i18n: literal — test diagnostic.
    }
    #[cfg(test)]
    pub(super) fn evidence(&self) -> (Field, Rates, Study, Study) {
        let a = self.admitted();
        (a.seed.clone(), a.loaded.rates, a.current.clone(), a.control.clone())
    }
    #[cfg(test)]
    pub(super) fn button_rect(&self, i: usize) -> Option<Rect> {
        self.buttons.get(i).copied().flatten()
    }
    pub(super) fn show(&mut self, ui: &mut Ui) {
        #[cfg(test)]
        {
            self.source_hits = SourceHits::default();
        }
        ui.strong(tr("Evaporative pigment rim · fixed footprint"));
        ui.small(tr("A detached annular experiment inspired by the coffee-ring phenomenon. Differential solvent loss can request radial replenishment, transporting mobile pigment before local capture. The comparison removes replenishment alone. Neither column solves an actual pinned meniscus, vapor field, coating preparation, measured drying time, or a painting layer."));
        ui.separator();
        ui.strong(tr("Virtual footprint draft"));
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Annuli"));
            let _count = ui.add(egui::DragValue::new(&mut self.draft.count).range(2..=lab::MAX_CELLS as u16));
            for (s, _slot) in Shape::ALL.into_iter().zip([0, 1]) {
                let _shape = ui.selectable_value(&mut self.draft.shape, s, s.name());
                #[cfg(test)]
                {
                    if let Some(hit) = self.source_hits.shape.get_mut(_slot) {
                        *hit = Some(_shape.rect);
                    }
                }
            }
            ui.label(tr("Reference peak height"));
            let _peak = ui.add(egui::DragValue::new(&mut self.draft.peak).range(0..=lab::MAX_HEIGHT).speed(4));
            #[cfg(test)]
            {
                self.source_hits.values[0] = Some(_count.id);
                self.source_hits.values[1] = Some(_peak.id);
            }
        });
        ui.horizontal_wrapped(|ui| {
            for (p, _slot) in Pigment::ALL.into_iter().zip([0, 1, 2]) {
                let _pigment = ui.selectable_value(&mut self.draft.pigment, p, p.name());
                #[cfg(test)]
                {
                    if let Some(hit) = self.source_hits.pigment.get_mut(_slot) {
                        *hit = Some(_pigment.rect);
                    }
                }
            }
            ui.label(tr("Rich / uniform pigment ratio"));
            let _rich = ui.add(egui::DragValue::new(&mut self.draft.rich).range(0..=lab::ONE));
            ui.add_enabled_ui(self.draft.pigment != Pigment::Uniform, |ui| {
                ui.label(tr("Other pigment ratio"));
                let _other = ui.add(egui::DragValue::new(&mut self.draft.other).range(0..=lab::ONE));
                #[cfg(test)]
                {
                    self.source_hits.values[3] = Some(_other.id);
                }
            });
            ui.label(tr("Mobile retention ratio"));
            let _retention = ui.add(egui::DragValue::new(&mut self.draft.retention).range(0..=lab::ONE));
            #[cfg(test)]
            {
                self.source_hits.values[2] = Some(_rich.id);
                self.source_hits.values[4] = Some(_retention.id);
            }
        });
        ui.small(tr("Annulus i, from zero, has projected area 2i+1 with the common π factor omitted. Solvent height is stock divided by area. Pigment ratios are virtual stock per 1024 solvent; after each pulse any mobile excess above the local solvent-dependent retention limit is placed in its immutable deposit."));
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Uniform loss demand / area"));
            ui.add(egui::DragValue::new(&mut self.draft.rates.base).range(0..=lab::MAX_EVAPORATION));
            ui.label(tr("Added rim loss demand / area"));
            ui.add(egui::DragValue::new(&mut self.draft.rates.edge).range(0..=lab::MAX_EVAPORATION));
            ui.label(tr("Reference replenishment response"));
            ui.add(egui::DragValue::new(&mut self.draft.rates.replenishment).range(0..=lab::ONE));
        });
        ui.small(tr("The loss demand rises linearly toward the rim, not a singular physical flux. Replenishment uses the prefix difference between reference-proportional loss and admitted local loss; it can point outward or inward. Prior-stock transport quotas can restrain it, so the reference shape is a tendency, not an enforced equilibrium."));
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Replay draft to model pulse"));
            ui.add(egui::DragValue::new(&mut self.requested).range(0..=lab::MAX_PULSES));
            let r = ui.button(tr("Load / replay rim draft"));
            #[cfg(test)]
            {
                self.buttons[0] = Some(r.rect);
            }
            if r.clicked() {
                self.load();
            }
        });
        if let Some(admitted) = &self.admitted
            && self.draft != admitted.loaded
        {
            ui.small(tr("Draft changed; load explicitly. Both results still retain the loaded profile."));
        }
        ui.separator();
        let n = self.admitted.as_ref().map(|a| a.current.receipts.len() as u16);
        if let Some(n) = n {
            ui.horizontal_wrapped(|ui| {
                let r = ui.add_enabled(n > 0, egui::Button::new(tr("Return one pulse")));
                #[cfg(test)]
                {
                    self.buttons[2] = Some(r.rect);
                }
                if r.clicked() {
                    self.replay(n - 1);
                }
                let r = ui.add_enabled(n < lab::MAX_PULSES, egui::Button::new(tr("Advance one pulse")));
                #[cfg(test)]
                {
                    self.buttons[1] = Some(r.rect);
                }
                if r.clicked() {
                    self.replay(n + 1);
                }
                let r = ui.add_enabled(n < lab::MAX_PULSES, egui::Button::new(tr("Advance eight pulses")));
                #[cfg(test)]
                {
                    self.buttons[3] = Some(r.rect);
                }
                if r.clicked() {
                    self.replay((n + 8).min(lab::MAX_PULSES));
                }
                let r = ui.button(tr("Reset loaded rim sample"));
                #[cfg(test)]
                {
                    self.buttons[4] = Some(r.rect);
                }
                if r.clicked() {
                    self.replay(0);
                }
            });
        }
        if let Some(e) = self.notice {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                format!("{}: {}", tr("No virtual rim sample changed"), error_label(e)),
            );
        }
        let Some(admitted) = self.admitted.as_ref() else {
            return;
        };
        let a = admitted.current.after.inventory();
        let b = admitted.control.after.inventory();
        let Some(source) = admitted.loaded_source() else {
            return;
        };
        ui.monospace(format!(
            "{} {}/{} · {} · {} {}",
            tr("Loaded pulses"),
            admitted.current.receipts.len(),
            lab::MAX_PULSES,
            source.shape.name(),
            tr("Projected total area"),
            admitted.seed.total_area()
        ));
        ui.monospace(format!(
            "{} {} / {} · {} {}",
            tr("Base / additional edge demand"),
            admitted.loaded.rates.base,
            admitted.loaded.rates.edge,
            tr("Replenishment"),
            admitted.loaded.rates.replenishment
        ));
        ui.strong(tr("Loaded reference conditions"));
        ui.monospace(format!(
            "{} {} · {} {} · {} {}/{}",
            tr("Loaded annuli"),
            source.annuli,
            tr("Initial peak height"),
            source.peak,
            tr("Loaded mobile retention ratio"),
            source.retention,
            lab::ONE
        ));
        let other = source.other.map_or_else(|| tr("Inactive").to_owned(), |v| format!("{v}/{}", lab::ONE));
        ui.monospace(format!(
            "{}: {} · {} {}/{} · {} {}",
            tr("Loaded pigment distribution"),
            source.pigment.name(),
            tr("Authored rich / uniform ratio"),
            source.rich,
            lab::ONE,
            tr("Authored other ratio"),
            other
        ));
        let copy = ui.button(tr("Copy loaded rim chart data (TSV)"));
        #[cfg(test)]
        {
            self.source_hits.copy = Some(copy.rect);
        }
        if copy.clicked()
            && let Some(receipt) = admitted.loaded_chart_receipt()
        {
            ui.ctx().copy_text(receipt);
        }
        ui.small(tr("The second sample retains the same seed, virtual capture rule and authored loss demand with replenishment zero. Actual admitted evaporation can differ because local solvent stocks differ. This is not a model of a receding contact line."));
        ui.horizontal_wrapped(|ui| {
            ui.colored_label(SEED, tr("Reference seed"));
            ui.colored_label(ACTIVE, tr("With requested replenishment"));
            ui.colored_label(NO_FLOW, tr("Without replenishment"));
        });
        ui.label(tr("Solvent height · fixed 0–1024 scale"));
        chart(ui, admitted, false, f64::from(lab::MAX_HEIGHT));
        let deposit_scale = shared_deposit_scale(&admitted.current.after, &admitted.control.after);
        ui.label(format!("{} 0–{deposit_scale:.0}", tr("Deposited pigment density · shared scale")));
        chart(ui, admitted, true, deposit_scale);
        deposit_maps(ui, admitted, deposit_scale);
        ui.small(tr("The discs assign the same numeric density scale to both actual annular deposit fields. Colors indicate virtual data, not opacity or pigment color."));
        ui.monospace(format!(
            "{} {} / {} · {} {} / {}",
            tr("Retained solvent"),
            a.retained_solvent,
            b.retained_solvent,
            tr("Emitted solvent"),
            a.emitted_solvent,
            b.emitted_solvent
        ));
        ui.monospace(format!(
            "{} {} / {} · {} {} / {}",
            tr("Mobile pigment"),
            a.mobile_pigment,
            b.mobile_pigment,
            tr("Captured pigment"),
            a.deposited_pigment,
            b.deposited_pigment
        ));
        ui.small(format!(
            "{} {} · {} {}",
            tr("Initial solvent"),
            a.initial_solvent,
            tr("Initial pigment"),
            a.initial_pigment
        ));
        let ratio = |f: &Field| f.rim_enrichment().map_or_else(|| tr("Undefined").to_owned(), |v| format!("{v:.3}"));
        ui.monospace(format!(
            "{} {} / {}",
            tr("Outermost annulus enrichment"),
            ratio(&admitted.current.after),
            ratio(&admitted.control.after)
        ));
        ui.small(tr("Enrichment is outermost deposited density divided by the entire footprint's mean deposited density. Undefined before any capture. Both stock ledgers remain exact; filling the rim is not a measured stain prediction."));
        if let (Some(a), Some(b)) = (admitted.current.receipts.last(), admitted.control.receipts.last()) {
            ui.separator();
            ui.strong(tr("Last model pulse · replenishment / none"));
            ui.monospace(format!(
                "{} {} / {} · {} {} / {}",
                tr("Evaporated"),
                a.evaporated,
                b.evaporated,
                tr("Newly captured"),
                a.captured,
                b.captured
            ));
            ui.monospace(format!(
                "{} {} / {} · {} {} / {}",
                tr("Solvent outward / inward"),
                a.solvent_outward,
                a.solvent_inward,
                tr("Pigment outward / inward"),
                a.pigment_outward,
                a.pigment_inward
            ));
            ui.monospace(format!("{} {} / {}", tr("Requested / restrained exchange"), a.requested, a.restrained()));
        }
        ui.small(tr("Only prior-stock solvent can evaporate or move, and only prior mobile pigment can accompany it. No reused newly freed capacity or within-pulse relay. Captured pigment cannot return to suspension. No solute diffusion, Marangoni flow, actual wetting angle, meniscus geometry, pinning dynamics, chemistry, particle size or physical time."));
        ui.horizontal_wrapped(|ui| {
            ui.hyperlink_to(tr("Capillary-flow ring study (1997)"), "https://doi.org/10.1038/39827");
            ui.hyperlink_to(tr("Contact-line deposit experiments (2000)"), "https://doi.org/10.1103/PhysRevE.62.756");
            ui.hyperlink_to(
                tr("Contact-line mobility experiment (2022)"),
                "https://doi.org/10.1016/j.jcis.2021.10.066",
            );
        });
    }
}
fn error_label(e: lab::Error) -> &'static str {
    match e {
        lab::Error::Extent => tr("Virtual rim profile must contain 2–64 matching annuli"),
        lab::Error::Height => tr("Virtual solvent height outside its bounded range"),
        lab::Error::Concentration => tr("Virtual mobile pigment ratio exceeds its retention cap"),
        lab::Error::Rates => tr("Virtual evaporation or replenishment response outside its range"),
        lab::Error::Pulses => tr("Virtual replay exceeds 256 pulses"),
        lab::Error::Custody => tr("Virtual solvent or pigment stock conservation failed"),
    }
}
fn shared_deposit_scale(a: &Field, b: &Field) -> f64 {
    [a, b]
        .into_iter()
        .flat_map(|f| {
            f.cells()
                .iter()
                .enumerate()
                .filter_map(move |(i, c)| Some(f64::from(c.deposited) / f64::from(f.annular_area(i)?)))
        })
        .fold(1., f64::max)
        .ceil()
}
fn chart(ui: &mut Ui, p: &Admitted, deposit: bool, scale: f64) {
    chart_with_trace_geometry(ui, p, |painter, r| {
        let n = p.seed.cells().len();
        // Field admits 2..=MAX_CELLS annuli; the two replayed studies
        // preserve that footprint. Exact shared x edges within this rect.
        let mut edges = [0.; lab::MAX_CELLS + 1];
        for (i, edge) in edges.iter_mut().take(n + 1).enumerate() {
            #[cfg(test)]
            RIM_CHART_WORK.with(|work| {
                let [x, y, hover] = work.get();
                work.set([x + 1, y, hover]);
            });
            *edge = r.left() + r.width() * i as f32 / n as f32;
        }
        let y = |cell: lab::Cell, area: u32| {
            #[cfg(test)]
            RIM_CHART_WORK.with(|work| {
                let [x, y, hover] = work.get();
                work.set([x, y + 1, hover]);
            });
            let value = if deposit { cell.deposited } else { cell.solvent };
            r.bottom() - r.height() * (f64::from(value) / f64::from(area) / scale) as f32
        };
        for (f, color) in [(&p.seed, SEED), (&p.control.after, NO_FLOW), (&p.current.after, ACTIVE)] {
            if deposit && color == SEED {
                continue;
            }
            let mut previous = None;
            for (i, (edge, cell)) in edges.windows(2).zip(f.cells()).enumerate() {
                let [left, right] = edge else {
                    continue;
                };
                let Some(area) = f.annular_area(i) else {
                    continue;
                };
                // Same annulus level at both edges, not an interpolated
                // profile; retain each vertical and horizontal segment.
                let level = y(*cell, area);
                let start = pos2(*left, level);
                if let Some(prev) = previous {
                    painter.line_segment([prev, start], Stroke::new(1.6, color));
                }
                let end = pos2(*right, level);
                painter.line_segment([start, end], Stroke::new(1.6, color));
                previous = Some(end);
            }
        }
        move |i| {
            #[cfg(test)]
            RIM_CHART_WORK.with(|work| {
                let [x, y, hover] = work.get();
                work.set([x, y, hover + 1]);
            });
            let [left, right] = edges.get(i..)?.first_chunk::<2>()?;
            Some((left + right) / 2.)
        }
    });
}

/// Keep the actual chart's hover/tooltip and layout owner independent of
/// its trace coordinate preparation. The marker is read after the curves
/// just as before.
fn chart_with_trace_geometry<F>(ui: &mut Ui, p: &Admitted, draw: impl FnOnce(&egui::Painter, Rect) -> F)
where
    F: FnOnce(usize) -> Option<f32>,
{
    let width = ui.available_width().clamp(1., 640.);
    let (r, response) = ui.allocate_exact_size(vec2(width, 90.), Sense::hover());
    let n = p.seed.cells().len();
    let painter = ui.painter_at(r);
    painter.rect_filled(r, 0., ui.visuals().extreme_bg_color);
    let marker_at = draw(&painter, r);
    if let Some(at) = response.hover_pos().filter(|a| r.contains(*a)) {
        let i = ((((at.x - r.left()) / r.width()).clamp(0., 1.) * n as f32).floor() as usize).min(n - 1);
        let Some(area) = p.seed.annular_area(i) else {
            return;
        };
        let mut tip = format!("{} {} / {} · {} {}", tr("Annulus from center"), i + 1, n, tr("Area"), area);
        for (label, f) in [
            (tr("Reference seed"), &p.seed),
            (tr("With requested replenishment"), &p.current.after),
            (tr("Without replenishment"), &p.control.after),
        ] {
            let Some(c) = f.cells().get(i) else {
                return;
            };
            tip.push_str(&format!(
                "\n{label}: {} {} · {} {} · {} {}",
                tr("Solvent"),
                c.solvent,
                tr("Mobile pigment"),
                c.mobile,
                tr("Deposit"),
                c.deposited
            )); // i18n: literal
        }
        if let Some(f) = p.current.last_faces.get(i) {
            tip.push_str(&format!(
                "\n{} {:+} · {} {:+} · {} {:+}",
                tr("Outward reference mismatch"),
                f.reference_mismatch,
                tr("Accepted solvent"),
                f.admitted_solvent,
                tr("Accepted pigment"),
                f.admitted_pigment
            )); // i18n: literal
        }
        if let Some(e) = p.current.last_evaporation.get(i) {
            tip.push_str(&format!("\n{} {e}", tr("Actual local evaporation")));
        } // i18n: literal
        let Some(marker) = marker_at(i) else {
            return;
        };
        painter.line_segment(
            [pos2(marker, r.top()), pos2(marker, r.bottom())],
            Stroke::new(1., ui.visuals().text_color()),
        );
        response.on_hover_text(tip);
    }
    ui.horizontal(|ui| {
        ui.small(tr("Center"));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.small(tr("Fixed rim"));
        });
    });
}
fn deposit_maps(ui: &mut Ui, p: &Admitted, scale: f64) {
    if ui.available_width() < 220. {
        return;
    }
    let size = (ui.available_width() / 2. - 16.).min(144.);
    ui.horizontal_wrapped(|ui| {
        for (label, field) in
            [(tr("With requested replenishment"), &p.current.after), (tr("Without replenishment"), &p.control.after)]
        {
            ui.vertical(|ui| {
                ui.small(label);
                let (r, response) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
                let painter = ui.painter_at(r);
                let radius = size / 2.;
                painter.circle_filled(r.center(), radius, ui.visuals().extreme_bg_color);
                let n = field.cells().len();
                // O(N) concentric disks, from outermost to innermost.
                // Backing composited into each ring independently, rather
                // than overlapping translucent disks accumulating color.
                let base = ui.visuals().extreme_bg_color;
                for (i, c) in field.cells().iter().enumerate().rev() {
                    let Some(area) = field.annular_area(i) else {
                        continue;
                    };
                    let t = (f64::from(c.deposited) / f64::from(area) / scale).clamp(0., 1.) as f32;
                    let channel = |a: u8, b: u8| (f32::from(a) * (1. - t) + f32::from(b) * t).round() as u8;
                    let color = Color32::from_rgb(
                        channel(base.r(), ACTIVE.r()),
                        channel(base.g(), ACTIVE.g()),
                        channel(base.b(), ACTIVE.b()),
                    );
                    painter.circle_filled(r.center(), radius * (i + 1) as f32 / n as f32, color);
                }
                painter.circle_stroke(r.center(), radius, Stroke::new(0.75, ui.visuals().weak_text_color()));
                if let Some(at) = response.hover_pos() {
                    let d = at.distance(r.center());
                    if d <= radius {
                        let i = ((d / radius * n as f32).floor() as usize).min(n - 1);
                        let (Some(c), Some(area)) = (field.cells().get(i), field.annular_area(i)) else {
                            return;
                        };
                        response.on_hover_text(format!(
                            "{} {} · {} {} · {} {:.6}",
                            tr("Annulus"),
                            i + 1,
                            tr("Deposit"),
                            c.deposited,
                            tr("Deposit density"),
                            f64::from(c.deposited) / f64::from(area)
                        )); // i18n: literal
                    }
                }
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_rim_chart_borrows_exact_shared_edges_and_annular_levels_with_unchanged_hover() {
        use egui::{Context, Event, Pos2, RawInput, Shape as EguiShape};

        // Literal former coordinate work, using the actual common native
        // hover/tooltip and layout owner. Compute both ends of every old
        // step and the two old hover-marker x coordinates.
        fn former_chart(
            ui: &mut Ui,
            p: &RimDepositPanel,
            deposit: bool,
            scale: f64,
            work: &std::cell::Cell<[usize; 3]>,
        ) {
            chart_with_trace_geometry(ui, p.admitted(), |painter, r| {
                let n = p.admitted().seed.cells().len();
                let x = move |i: usize| {
                    let [x, y, hover] = work.get();
                    work.set([x + 1, y, hover]);
                    r.left() + r.width() * i as f32 / n as f32
                };
                let y = |f: &Field, i: usize| {
                    let [x, y, hover] = work.get();
                    work.set([x, y + 1, hover]);
                    let cell = f.cells()[i];
                    let value = if deposit { cell.deposited } else { cell.solvent };
                    r.bottom() - r.height() * (f64::from(value) / f64::from(f.annular_area(i).unwrap()) / scale) as f32
                };
                for (f, color) in [
                    (&p.admitted().seed, SEED),
                    (&p.admitted().control.after, NO_FLOW),
                    (&p.admitted().current.after, ACTIVE),
                ] {
                    if deposit && color == SEED {
                        continue;
                    }
                    let mut previous = None;
                    for i in 0..n {
                        let start = pos2(x(i), y(f, i));
                        if let Some(prev) = previous {
                            painter.line_segment([prev, start], Stroke::new(1.6, color));
                        }
                        let end = pos2(x(i + 1), y(f, i));
                        painter.line_segment([start, end], Stroke::new(1.6, color));
                        previous = Some(end);
                    }
                }
                move |i| {
                    let [xs, ys, hover] = work.get();
                    work.set([xs, ys, hover + 1]);
                    Some((x(i) + x(i + 1)) / 2.)
                }
            });
        }

        fn traces(shape: &EguiShape, rect: &mut Option<Rect>, lines: &mut Vec<([Pos2; 2], Stroke)>) {
            match shape {
                EguiShape::Rect(r) if r.rect.height() == 90. => {
                    if rect.is_none() {
                        *rect = Some(r.rect);
                    }
                }
                EguiShape::LineSegment { points, stroke } => lines.push((*points, *stroke)),
                EguiShape::Vec(children) => children.iter().for_each(|s| traces(s, rect, lines)),
                _ => {}
            }
        }
        fn has_text(shape: &EguiShape, needle: &str) -> bool {
            match shape {
                EguiShape::Text(t) => t.galley.text().contains(needle),
                EguiShape::Vec(children) => children.iter().any(|s| has_text(s, needle)),
                _ => false,
            }
        }
        let (former, current) = (Context::default(), Context::default());
        for ctx in [&former, &current] {
            crate::look::install_fonts_now(ctx);
            ctx.all_styles_mut(|s| {
                s.interaction.tooltip_delay = 0.;
                s.interaction.show_tooltips_only_when_still = false;
            });
        }
        let mut time = 0.;
        let mut pair = |p: &RimDepositPanel, deposit, scale, width, events: Vec<Event>| {
            time += 1. / 60.;
            let n = p.admitted().seed.cells().len();
            let series = if deposit { 2 } else { 3 };
            let raw = |events| RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 650.))),
                time: Some(time),
                events,
                ..Default::default()
            };
            let old_work = std::cell::Cell::new([0; 3]);
            let mut old_passes = 0;
            let mut new_passes = 0;
            RIM_CHART_WORK.with(|work| work.set([0; 3]));
            let a = former.clone().run_ui(raw(events.clone()), |ui| {
                old_passes += 1;
                former_chart(ui, p, deposit, scale, &old_work);
            });
            let b = current.clone().run_ui(raw(events), |ui| {
                new_passes += 1;
                chart(ui, p.admitted(), deposit, scale);
            });
            let [old_x, old_y, old_hover] = old_work.get();
            let [new_x, new_y, new_hover] = RIM_CHART_WORK.with(std::cell::Cell::get);
            assert_eq!(old_hover, new_hover);
            assert_eq!(old_x, old_passes * 2 * n * series + 2 * old_hover);
            assert_eq!(old_y, old_passes * 2 * n * series);
            assert_eq!(new_x, new_passes * (n + 1));
            assert_eq!(new_y, new_passes * n * series);
            assert_eq!(a.shapes, b.shapes, "exact actual native step/hover marker/tooltip and labels");
            let mut old_lines = Vec::new();
            let mut new_lines = Vec::new();
            let mut old_rect = None;
            let mut new_rect = None;
            for shape in &a.shapes {
                traces(&shape.shape, &mut old_rect, &mut old_lines);
            }
            for shape in &b.shapes {
                traces(&shape.shape, &mut new_rect, &mut new_lines);
            }
            assert_eq!(old_rect, new_rect);
            let rect = new_rect.unwrap();
            assert_eq!(old_lines.len(), new_lines.len());
            let trace_count = series * (2 * n - 1);
            assert!(old_lines.len() >= trace_count);
            for ((ap, astroke), (bp, bstroke)) in old_lines.iter().zip(&new_lines) {
                assert_eq!(astroke, bstroke);
                for (a, b) in ap.iter().zip(bp) {
                    assert_eq!((a.x.to_bits(), a.y.to_bits()), (b.x.to_bits(), b.y.to_bits()));
                }
            }
            let b_shapes = b.shapes.clone();
            let a_jobs = former.tessellate(a.shapes, a.pixels_per_point);
            let b_jobs = current.tessellate(b.shapes, b.pixels_per_point);
            assert!(!a_jobs.is_empty());
            assert_eq!(a_jobs.len(), b_jobs.len());
            for (a, b) in a_jobs.iter().zip(&b_jobs) {
                assert_eq!(a.clip_rect, b.clip_rect);
                let (egui::epaint::Primitive::Mesh(a), egui::epaint::Primitive::Mesh(b)) = (&a.primitive, &b.primitive)
                else {
                    panic!("actual rim step charts and tooltip use ordinary meshes");
                };
                assert_eq!(a.texture_id, b.texture_id);
                assert_eq!(a.indices, b.indices);
                assert_eq!(a.vertices, b.vertices);
            }
            (rect, new_lines, b_shapes, new_hover)
        };

        let mut p = RimDepositPanel::default();
        for count in [2, 16, lab::MAX_CELLS as u16] {
            p.draft = Draft { count, pigment: Pigment::Rim, ..Draft::default() };
            p.requested = 0;
            p.load();
            assert!(p.notice.is_none());
            for pulse in [0, 8] {
                p.replay(pulse);
                assert!(p.notice.is_none());
                let original = p.evidence();
                let receipt = p.admitted().loaded_chart_receipt().unwrap();
                for deposit in [false, true] {
                    let scale = if deposit {
                        shared_deposit_scale(&p.admitted().current.after, &p.admitted().control.after)
                    } else {
                        f64::from(lab::MAX_HEIGHT)
                    };
                    for width in [319.75, 780.] {
                        let (r, _, _, _) = pair(&p, deposit, scale, width, vec![Event::PointerGone]);
                        let n = usize::from(count);
                        let expected_x = |i: usize| r.left() + r.width() * i as f32 / n as f32;
                        for i in [0, n / 2, n - 1] {
                            let marker = (expected_x(i) + expected_x(i + 1)) / 2.;
                            let at = pos2(marker, r.center().y);
                            pair(&p, deposit, scale, width, vec![Event::PointerMoved(at)]);
                            let (_, lines, shapes, hover) = pair(&p, deposit, scale, width, vec![]);
                            assert!(hover > 0, "actual native hovered annulus");
                            assert!(lines.iter().any(|(points, stroke)| {
                                stroke.width == 1.
                                    && points[0].x.to_bits() == marker.to_bits()
                                    && points[1].x.to_bits() == marker.to_bits()
                                    && points[0].y.to_bits() == r.top().to_bits()
                                    && points[1].y.to_bits() == r.bottom().to_bits()
                            }));
                            let expected = format!(
                                "{} {} / {} · {} {}",
                                tr("Annulus from center"),
                                i + 1,
                                n,
                                tr("Area"),
                                p.admitted().seed.annular_area(i).unwrap()
                            );
                            assert!(
                                shapes.iter().any(|s| has_text(&s.shape, &expected)),
                                "actual tooltip for selected annulus"
                            );
                        }
                    }
                }
                assert_eq!(p.evidence(), original);
                assert_eq!(p.admitted().loaded_chart_receipt().unwrap(), receipt);
            }
        }

        // Actual complete page draws both charts with their loaded (not
        // draft) footprint after replay and failed load. Counter is only
        // the source coordinate work, independent of deposit maps.
        let ctx = Context::default();
        crate::look::install_fonts_now(&ctx);
        let mut time = 0.;
        let mut frame = |p: &mut RimDepositPanel| {
            time += 1. / 60.;
            let mut passes = 0;
            RIM_CHART_WORK.with(|work| work.set([0; 3]));
            let _ = ctx.clone().run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1100., 2300.))),
                    time: Some(time),
                    ..Default::default()
                },
                |ui| {
                    passes += 1;
                    p.show(ui);
                },
            );
            let n = p.admitted().seed.cells().len();
            assert_eq!(RIM_CHART_WORK.with(std::cell::Cell::get), [passes * 2 * (n + 1), passes * 5 * n, 0]);
        };
        assert_eq!(p.admitted().seed.cells().len(), lab::MAX_CELLS);
        frame(&mut p);
        let held = p.evidence();
        p.draft.count = 2;
        p.draft.retention = 0;
        p.load();
        assert_eq!(p.evidence(), held);
        assert_eq!(p.notice, Some(lab::Error::Concentration));
        frame(&mut p);
        p.replay(1);
        frame(&mut p);
        assert_eq!(p.admitted().seed.cells().len(), lab::MAX_CELLS);
        assert_eq!(p.admitted().current.receipts.len(), 1);
    }

    #[test]
    fn native_rim_loaded_source_conditions_and_exact_chart_clipboard_survive_draft_and_refusal() {
        use egui::{
            Event, FullOutput, Modifiers, OutputCommand, PointerButton, Pos2, RawInput, Shape as EguiShape,
            accesskit::{Action, ActionData, ActionRequest, TreeId},
        };
        let mut p = RimDepositPanel::default();
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1100., 2300.));
        let mut time = 0.;
        let mut frame = |p: &mut RimDepositPanel, events| {
            time += 1. / 60.;
            let mut out = ctx
                .run_ui(RawInput { screen_rect: Some(screen), time: Some(time), events, ..Default::default() }, |ui| {
                    p.show(ui)
                });
            out.textures_delta.clear();
            out
        };
        let click = |p: &mut RimDepositPanel,
                     at: Pos2,
                     frame: &mut dyn FnMut(&mut RimDepositPanel, Vec<Event>) -> FullOutput| {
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
        let set = |p: &mut RimDepositPanel,
                   field: usize,
                   value: u16,
                   frame: &mut dyn FnMut(&mut RimDepositPanel, Vec<Event>) -> FullOutput| {
            let id = p.source_hits.values[field].unwrap();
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
        let copy = |p: &mut RimDepositPanel, frame: &mut dyn FnMut(&mut RimDepositPanel, Vec<Event>) -> FullOutput| {
            let at = p.source_hits.copy.unwrap().center();
            click(p, at, frame)
                .platform_output
                .commands
                .into_iter()
                .find_map(|cmd| match cmd {
                    OutputCommand::CopyText(text) => Some(text),
                    _ => None,
                })
                .expect("actual native loaded rim clipboard action")
        };
        fn has_text(shape: &EguiShape, query: &str) -> bool {
            match shape {
                EguiShape::Text(t) => t.galley.text() == query,
                EguiShape::Vec(children) => children.iter().any(|s| has_text(s, query)),
                _ => false,
            }
        }
        let visible = |out: &FullOutput, expected: &str| out.shapes.iter().any(|s| has_text(&s.shape, expected));
        let original_height = "Loaded annuli 16 · Initial peak height 768 · Loaded mobile retention ratio 256/1024";
        let original_pigment = "Loaded pigment distribution: Uniform pigment ratio · Authored rich / uniform ratio 96/1024 · Authored other ratio Inactive";
        let _ = frame(&mut p, vec![]);
        let _ = frame(&mut p, vec![]);
        let at = p.button_rect(1).unwrap().center();
        click(&mut p, at, &mut frame);
        let original = p.evidence();
        let original_source = p.admitted().loaded_source().unwrap();
        assert_eq!(original.2.receipts.len(), 1);
        let out = frame(&mut p, vec![]);
        assert!(visible(&out, original_height));
        assert!(visible(&out, original_pigment));
        let previous = copy(&mut p, &mut frame);
        assert_eq!(previous, p.admitted().loaded_chart_receipt().unwrap());
        assert!(previous.contains("Authored other pigment ratio (per 1024 solvent)\tinactive\n"));
        let initial_stock = p.admitted().seed.inventory();
        assert_eq!((initial_stock.initial_solvent, initial_stock.initial_pigment), (106488, 9978));
        let mut rows = previous.lines().skip_while(|line| !line.starts_with("annulus_from_center\t"));
        let second_row: Vec<u32> = rows.nth(2).unwrap().split('\t').map(|v| v.parse().unwrap()).collect();
        // Actual default tapered annulus 2 height 765; ratio 96 was
        // authored, while floor(2295*96/1024)=215 is the admitted stock.
        assert_eq!(&second_row[..7], &[2, 3, 765, 96, 2295, 215, 0]);
        assert_ne!(f64::from(second_row[5]) * 1024. / f64::from(second_row[4]), 96.);

        // Native selectors and numeric controls author a substantially
        // different draft. No admitted field or clipboard source changes.
        let at = p.source_hits.shape[0].unwrap().center();
        click(&mut p, at, &mut frame);
        let at = p.source_hits.pigment[2].unwrap().center();
        click(&mut p, at, &mut frame);
        for (field, value) in [(0, 4), (1, 512), (2, 256), (3, 32), (4, 128)] {
            set(&mut p, field, value, &mut frame);
        }
        assert_eq!(
            (
                p.draft.count,
                p.draft.shape,
                p.draft.peak,
                p.draft.pigment,
                p.draft.rich,
                p.draft.other,
                p.draft.retention
            ),
            (4, Shape::Flat, 512, Pigment::Rim, 256, 32, 128)
        );
        assert_eq!(p.evidence(), original);
        assert_eq!(p.admitted().loaded_source().unwrap(), original_source);
        let out = frame(&mut p, vec![]);
        assert!(visible(&out, original_height) && visible(&out, original_pigment));
        assert_eq!(copy(&mut p, &mut frame), previous);
        let at = p.button_rect(0).unwrap().center();
        click(&mut p, at, &mut frame);
        assert_eq!(p.notice, Some(lab::Error::Concentration));
        assert_eq!(p.evidence(), original);
        assert_eq!(p.admitted().loaded_source().unwrap(), original_source);
        assert_eq!(copy(&mut p, &mut frame), previous);

        // Navigation is valid on the old admitted source even while
        // the new draft was refused; it cannot relabel the chart.
        let at = p.button_rect(1).unwrap().center();
        click(&mut p, at, &mut frame);
        assert_eq!(p.admitted().loaded_source().unwrap(), original_source);
        assert_eq!(p.admitted().current, original.0.replay(original.1, 2).unwrap());
        assert_eq!(p.admitted().control, original.0.replay(original.1.without_replenishment(), 2).unwrap());
        let out = frame(&mut p, vec![]);
        assert!(visible(&out, original_height) && visible(&out, original_pigment));
        assert!(copy(&mut p, &mut frame).contains("Loaded pulses\t2\n"));

        // Admit the corrected actual same draft. Its virtual seed is four
        // annuli of height 512: area [1,3,5,7], 32/1024 inner and 256/1024
        // outer. Independent integer stock witness [16,48,640,896].
        set(&mut p, 4, 512, &mut frame);
        let at = p.button_rect(0).unwrap().center();
        click(&mut p, at, &mut frame);
        assert!(p.notice.is_none());
        assert_eq!(
            p.admitted().loaded_source().unwrap(),
            LoadedSource {
                annuli: 4,
                shape: Shape::Flat,
                peak: 512,
                retention: 512,
                pigment: Pigment::Rim,
                rich: 256,
                other: Some(32)
            }
        );
        assert_eq!(p.admitted().seed.reference(), &[512, 1536, 2560, 3584]);
        assert_eq!(p.admitted().seed.cells().iter().map(|c| c.mobile).collect::<Vec<_>>(), [16, 48, 640, 896]);
        let inv = p.admitted().seed.inventory();
        assert_eq!((inv.initial_solvent, inv.initial_pigment), (8192, 1600));
        let source_height = "Loaded annuli 4 · Initial peak height 512 · Loaded mobile retention ratio 512/1024";
        let source_pigment = "Loaded pigment distribution: Pigment-rich rim · Authored rich / uniform ratio 256/1024 · Authored other ratio 32/1024";
        let out = frame(&mut p, vec![]);
        assert!(visible(&out, source_height) && visible(&out, source_pigment));
        assert!(!visible(&out, original_height));
        let report = copy(&mut p, &mut frame);
        assert_ne!(report, previous);
        for exact in [
            "Loaded pulses\t2\n",
            "Annuli\t4\n",
            "Projected total area (pi omitted)\t16\n",
            "Height profile\tflat\n",
            "Initial peak height (virtual)\t512\n",
            "Mobile retention ratio (per 1024 solvent)\t512\n",
            "Pigment distribution\trim\n",
            "Authored rich/uniform pigment ratio (per 1024 solvent)\t256\n",
            "Authored other pigment ratio (per 1024 solvent)\t32\n",
        ] {
            assert!(report.contains(exact), "{exact}");
        }
        let mut lines = report.lines().skip_while(|line| !line.starts_with("annulus_from_center\t"));
        assert_eq!(lines.next().unwrap().split('\t').count(), 13);
        for (i, ratio) in [32_u32, 32, 256, 256].into_iter().enumerate() {
            let row: Vec<u32> = lines.next().unwrap().split('\t').map(|v| v.parse().unwrap()).collect();
            let s = p.admitted().seed.cells()[i];
            let a = p.admitted().current.after.cells()[i];
            let b = p.admitted().control.after.cells()[i];
            assert_eq!(
                row,
                [
                    i as u32 + 1,
                    2 * i as u32 + 1,
                    512,
                    ratio,
                    s.solvent,
                    s.mobile,
                    s.deposited,
                    a.solvent,
                    a.mobile,
                    a.deposited,
                    b.solvent,
                    b.mobile,
                    b.deposited
                ]
            );
        }
        assert!(lines.next().unwrap().starts_with("inventory\t"));
        for (kind, field) in [
            ("seed", &p.admitted().seed),
            ("with_replenishment", &p.admitted().current.after),
            ("without_replenishment", &p.admitted().control.after),
        ] {
            let row: Vec<_> = lines.next().unwrap().split('\t').collect();
            assert_eq!(row[0], kind);
            let v: Vec<u32> = row[1..].iter().map(|v| v.parse().unwrap()).collect();
            let inv = field.inventory();
            assert_eq!(
                v,
                [
                    inv.initial_solvent,
                    inv.retained_solvent,
                    inv.emitted_solvent,
                    inv.initial_pigment,
                    inv.mobile_pigment,
                    inv.deposited_pigment
                ]
            );
        }
        assert!(lines.next().is_none());

        // A later native Uniform edit hides its other-ratio input, not
        // the still-admitted rim's distinct chart provenance.
        let admitted = p.evidence();
        let at = p.source_hits.pigment[0].unwrap().center();
        click(&mut p, at, &mut frame);
        assert_eq!(p.draft.pigment, Pigment::Uniform);
        let out = frame(&mut p, vec![]);
        assert!(visible(&out, source_pigment));
        assert_eq!(p.evidence(), admitted);
        assert_eq!(copy(&mut p, &mut frame), report);
        let at = p.button_rect(0).unwrap().center();
        click(&mut p, at, &mut frame);
        assert!(p.admitted().loaded_source().unwrap().other.is_none());
        let uniform = copy(&mut p, &mut frame);
        assert!(
            uniform.contains("Pigment distribution\tuniform\n")
                && uniform.contains("Authored other pigment ratio (per 1024 solvent)\tinactive\n")
        );
        eprintln!(
            "NATIVE EVAPORATIVE RIM LOADED CHART CONDITIONS, DRAFT REFUSAL, NAVIGATION AND EXACT CLIPBOARD EXECUTED"
        );
    }

    #[test]
    fn native_rim_replay_exact_comparator_refusal_and_reset() {
        let mut p = RimDepositPanel::default();
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(1100., 1700.));
        let mut time = 0.;
        let mut frame = |p: &mut RimDepositPanel, events: Vec<egui::Event>| {
            time += 1. / 60.;
            let mut out = ctx.run_ui(
                egui::RawInput { screen_rect: Some(screen), time: Some(time), events, ..Default::default() },
                |ui| p.show(ui),
            );
            out.textures_delta.clear();
            assert!(!out.shapes.is_empty());
        };
        let click =
            |p: &mut RimDepositPanel, button: usize, frame: &mut dyn FnMut(&mut RimDepositPanel, Vec<egui::Event>)| {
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
        frame(&mut p, vec![]);
        let initial = p.evidence();
        click(&mut p, 1, &mut frame);
        let one = p.evidence();
        assert_eq!(one.2.receipts.len(), 1);
        assert_ne!(one.2.after, one.3.after);
        assert_eq!(one.2.after.inventory().emitted_solvent, one.3.after.inventory().emitted_solvent);
        click(&mut p, 1, &mut frame);
        click(&mut p, 2, &mut frame);
        assert_eq!(p.evidence(), one);
        p.draft.retention = 0;
        click(&mut p, 0, &mut frame);
        assert_eq!(p.notice, Some(lab::Error::Concentration));
        assert_eq!(p.evidence(), one);
        click(&mut p, 4, &mut frame);
        assert_eq!(p.evidence(), initial);
        p.draft = Draft { count: 8, shape: Shape::Flat, ..Draft::default() };
        p.requested = 128;
        click(&mut p, 0, &mut frame);
        assert_eq!(p.admitted().current.after.cells()[7].deposited, 1700);
        assert_eq!(p.admitted().control.after.cells()[7].deposited, 1080);
        assert!(shared_deposit_scale(&p.admitted().current.after, &p.admitted().control.after) > 0.);
        let loaded = p.evidence();
        p.draft.rates.edge = 0;
        frame(&mut p, vec![]);
        assert_eq!(p.evidence(), loaded);
        click(&mut p, 3, &mut frame);
        assert_eq!(p.admitted().current.after, loaded.2.after);
        assert_eq!(p.admitted().current.receipts.len(), 136);
    }
}
