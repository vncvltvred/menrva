//! Detached lateral paper pore-water comparison. Maps show exact virtual
//! field quantities only; no CanvasSession, real pigment, or artwork owner.
use egui::{Color32, Rect, Sense, Stroke, Ui, pos2, vec2};
use menrva_core::{
    paint_film_lab::lateral_paper::{self as lab, Axis, Comparison, Grid, Pattern, Setup, Stats, Transfer},
    tr,
};
const CURTIS: &str = "https://doi.org/10.1145/258734.258896";
const BLOCH: &str = "https://doi.org/10.3390/fib12070056";
const BARRIER: Color32 = Color32::from_rgb(85, 47, 51);
const SURFACE: Color32 = Color32::from_rgb(235, 230, 212);
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Map {
    #[default]
    Saturation,
    Labelled,
    Capacity,
    WetThreshold,
}
impl Map {
    const ALL: [Self; 4] = [Self::Saturation, Self::Labelled, Self::Capacity, Self::WetThreshold];
    fn name(self) -> &'static str {
        match self {
            Self::Saturation => tr("Pore occupancy"),
            Self::Labelled => tr("Labelled pore-water stock"),
            Self::Capacity => tr("Pore capacity"),
            Self::WetThreshold => tr("Wetness threshold"),
        }
    }
    fn receipt_name(self) -> &'static str {
        match self {
            Self::Saturation => "occupancy",       // i18n: literal — canonical TSV selector.
            Self::Labelled => "labelled",          // i18n: literal — canonical TSV selector.
            Self::Capacity => "capacity",          // i18n: literal — canonical TSV selector.
            Self::WetThreshold => "wet_threshold", // i18n: literal — canonical TSV selector.
        }
    }
    fn color(self, c: lab::Cell, threshold: u32) -> Color32 {
        if c.capacity == 0 {
            return BARRIER;
        }
        let v = match self {
            Self::Saturation => c.pore.volume * lab::Q / c.capacity,
            Self::Labelled => c.pore.labelled,
            Self::Capacity => c.capacity,
            Self::WetThreshold => {
                if Grid::wet(c, threshold) {
                    lab::Q
                } else {
                    0
                }
            }
        };
        let high = match self {
            Self::Saturation | Self::WetThreshold => [84u32, 188, 217],
            Self::Labelled => [226u32, 168, 68],
            Self::Capacity => [216u32, 216, 216],
        };
        let [r, g, b] = high.map(|m| (24 + (m - 24) * v / lab::Q) as u8);
        Color32::from_rgb(r, g, b)
    }
}
fn pattern_name(p: Pattern) -> &'static str {
    match p {
        Pattern::Uniform => tr("Uniform virtual paper"),
        Pattern::Stripes => tr("Alternating capacity stripes"),
        Pattern::Mottled => tr("Deterministic capacity mottling"),
        Pattern::GappedBarrier => tr("Impermeable barrier with two gaps"),
    }
}
fn pattern_receipt_name(p: Pattern) -> &'static str {
    match p {
        Pattern::Uniform => "uniform",              // i18n: literal — canonical TSV selector.
        Pattern::Stripes => "stripes",              // i18n: literal — canonical TSV selector.
        Pattern::Mottled => "mottled",              // i18n: literal — canonical TSV selector.
        Pattern::GappedBarrier => "gapped_barrier", // i18n: literal — canonical TSV selector.
    }
}
fn axis_receipt_name(a: Axis) -> &'static str {
    match a {
        Axis::Horizontal => "horizontal", // i18n: literal — canonical TSV selector.
        Axis::Vertical => "vertical",     // i18n: literal — canonical TSV selector.
    }
}
fn axis_name(a: Axis) -> &'static str {
    match a {
        Axis::Horizontal => tr("Horizontal preference"),
        Axis::Vertical => tr("Vertical preference"),
    }
}
fn error(e: lab::Error) -> &'static str {
    match e {
        lab::Error::Extent => tr("Paper grid dimensions outside the bounded study."),
        lab::Error::CellCount => tr("Paper cell count does not match the grid."),
        lab::Error::Stock => tr("Invalid water/labelled volume or pore capacity."),
        lab::Error::Rates => tr("Invalid absorption or directional conductance."),
        lab::Error::Setup => tr("Choose an odd side of 9–31 cells and bounded virtual stocks and rates."),
        lab::Error::Time => tr("Model pulse or batch outside the bounded timeline."),
        lab::Error::WetThreshold => tr("Wetness threshold outside 0–1024."),
    }
}
#[cfg(test)]
#[derive(Default)]
struct SourceHits {
    // Side, capacity, prewet, surface source, absorption and mean face rate.
    values: [Option<egui::Id>; 6],
    copy: Option<Rect>,
}
pub(super) struct LateralPaperPanel {
    draft: Setup,
    study: Comparison,
    requested: u32,
    threshold: u32,
    map: Map,
    notice: Option<lab::Error>,
    #[cfg(test)]
    buttons: [Option<Rect>; 5],
    #[cfg(test)]
    patterns: [Option<Rect>; 4],
    #[cfg(test)]
    maps: [Option<Rect>; 4],
    #[cfg(test)]
    source_hits: SourceHits,
}
impl Default for LateralPaperPanel {
    fn default() -> Self {
        let draft = Setup::default();
        Self {
            draft,
            study: Comparison::new(draft).expect("bounded lateral paper example"), // i18n: literal
            requested: 0,
            threshold: 256,
            map: Map::Saturation,
            notice: None,
            #[cfg(test)]
            buttons: [None; 5],
            #[cfg(test)]
            patterns: [None; 4],
            #[cfg(test)]
            maps: [None; 4],
            #[cfg(test)]
            source_hits: SourceHits::default(),
        }
    }
}
impl LateralPaperPanel {
    fn load(&mut self) {
        match Comparison::replay(self.draft, self.requested) {
            Ok(next) => {
                self.study = next;
                self.notice = None;
            }
            Err(e) => self.notice = Some(e),
        }
    }
    fn rewind(&mut self, to: u32) {
        match Comparison::replay(self.study.setup(), to) {
            Ok(next) => {
                self.study = next;
                self.requested = to;
                self.notice = None;
            }
            Err(e) => self.notice = Some(e),
        }
    }
    fn advance(&mut self, count: u32) {
        match self.study.advance(count) {
            Ok(()) => {
                self.requested = self.study.pulses();
                self.notice = None;
            }
            Err(e) => self.notice = Some(e),
        }
    }
    fn loaded_chart_receipt(&self) -> String {
        use std::fmt::Write as _;
        let setup = self.study.setup();
        let rates = setup.rates().expect("validated loaded paper rates"); // i18n: literal
        let variation = if matches!(setup.pattern, Pattern::Stripes | Pattern::Mottled) {
            setup.variation.to_string()
        } else {
            "inactive".to_owned() // i18n: literal — canonical TSV value.
        };
        let mut out = format!(
            "Lateral paper — loaded comparison and exact virtual chart stocks; not measured paper, elapsed time or pigment flow.\nLoaded pulses\t{}\nGrid side\t{}\nPattern\t{}\nNominal capacity per cell\t{}\nActive capacity variation (per 1024)\t{}\nInitial pore occupancy (per 1024)\t{}\nCentral surface-water stock\t{}\nShared loaded surface absorption cap per cell per pulse\t{}\nAuthored mean face rate (per 1024)\t{}\nAuthored directional bias (per 1024)\t{}\nPreferred axis\t{}\nDirectional horizontal face rate (per 1024)\t{}\nDirectional vertical face rate (per 1024)\t{}\nIsotropic horizontal face rate (per 1024)\t{}\nIsotropic vertical face rate (per 1024)\t{}\nDisplay-only map\t{}\nDisplay-only wetness threshold (per 1024)\t{}\n", // i18n: literal — canonical scientific TSV schema.
            self.study.pulses(),
            setup.side,
            pattern_receipt_name(setup.pattern),
            setup.capacity,
            variation,
            setup.prewet,
            setup.source,
            rates[0].absorption,
            setup.base,
            setup.anisotropy,
            axis_receipt_name(setup.axis),
            rates[0].horizontal,
            rates[0].vertical,
            rates[1].horizontal,
            rates[1].vertical,
            self.map.receipt_name(),
            self.threshold
        );
        out.push_str("The loaded cap bounds local old surface-to-pore admission per cell each pulse. Cumulative absorption and lateral transfer are actual sums of admitted volumes, not the cap or unique water parcels. Map and wetness threshold are display-only.\n"); // i18n: literal — canonical scientific TSV provenance.
        out.push_str("trial\tpore_capacity\tpore_water\tsurface_water\tlabelled_pore\tlabelled_surface\twet_cells\twet_bounds_zero_based_inclusive\tlabelled_moment_x4_x\tlabelled_moment_x4_y\tmean_square_displacement_x\tmean_square_displacement_y\tcumulative_absorbed\tcumulative_labelled_absorbed\tcumulative_lateral\tcumulative_labelled_lateral\n"); // i18n: literal — canonical scientific TSV schema.
        let transfers = self.study.transfers();
        let fields = self.study.fields();
        for (name, grid, transfer) in [
            ("seed", self.study.seed(), Transfer::default()),
            ("directional", &fields[0], transfers[0]),
            ("isotropic", &fields[1], transfers[1]),
        ] {
            let s = grid.stats(self.threshold).expect("bounded display threshold"); // i18n: literal
            let bounds =
                s.wet_bounds.map_or_else(|| "none".to_owned(), |[x0, y0, x1, y1]| format!("{x0},{y0},{x1},{y1}")); // i18n: literal — canonical TSV value.
            let [dx, dy] = s.mean_square_displacement().map_or_else(
                || ["undefined".to_owned(), "undefined".to_owned()], // i18n: literal — canonical TSV value.
                |v| v.map(|n| n.to_string()),
            );
            let _ = writeln!(
                out,
                "{name}\t{}\t{}\t{}\t{}\t{}\t{}\t{bounds}\t{}\t{}\t{dx}\t{dy}\t{}\t{}\t{}\t{}",
                s.capacity,
                s.pore,
                s.surface,
                s.labelled_pore,
                s.labelled_surface,
                s.wet_cells,
                s.labelled_moment_x4[0],
                s.labelled_moment_x4[1],
                transfer.absorbed,
                transfer.labelled_absorbed,
                transfer.lateral,
                transfer.labelled_lateral
            );
        }
        out.push_str("x_zero_based\ty_zero_based\tshared_capacity\tseed_pore\tseed_labelled_pore\tseed_surface\tseed_labelled_surface\tdirectional_pore\tdirectional_labelled_pore\tdirectional_surface\tdirectional_labelled_surface\tisotropic_pore\tisotropic_labelled_pore\tisotropic_surface\tisotropic_labelled_surface\n"); // i18n: literal — canonical scientific TSV schema.
        let seed = self.study.seed();
        let (w, _) = seed.extent();
        for (i, s) in seed.cells().iter().enumerate() {
            let a = fields[0].cells()[i];
            let b = fields[1].cells()[i];
            let _ = writeln!(
                out,
                "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                i % w,
                i / w,
                s.capacity,
                s.pore.volume,
                s.pore.labelled,
                s.surface.volume,
                s.surface.labelled,
                a.pore.volume,
                a.pore.labelled,
                a.surface.volume,
                a.surface.labelled,
                b.pore.volume,
                b.pore.labelled,
                b.surface.volume,
                b.surface.labelled
            );
        }
        out
    }

    #[cfg(test)]
    pub(super) fn evidence(&self) -> Comparison {
        self.study.clone()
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
        ui.heading(tr("Watercolor · lateral paper transport"));
        ui.small(tr("A detached two-dimensional capillary-inspired experiment, separating the finite surface pool from water in paper pores. The passive label marks source water only. It is not an actual pigment, dry watercolor stain, fluid velocity, real paper model, or an oil-paint layer."));
        ui.horizontal_wrapped(|ui| {
            ui.hyperlink_to(tr("Curtis et al. (1997) · capillary layer"), CURTIS);
            ui.hyperlink_to(tr("Bloch et al. (2024) · fibre anisotropy"), BLOCH);
        });
        ui.separator();
        ui.strong(tr("Virtual paper draft"));
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Grid side · odd"));
            let _side =
                ui.add(egui::DragValue::new(&mut self.draft.side).range(lab::MIN_STUDY_SIDE..=lab::MAX_SIDE).speed(2.));
            ui.label(tr("Nominal capacity / cell"));
            let _capacity = ui.add(egui::DragValue::new(&mut self.draft.capacity).range(1..=lab::Q));
            #[cfg(test)]
            {
                self.source_hits.values[0] = Some(_side.id);
                self.source_hits.values[1] = Some(_capacity.id);
            }
            ui.label(tr("Capacity variation / 1024"));
            ui.add_enabled(
                matches!(self.draft.pattern, Pattern::Stripes | Pattern::Mottled),
                egui::DragValue::new(&mut self.draft.variation).range(0..=lab::Q),
            );
        });
        ui.horizontal_wrapped(|ui| {
            for (i, p) in
                [Pattern::Uniform, Pattern::Stripes, Pattern::Mottled, Pattern::GappedBarrier].into_iter().enumerate()
            {
                let r = ui.selectable_value(&mut self.draft.pattern, p, pattern_name(p));
                #[cfg(test)]
                {
                    self.patterns[i] = Some(r.rect);
                }
                #[cfg(not(test))]
                let _ = i;
            }
        });
        ui.small(tr("Capacity variation lowers pore capacity in stripes or mottling. At maximum variation, every non-barrier cell retains at least one capacity quantum; only an explicit impermeable barrier has zero capacity. Variation is inactive for uniform and barrier patterns."));
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Initial pore occupancy / 1024"));
            let _prewet = ui.add(egui::DragValue::new(&mut self.draft.prewet).range(0..=lab::Q));
            ui.label(tr("Central surface-water stock"));
            let _source = ui.add(egui::DragValue::new(&mut self.draft.source).range(0..=lab::MAX_SURFACE));
            ui.label(tr("Surface absorption cap / pulse"));
            let _absorption = ui.add(egui::DragValue::new(&mut self.draft.absorption).range(0..=lab::Q));
            #[cfg(test)]
            {
                self.source_hits.values[2] = Some(_prewet.id);
                self.source_hits.values[3] = Some(_source.id);
                self.source_hits.values[4] = Some(_absorption.id);
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Mean face rate / 1024"));
            let _base = ui.add(egui::DragValue::new(&mut self.draft.base).range(0..=lab::MAX_BASE));
            #[cfg(test)]
            {
                self.source_hits.values[5] = Some(_base.id);
            }
            ui.label(tr("Directional bias / 1024"));
            ui.add(egui::DragValue::new(&mut self.draft.anisotropy).range(0..=lab::Q));
            for a in [Axis::Horizontal, Axis::Vertical] {
                ui.selectable_value(&mut self.draft.axis, a, axis_name(a));
            }
        });
        ui.small(tr("The directional trial changes horizontal and vertical rate by equal and opposite amounts; the control uses the mean rate in both directions. Pattern, capacity, initial pore water, source water and absorption are identical. The pore threshold below is display-only, never a transport gate."));
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Replay draft to pulse"));
            ui.add(egui::DragValue::new(&mut self.requested).range(0..=lab::MAX_PULSES));
            let r = ui.button(tr("Load / replay paper draft"));
            #[cfg(test)]
            {
                self.buttons[0] = Some(r.rect);
            }
            if r.clicked() {
                self.load();
            }
        });
        if self.draft != self.study.setup() {
            ui.small(tr(
                "Draft changed; load explicitly. Both live comparisons still hold the previous loaded parameters.",
            ));
        }
        ui.separator();
        let n = self.study.pulses();
        ui.horizontal_wrapped(|ui| {
            let r = ui.add_enabled(n < lab::MAX_PULSES, egui::Button::new(tr("Advance one pulse")));
            #[cfg(test)]
            {
                self.buttons[1] = Some(r.rect);
            }
            if r.clicked() {
                self.advance(1);
            }
            let r = ui.add_enabled(n > 0, egui::Button::new(tr("Return one pulse")));
            #[cfg(test)]
            {
                self.buttons[2] = Some(r.rect);
            }
            if r.clicked() {
                self.rewind(n - 1);
            }
            let r = ui.add_enabled(n < lab::MAX_PULSES, egui::Button::new(tr("Advance eight pulses")));
            #[cfg(test)]
            {
                self.buttons[3] = Some(r.rect);
            }
            if r.clicked() {
                self.advance((lab::MAX_PULSES - n).min(8));
            }
            let r = ui.button(tr("Reset loaded paper sample"));
            #[cfg(test)]
            {
                self.buttons[4] = Some(r.rect);
            }
            if r.clicked() {
                self.rewind(0);
            }
        });
        if let Some(e) = self.notice {
            ui.colored_label(ui.visuals().error_fg_color, error(e));
        }
        ui.label(format!("{}: {}", tr("Completed model pulses"), self.study.pulses()));
        ui.small(format!(
            "{}: {} · {}",
            tr("Loaded paper"),
            pattern_name(self.study.setup().pattern),
            axis_name(self.study.setup().axis)
        ));
        let rates = self.study.setup().rates().expect("validated loaded paper rates"); // i18n: literal
        ui.monospace(format!(
            "{}: x {} / y {} · {}: x {} / y {}",
            tr("Directional"),
            rates[0].horizontal,
            rates[0].vertical,
            tr("Isotropic control"),
            rates[1].horizontal,
            rates[1].vertical
        ));
        ui.monospace(format!("{}: {}", tr("Shared loaded surface absorption cap / cell / pulse"), rates[0].absorption));
        ui.small(tr("This is a loaded upper bound on local old surface-water admission in both trials. Cumulative absorption below is the actual admitted stock over completed pulses, not the cap."));
        ui.horizontal_wrapped(|ui| {
            for (i, map) in Map::ALL.into_iter().enumerate() {
                let r = ui.selectable_value(&mut self.map, map, map.name());
                #[cfg(test)]
                {
                    self.maps[i] = Some(r.rect);
                }
                #[cfg(not(test))]
                let _ = i;
            }
            ui.label(tr("Pore wetness threshold / 1024"));
            ui.add(egui::DragValue::new(&mut self.threshold).range(0..=lab::Q));
        });
        ui.small(tr("Display-only pore wetness: 0 counts every cell with any nonzero pore water; 1024 counts only fully saturated pores. Surface water alone does not count, and capacity-zero barriers never count."));
        ui.small(tr("Common map scale: occupancy and threshold use saturation relative to local capacity; labelled stock and capacity use whole-cell quanta out of 1024. Dark end is the zero scale (small nonzero values can share a display code), red means blocked pore, white ring means nonzero surface water. Colours identify model quantities, not pigment or display calibration."));
        let seed = self.study.seed().stats(self.threshold).expect("bounded display threshold"); // i18n: literal
        ui.label(format!(
            "{}: {} · {}: {} · {}: {}",
            tr("Initial total water"),
            seed.water(),
            tr("Initial labelled water"),
            seed.labelled(),
            tr("Total pore capacity"),
            seed.capacity
        ));
        let copy = ui.button(tr("Copy loaded paper chart data (TSV)"));
        #[cfg(test)]
        {
            self.source_hits.copy = Some(copy.rect);
        }
        if copy.clicked() {
            ui.ctx().copy_text(self.loaded_chart_receipt());
        }
        let titles = [tr("Directional"), tr("Isotropic control")];
        let cumulative = self.study.transfers();
        if ui.available_width() >= 520. {
            ui.columns(2, |columns| {
                for i in 0..2 {
                    trial(&mut columns[i], titles[i], &self.study.fields()[i], cumulative[i], self.map, self.threshold);
                }
            });
        } else {
            for i in 0..2 {
                trial(ui, titles[i], &self.study.fields()[i], cumulative[i], self.map, self.threshold);
            }
        }
        ui.small(tr("Water amounts are conserved integer quanta with closed edges. Old surface water is admitted into old pore headroom. Each lateral face uses old normalized occupancy and a bounded share of remaining old receiver headroom. New arrivals cannot relay in that pulse. A deterministic prefix allocates old labelled volume across admitted faces, which can produce one-quantum directional label asymmetries."));
        ui.small(tr("Label displacement is a mean-square distance of labelled pore water from the initial central source, in virtual cell². It excludes surface stock; the two trials can admit different labelled pore volume. It is not measured diffusivity. No evaporation, shallow-water or pigment flow, adsorption, swelling, dry stain, actual time, real fibre calibration, treatment or artwork change is predicted."));
    }
}
fn trial(ui: &mut Ui, title: &str, g: &Grid, flux: Transfer, map: Map, threshold: u32) {
    ui.strong(title);
    field_map(ui, g, map, threshold);
    let stats = g.stats(threshold).expect("bounded field display threshold"); // i18n: literal
    metrics(ui, stats, flux);
}
fn field_map(ui: &mut Ui, g: &Grid, map: Map, threshold: u32) {
    let (w, h) = g.extent();
    let side = ui.available_width().clamp(1., 300.);
    let (rect, _) = ui.allocate_exact_size(vec2(side, side), Sense::hover());
    if side < 2. {
        return;
    }
    let cw = rect.width() / w as f32;
    let ch = rect.height() / h as f32;
    let painter = ui.painter();
    for (i, &c) in g.cells().iter().enumerate() {
        let x = i % w;
        let y = i / w;
        // Shared exact cell edge expression for both adjoining cells avoids
        // introducing rendering gaps into the displayed inventory map.
        let r = Rect::from_min_max(
            pos2(rect.left() + x as f32 * cw, rect.top() + y as f32 * ch),
            pos2(rect.left() + (x + 1) as f32 * cw, rect.top() + (y + 1) as f32 * ch),
        );
        painter.rect_filled(r, 0., map.color(c, threshold));
        if c.surface.volume != 0 {
            painter.circle_stroke(r.center(), (cw.min(ch) * 0.3).max(1.), Stroke::new(1., SURFACE));
        }
    }
}
fn metrics(ui: &mut Ui, s: Stats, t: Transfer) {
    ui.strong(format!("{}: {} · {}: {}", tr("Total water"), s.water(), tr("Labelled water"), s.labelled()));
    ui.label(format!("{}: {} · {}: {}", tr("Pores"), s.pore, tr("Surface"), s.surface));
    ui.label(format!(
        "{}: {} · {}: {}",
        tr("Labelled in pores"),
        s.labelled_pore,
        tr("Labelled at surface"),
        s.labelled_surface
    ));
    ui.label(format!("{}: {} · {}: {}", tr("Wet cells"), s.wet_cells, tr("Pore capacity"), s.capacity));
    if let Some([x0, y0, x1, y1]) = s.wet_bounds {
        ui.label(format!("{}: {} × {}", tr("Wet extent in cells"), x1 - x0 + 1, y1 - y0 + 1));
    } else {
        ui.small(tr("No cell meets this wetness threshold."));
    }
    if let Some([x, y]) = s.mean_square_displacement() {
        ui.monospace(format!("{}: x {:.6} · y {:.6}", tr("Label mean-square displacement"), x, y));
    } else {
        ui.small(tr("No labelled pore water; displacement undefined."));
    }
    ui.label(format!(
        "{}: {} · {}: {}",
        tr("Cumulative surface absorption"),
        t.absorbed,
        tr("Labelled"),
        t.labelled_absorbed
    ));
    ui.label(format!(
        "{}: {} · {}: {}",
        tr("Cumulative lateral transfer"),
        t.lateral,
        tr("Labelled"),
        t.labelled_lateral
    ));
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Modifiers, PointerButton, Pos2, RawInput};
    #[test]
    fn native_pore_threshold_map_and_capacity_extremes_are_exact_display_only() {
        let c = |capacity, pore, surface| lab::Cell {
            capacity,
            pore: lab::Water { volume: pore, labelled: 0 },
            surface: lab::Water { volume: surface, labelled: 0 },
        };
        let cells = vec![c(0, 0, 8), c(4, 0, 8), c(4, 1, 0), c(4, 4, 0), c(1, 1, 0), c(4, 0, 0)];
        let g = Grid::new(3, 2, cells.clone()).unwrap();
        assert_eq!(g.stats(0).unwrap().wet_cells, 3);
        assert_eq!(g.stats(256).unwrap().wet_cells, 3);
        assert_eq!(g.stats(257).unwrap().wet_cells, 2);
        assert_eq!(g.stats(lab::Q).unwrap().wet_cells, 2);
        assert_eq!(g.stats(lab::Q + 1), Err(lab::Error::WetThreshold));
        assert_eq!(g.stats(0).unwrap().water(), g.stats(lab::Q).unwrap().water());
        assert_eq!(Map::WetThreshold.color(cells[0], 0), BARRIER);
        assert_eq!(Map::WetThreshold.color(cells[0], lab::Q), BARRIER);
        assert_eq!(Map::WetThreshold.color(cells[1], 0), Map::WetThreshold.color(cells[5], 0));
        assert_ne!(Map::WetThreshold.color(cells[2], 0), Map::WetThreshold.color(cells[2], lab::Q));
        assert_eq!(Map::WetThreshold.color(cells[3], lab::Q), Map::WetThreshold.color(cells[4], lab::Q));
        assert_eq!(g.cells(), cells.as_slice());

        let stripes =
            Setup { side: 9, capacity: 512, variation: lab::Q, pattern: Pattern::Stripes, ..Setup::default() };
        let stripe_grid = Comparison::new(stripes).unwrap();
        assert!(
            stripe_grid
                .seed()
                .cells()
                .iter()
                .enumerate()
                .all(|(i, c)| { c.capacity == if i % stripes.side % 2 == 0 { stripes.capacity } else { 1 } })
        );
        let mottled = Setup { pattern: Pattern::Mottled, ..stripes };
        assert!(Comparison::new(mottled).unwrap().seed().cells().iter().all(|c| c.capacity >= 1));
        let barrier = Setup { pattern: Pattern::GappedBarrier, ..stripes };
        let b = Comparison::new(barrier).unwrap();
        assert_eq!(b.seed().cells().iter().filter(|c| c.capacity == 0).count(), barrier.side - 2);
        assert!(b.seed().cells().iter().all(|c| c.capacity == 0 || c.capacity == barrier.capacity));

        let mut p = LateralPaperPanel::default();
        p.draft = stripes;
        p.load();
        let loaded = p.evidence();
        p.map = Map::WetThreshold;
        let ctx = egui::Context::default();
        for threshold in [0, 256, lab::Q] {
            p.threshold = threshold;
            let out = ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1100., 1800.))),
                    ..Default::default()
                },
                |ui| p.show(ui),
            );
            fn contains(sh: &egui::Shape, text: &str) -> bool {
                match sh {
                    egui::Shape::Text(t) => t.galley.text().contains(text),
                    egui::Shape::Vec(v) => v.iter().any(|s| contains(s, text)),
                    _ => false,
                }
            }
            for words in [
                tr("Pore wetness threshold / 1024"),
                tr(
                    "Display-only pore wetness: 0 counts every cell with any nonzero pore water; 1024 counts only fully saturated pores. Surface water alone does not count, and capacity-zero barriers never count.",
                ),
                tr(
                    "Capacity variation lowers pore capacity in stripes or mottling. At maximum variation, every non-barrier cell retains at least one capacity quantum; only an explicit impermeable barrier has zero capacity. Variation is inactive for uniform and barrier patterns.",
                ),
            ] {
                assert!(out.shapes.iter().any(|s| contains(&s.shape, words)));
            }
            assert_eq!(p.evidence(), loaded);
        }
    }

    #[test]
    fn native_lateral_paper_loaded_absorption_cap_distinct_from_actual_stock_and_exact_copy() {
        use egui::{
            FullOutput, OutputCommand, Shape,
            accesskit::{Action, ActionData, ActionRequest, TreeId},
        };
        let mut p = LateralPaperPanel::default();
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1100., 2500.));
        let mut time = 0.;
        let mut frame = |p: &mut LateralPaperPanel, events| {
            time += 1. / 60.;
            let mut out = ctx
                .run_ui(RawInput { screen_rect: Some(screen), time: Some(time), events, ..Default::default() }, |ui| {
                    p.show(ui)
                });
            out.textures_delta.clear();
            out
        };
        let click = |p: &mut LateralPaperPanel,
                     at: Pos2,
                     frame: &mut dyn FnMut(&mut LateralPaperPanel, Vec<Event>) -> FullOutput| {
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
        let set = |p: &mut LateralPaperPanel,
                   field: usize,
                   value: u32,
                   frame: &mut dyn FnMut(&mut LateralPaperPanel, Vec<Event>) -> FullOutput| {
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
        let copy = |p: &mut LateralPaperPanel,
                    frame: &mut dyn FnMut(&mut LateralPaperPanel, Vec<Event>) -> FullOutput| {
            let at = p.source_hits.copy.unwrap().center();
            click(p, at, frame)
                .platform_output
                .commands
                .into_iter()
                .find_map(|cmd| match cmd {
                    OutputCommand::CopyText(text) => Some(text),
                    _ => None,
                })
                .expect("actual loaded paper clipboard action")
        };
        fn has_text(shape: &Shape, query: &str) -> bool {
            match shape {
                Shape::Text(t) => t.galley.text() == query,
                Shape::Vec(children) => children.iter().any(|s| has_text(s, query)),
                _ => false,
            }
        }
        let visible = |out: &FullOutput, query: &str| out.shapes.iter().any(|s| has_text(&s.shape, query));
        let cap_label = |cap| format!("Shared loaded surface absorption cap / cell / pulse: {cap}");
        let cumulative_label = |water| format!("Cumulative surface absorption: {water} · Labelled: {water}");
        // Independent zero-face model: center starts with 450 pore water,
        // 450 headroom and all 4096 labelled stock on surface. Sum of
        // admitted old-surface stock after p pulses is min(cap*p,450).
        let verify = |p: &LateralPaperPanel, cap: u32, pulses: u32, absorbed: u32| {
            assert_eq!(p.study.pulses(), pulses);
            let setup = p.study.setup();
            assert_eq!(
                (setup.side, setup.capacity, setup.prewet, setup.source, setup.base, setup.absorption),
                (9, 900, 512, 4096, 0, cap)
            );
            assert_eq!(setup.pattern, Pattern::Uniform);
            let rates = setup.rates().unwrap();
            for r in rates {
                assert_eq!((r.absorption, r.horizontal, r.vertical), (cap, 0, 0));
            }
            assert_eq!(p.study.seed().stats(0).unwrap().pore, 36450);
            for (i, g) in p.study.fields().iter().enumerate() {
                let s = g.stats(p.threshold).unwrap();
                assert_eq!(
                    (s.capacity, s.pore, s.surface, s.labelled_pore, s.labelled_surface, s.water(), s.labelled()),
                    (
                        72900,
                        36450 + u64::from(absorbed),
                        4096 - u64::from(absorbed),
                        u64::from(absorbed),
                        4096 - u64::from(absorbed),
                        40546,
                        4096
                    )
                );
                assert_eq!(s.wet_cells, 81);
                assert_eq!(s.wet_bounds, Some([0, 0, 8, 8]));
                assert_eq!(s.labelled_moment_x4, [0, 0]);
                assert_eq!(s.mean_square_displacement(), (absorbed > 0).then_some([0., 0.]));
                assert_eq!(
                    p.study.transfers()[i],
                    Transfer {
                        absorbed: u64::from(absorbed),
                        labelled_absorbed: u64::from(absorbed),
                        lateral: 0,
                        labelled_lateral: 0,
                    }
                );
                assert_eq!(
                    g.cells()[40],
                    lab::Cell {
                        capacity: 900,
                        pore: lab::Water { volume: 450 + absorbed, labelled: absorbed },
                        surface: lab::Water { volume: 4096 - absorbed, labelled: 4096 - absorbed }
                    }
                );
                assert!(
                    g.cells()
                        .iter()
                        .enumerate()
                        .filter(|(j, _)| *j != 40)
                        .all(|(_, c)| c.pore.volume == 450 && c.pore.labelled == 0 && c.surface.volume == 0)
                );
            }
            assert_eq!(p.study.fields()[0], p.study.fields()[1]);
        };
        let verify_report = |p: &LateralPaperPanel, text: &str, cap: u32, pulses: u32, absorbed: u32| {
            for exact in [
                format!("Loaded pulses\t{pulses}\n"),
                format!("Shared loaded surface absorption cap per cell per pulse\t{cap}\n"),
                "Grid side\t9\n".to_owned(),
                "Pattern\tuniform\n".to_owned(),
                "Nominal capacity per cell\t900\n".to_owned(),
                "Active capacity variation (per 1024)\tinactive\n".to_owned(),
                "Initial pore occupancy (per 1024)\t512\n".to_owned(),
                "Central surface-water stock\t4096\n".to_owned(),
                "Directional horizontal face rate (per 1024)\t0\n".to_owned(),
                "Directional vertical face rate (per 1024)\t0\n".to_owned(),
                "Isotropic horizontal face rate (per 1024)\t0\n".to_owned(),
                "Isotropic vertical face rate (per 1024)\t0\n".to_owned(),
            ] {
                assert!(text.contains(&exact), "{exact}");
            }
            let mut lines = text.lines().skip_while(|l| !l.starts_with("trial\t"));
            assert_eq!(lines.next().unwrap().split('\t').count(), 16);
            let seed: Vec<_> = lines.next().unwrap().split('\t').collect();
            assert_eq!(seed[0], "seed");
            assert_eq!(&seed[10..16], &["undefined", "undefined", "0", "0", "0", "0"]);
            for name in ["directional", "isotropic"] {
                let row: Vec<_> = lines.next().unwrap().split('\t').collect();
                assert_eq!(row[0], name);
                assert_eq!(row[2].parse::<u64>().unwrap(), 36450 + u64::from(absorbed));
                assert_eq!(row[3].parse::<u32>().unwrap(), 4096 - absorbed);
                assert_eq!(row[4].parse::<u32>().unwrap(), absorbed);
                assert_eq!(&row[8..10], &["0", "0"]);
                assert_eq!(row[10], if absorbed == 0 { "undefined" } else { "0" });
                assert_eq!(row[11], if absorbed == 0 { "undefined" } else { "0" });
                assert_eq!(row[12].parse::<u32>().unwrap(), absorbed);
                assert_eq!(row[13].parse::<u32>().unwrap(), absorbed);
                assert_eq!(&row[14..16], &["0", "0"]);
            }
            assert_eq!(lines.next().unwrap().split('\t').count(), 15);
            for i in 0..81 {
                let row: Vec<u32> = lines.next().unwrap().split('\t').map(|v| v.parse().unwrap()).collect();
                let s = p.study.seed().cells()[i];
                let a = p.study.fields()[0].cells()[i];
                let b = p.study.fields()[1].cells()[i];
                assert_eq!(
                    row,
                    [
                        i as u32 % 9,
                        i as u32 / 9,
                        s.capacity,
                        s.pore.volume,
                        s.pore.labelled,
                        s.surface.volume,
                        s.surface.labelled,
                        a.pore.volume,
                        a.pore.labelled,
                        a.surface.volume,
                        a.surface.labelled,
                        b.pore.volume,
                        b.pore.labelled,
                        b.surface.volume,
                        b.surface.labelled
                    ]
                );
            }
            assert!(lines.next().is_none());
        };
        let _ = frame(&mut p, vec![]);
        let _ = frame(&mut p, vec![]);
        for (field, value) in [(0, 9), (1, 900), (2, 512), (3, 4096), (4, 128), (5, 0)] {
            set(&mut p, field, value, &mut frame);
        }
        let at = p.button_rect(0).unwrap().center();
        click(&mut p, at, &mut frame);
        assert!(p.notice.is_none());
        verify(&p, 128, 0, 0);
        let at = p.button_rect(1).unwrap().center();
        click(&mut p, at, &mut frame);
        verify(&p, 128, 1, 128);
        let out = frame(&mut p, vec![]);
        assert!(visible(&out, &cap_label(128)) && visible(&out, &cumulative_label(128)));
        let old = p.evidence();
        let one128 = copy(&mut p, &mut frame);
        assert_eq!(one128, p.loaded_chart_receipt());
        verify_report(&p, &one128, 128, 1, 128);

        // A different native draft cap, then an invalid even grid, must
        // leave the loaded cap and actual old cumulative stock distinct.
        set(&mut p, 4, 256, &mut frame);
        assert_eq!(p.draft.absorption, 256);
        let out = frame(&mut p, vec![]);
        assert!(visible(&out, &cap_label(128)) && !visible(&out, &cap_label(256)));
        assert_eq!(copy(&mut p, &mut frame), one128);
        set(&mut p, 0, 10, &mut frame);
        let at = p.button_rect(0).unwrap().center();
        click(&mut p, at, &mut frame);
        assert_eq!(p.notice, Some(lab::Error::Setup));
        assert_eq!(p.evidence(), old);
        assert_eq!(copy(&mut p, &mut frame), one128);
        let at = p.button_rect(1).unwrap().center();
        click(&mut p, at, &mut frame);
        verify(&p, 128, 2, 256);
        let out = frame(&mut p, vec![]);
        assert!(visible(&out, &cap_label(128)) && visible(&out, &cumulative_label(256)));
        let two128_state = p.evidence();
        let two128 = copy(&mut p, &mut frame);
        verify_report(&p, &two128, 128, 2, 256);

        // Successful load of corrected 9x9 draft uses its actual cap 256.
        // On pulse 2 old headroom is only 194, so actual cumulative=450.
        set(&mut p, 0, 9, &mut frame);
        let at = p.button_rect(0).unwrap().center();
        click(&mut p, at, &mut frame);
        assert!(p.notice.is_none());
        verify(&p, 256, 2, 450);
        let out = frame(&mut p, vec![]);
        assert!(visible(&out, &cap_label(256)) && visible(&out, &cumulative_label(450)));
        let two256_state = p.evidence();
        let two256 = copy(&mut p, &mut frame);
        verify_report(&p, &two256, 256, 2, 450);

        // The actual loaded rewind to pulse 1 has exactly the same
        // fields and cumulative transfers as cap128 at pulse 2. Only
        // the explicit receipt conditions distinguish the experiments.
        let at = p.button_rect(2).unwrap().center();
        click(&mut p, at, &mut frame);
        verify(&p, 256, 1, 256);
        assert_eq!(p.study.fields(), two128_state.fields());
        assert_eq!(p.study.transfers(), two128_state.transfers());
        let one256 = copy(&mut p, &mut frame);
        verify_report(&p, &one256, 256, 1, 256);
        assert_ne!(one256, two128);
        // With identical fields and transfers, removing the two true
        // distinguishing loaded inputs makes these chart receipts equal.
        assert_eq!(
            one256.replacen("Loaded pulses\t1\n", "Loaded pulses\t2\n", 1).replacen(
                "Shared loaded surface absorption cap per cell per pulse\t256\n",
                "Shared loaded surface absorption cap per cell per pulse\t128\n",
                1
            ),
            two128
        );
        let at = p.button_rect(1).unwrap().center();
        click(&mut p, at, &mut frame);
        assert_eq!(p.evidence(), two256_state);
        assert_eq!(copy(&mut p, &mut frame), two256);
        let at = p.button_rect(4).unwrap().center();
        click(&mut p, at, &mut frame);
        verify(&p, 256, 0, 0);
        let reset = copy(&mut p, &mut frame);
        verify_report(&p, &reset, 256, 0, 0);
        let reset_state = p.evidence();
        let at = p.maps[1].unwrap().center();
        click(&mut p, at, &mut frame);
        assert_eq!(p.map, Map::Labelled);
        assert_eq!(p.evidence(), reset_state);
        let labelled = copy(&mut p, &mut frame);
        assert_eq!(labelled, reset.replacen("Display-only map\toccupancy\n", "Display-only map\tlabelled\n", 1));
        eprintln!(
            "NATIVE LATERAL PAPER EXACT LOADED ABSORPTION CAP, REFUSED DRAFT, ACTUAL STOCK DISCRIMINATOR AND CLIPBOARD EXECUTED"
        );
    }

    #[test]
    fn native_paper_compare_load_old_draft_map_replay_and_refusal() {
        let mut p = LateralPaperPanel::default();
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1100., 1700.));
        let mut time = 0.;
        let mut frame = |p: &mut LateralPaperPanel, events: Vec<Event>| {
            time += 1. / 60.;
            let mut out = ctx
                .run_ui(RawInput { screen_rect: Some(screen), time: Some(time), events, ..Default::default() }, |ui| {
                    p.show(ui)
                });
            out.textures_delta.clear();
            assert!(!out.shapes.is_empty());
        };
        let at = |p: &mut LateralPaperPanel, r: Rect, frame: &mut dyn FnMut(&mut LateralPaperPanel, Vec<Event>)| {
            let pos = r.center();
            assert!(screen.contains(pos));
            let pointer = |pressed| {
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE },
                ]
            };
            frame(p, pointer(true));
            frame(p, pointer(false));
            frame(p, vec![]);
        };
        let button =
            |p: &mut LateralPaperPanel, i: usize, frame: &mut dyn FnMut(&mut LateralPaperPanel, Vec<Event>)| {
                frame(p, vec![]);
                let r = p.buttons[i].unwrap();
                at(p, r, frame);
            };
        frame(&mut p, vec![]);
        let initial = p.evidence();
        frame(&mut p, vec![]);
        assert_eq!(p.evidence(), initial);
        button(&mut p, 1, &mut frame);
        assert_eq!(p.study.pulses(), 1);
        for g in p.study.fields() {
            assert_eq!(g.stats(0).unwrap().labelled_pore, 256);
            assert_eq!(g.stats(0).unwrap().water(), initial.seed().stats(0).unwrap().water());
        }
        let one = p.evidence();
        button(&mut p, 3, &mut frame);
        assert_eq!(p.evidence(), Comparison::replay(initial.setup(), 9).unwrap());
        let nine = p.evidence();
        let map = p.maps[1].unwrap();
        at(&mut p, map, &mut frame);
        assert_eq!(p.map, Map::Labelled);
        assert_eq!(p.evidence(), nine);
        button(&mut p, 2, &mut frame);
        assert_eq!(p.evidence(), Comparison::replay(initial.setup(), 8).unwrap());
        let eight = p.evidence();
        let pattern = p.patterns[3].unwrap();
        at(&mut p, pattern, &mut frame);
        assert_eq!(p.draft.pattern, Pattern::GappedBarrier);
        assert_eq!(p.evidence(), eight);
        button(&mut p, 0, &mut frame);
        let loaded = p.evidence();
        assert_eq!(loaded.pulses(), 8);
        assert_eq!(loaded.setup().pattern, Pattern::GappedBarrier);
        assert_ne!(loaded, eight);
        assert_eq!(loaded, Comparison::replay(p.draft, 8).unwrap());
        p.draft.side = 10; // actual Load must refuse even if external draft is even
        button(&mut p, 0, &mut frame);
        assert_eq!(p.notice, Some(lab::Error::Setup));
        assert_eq!(p.evidence(), loaded);
        button(&mut p, 4, &mut frame);
        assert_eq!(p.evidence(), Comparison::new(loaded.setup()).unwrap());
        assert_eq!(p.draft.side, 10);
        assert_ne!(p.evidence(), one);
    }
}
