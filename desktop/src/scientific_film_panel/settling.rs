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
            Self::Top => tr("Upper band"),
            Self::Bottom => tr("Lower band"),
            Self::Alternating => tr("Alternating layers"),
        }
    }
    fn has_band(self) -> bool {
        matches!(self, Self::Top | Self::Bottom)
    }

    fn receipt_name(self) -> &'static str {
        match self {
            Self::Uniform => "uniform",         // i18n: literal — canonical TSV selector.
            Self::Top => "upper_band",          // i18n: literal — canonical TSV selector.
            Self::Bottom => "lower_band",       // i18n: literal — canonical TSV selector.
            Self::Alternating => "alternating", // i18n: literal — canonical TSV selector.
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Draft {
    count: u16,
    pattern: Pattern,
    band: u16,
    primary: u16,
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
            primary: 300,
            other: 0,
            packing: 800,
            rates: Rates::default(),
        }
    }
}
impl Draft {
    // Selection is positional, not ordered by concentration. For a
    // validated band's extent, the same exact old profile rule applies.
    fn primary_at(self, i: usize, n: usize) -> bool {
        let band = usize::from(self.band);
        match self.pattern {
            Pattern::Uniform => true,
            Pattern::Top => i < band,
            Pattern::Bottom => i >= n - band,
            Pattern::Alternating => i.is_multiple_of(2),
        }
    }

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
            cells.push(if self.primary_at(i, n) { self.primary } else { self.other });
        }
        Column::from_pigment(self.packing, &cells)
    }
}
/// Exact admitted geometry and concentrations, not the editable draft.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct LoadedSource {
    count: usize,
    pattern: Pattern,
    band: Option<u16>,
    packing: u16,
    primary: u16,
    other: Option<u16>,
}

#[cfg(test)]
#[derive(Default)]
struct SourceHits {
    patterns: [Option<Rect>; 4],
    // Count, band, packing, primary and other pigment.
    values: [Option<egui::Id>; 5],
    copy: Option<Rect>,
}
struct Loaded {
    draft: Draft,
    initial: Column,
    current: Study,
    without_diffusion: Study,
}
pub(super) struct SettlingPanel {
    draft: Draft,
    admitted: Option<Loaded>,
    requested: u16,
    notice: Option<lab::Error>,
    #[cfg(test)]
    buttons: [Option<Rect>; 5],
    #[cfg(test)]
    source_hits: SourceHits,
}
impl Default for SettlingPanel {
    fn default() -> Self {
        let draft = Draft::default();
        let admitted = Self::admit(draft, 0);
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
impl SettlingPanel {
    fn pair(seed: &Column, rates: Rates, pulses: u16) -> Result<(Study, Study), lab::Error> {
        Ok((seed.replay(rates, pulses)?, seed.replay(rates.without_diffusion(), pulses)?))
    }
    fn admit(draft: Draft, pulses: u16) -> Result<Loaded, lab::Error> {
        let initial = draft.seed()?;
        let (current, without_diffusion) = Self::pair(&initial, draft.rates, pulses)?;
        Ok(Loaded { draft, initial, current, without_diffusion })
    }
    fn load(&mut self) {
        match Self::admit(self.draft, self.requested) {
            Ok(admitted) => {
                self.admitted = Some(admitted);
                self.notice = None;
            }
            Err(e) => self.notice = Some(e),
        }
    }
    fn replay_loaded(&mut self, pulses: u16) {
        let Some(loaded) = self.admitted.as_mut() else { return };
        match Self::pair(&loaded.initial, loaded.draft.rates, pulses) {
            Ok((current, comparator)) => {
                loaded.current = current;
                loaded.without_diffusion = comparator;
                self.requested = pulses;
                self.notice = None;
            }
            Err(e) => self.notice = Some(e),
        }
    }
    fn loaded_source(&self) -> Option<LoadedSource> {
        let loaded = self.admitted.as_ref()?;
        let cells = loaded.initial.cells();
        let count = cells.len();
        // A successful seed atomically admitted the positional selector
        // and its exact integer cell stocks. A valid pattern always has
        // a nonempty primary group; only Uniform has no other cells.
        let primary = cells.iter().enumerate().find(|(i, _)| loaded.draft.primary_at(*i, count))?.1.pigment;
        let other =
            cells.iter().enumerate().find(|(i, _)| !loaded.draft.primary_at(*i, count)).map(|(_, cell)| cell.pigment);
        Some(LoadedSource {
            count,
            pattern: loaded.draft.pattern,
            band: loaded.draft.pattern.has_band().then_some(loaded.draft.band),
            packing: loaded.initial.packing(),
            primary,
            other,
        })
    }

    fn loaded_chart_receipt(&self) -> Option<String> {
        use std::fmt::Write as _;
        let loaded = self.admitted.as_ref()?;
        let source = self.loaded_source()?;
        let rates = loaded.draft.rates;
        let optional = |v: Option<u16>| v.map_or_else(|| "inactive".to_owned(), |n| n.to_string()); // i18n: literal — canonical TSV value.
        let mut out = format!(
            "Pigment settling — loaded source and chart data, exact virtual stock units; not artwork, measured time, compacity or formulation.\nLoaded pulses\t{}\nCells\t{}\nPattern\t{}\nBand height (cells)\t{}\nPacking cap (per 1024)\t{}\nPrimary group pigment (per 1024)\t{}\nOther group pigment (per 1024)\t{}\nActive settling weight (per 1024)\t{}\nHindrance exponent\t{}\nActive diffusion weight (per 1024)\t{}\nControl diffusion weight (per 1024)\t0\n", // i18n: literal — canonical scientific TSV schema.
            loaded.current.receipts.len(),
            source.count,
            source.pattern.receipt_name(),
            optional(source.band),
            source.packing,
            source.primary,
            optional(source.other),
            rates.settling,
            rates.hindrance,
            rates.diffusion
        );
        out.push_str("The primary group selects cells by position, not pigment richness. Uniform selects all cells; upper/lower bands and alternating layers retain their independently authored concentrations. Alternating starts with a primary cell at the top. Both columns use the same seed and packing; the control removes diffusion alone.\n"); // i18n: literal — canonical scientific TSV provenance.
        out.push_str("cell_from_top\tinitial_region\tseed_pigment\tseed_carrier\tactive_pigment\tactive_carrier\tcontrol_pigment\tcontrol_carrier\n"); // i18n: literal — canonical scientific TSV schema.
        for i in 0..source.count {
            let s = loaded.initial.cells().get(i)?;
            let a = loaded.current.after.cells().get(i)?;
            let b = loaded.without_diffusion.after.cells().get(i)?;
            let region = if source.pattern == Pattern::Uniform {
                "all"
            } else if loaded.draft.primary_at(i, source.count) {
                "pattern"
            } else {
                "other"
            }; // i18n: literal — canonical TSV value.
            writeln!(
                out,
                "{}\t{region}\t{}\t{}\t{}\t{}\t{}\t{}",
                i + 1,
                s.pigment,
                s.carrier,
                a.pigment,
                a.carrier,
                b.pigment,
                b.carrier
            )
            .ok()?;
        }
        out.push_str("inventory\tpigment\tcarrier\tpigment_moment_zero_based\tmean_center_depth_cell_units\n"); // i18n: literal — canonical scientific TSV schema.
        for (label, column) in [
            ("seed", &loaded.initial),
            ("current", &loaded.current.after),
            ("no_diffusion", &loaded.without_diffusion.after),
        ] {
            let inv = column.inventory();
            // The integer moment is exact. Preserve the model's actual
            // numerical depth without mistaking it for physical accuracy.
            let depth = column.mean_depth().map_or_else(|| "undefined".to_owned(), |d| d.to_string()); // i18n: literal — canonical TSV value.
            writeln!(out, "{label}\t{}\t{}\t{}\t{depth}", inv.pigment, inv.carrier, column.pigment_moment()).ok()?;
        }
        Some(out)
    }

    #[cfg(test)]
    pub(super) fn button_rect(&self, n: usize) -> Option<Rect> {
        self.buttons[n]
    }
    #[cfg(test)]
    pub(super) fn evidence(&self) -> (Column, Rates, Study, Study) {
        let loaded = self.admitted.as_ref().expect("admitted test column"); // i18n: literal — test diagnostic.
        (loaded.initial.clone(), loaded.draft.rates, loaded.current.clone(), loaded.without_diffusion.clone())
    }

    pub(super) fn show(&mut self, ui: &mut Ui) {
        #[cfg(test)]
        {
            self.source_hits = SourceHits::default();
        }
        ui.strong(tr("Pigment settling · storage column"));
        ui.small(tr("Explore downward segregation, optional concentration-gradient diffusion and equal oppositely directed carrier displacement. Equal-volume, closed virtual cells retain their separate pigment and carrier stocks. No real paint formulation, elapsed storage time, physical sedimentation rate or artwork change."));
        ui.separator();
        ui.strong(tr("Virtual column draft"));
        ui.horizontal_wrapped(|ui| {
            for (p, _i) in Pattern::ALL.into_iter().zip([0, 1, 2, 3]) {
                let _pattern = ui.selectable_value(&mut self.draft.pattern, p, p.name());
                #[cfg(test)]
                {
                    self.source_hits.patterns[_i] = Some(_pattern.rect);
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Cells"));
            let _count = ui.add(egui::DragValue::new(&mut self.draft.count).range(2..=lab::MAX_CELLS as u16));
            ui.add_enabled_ui(self.draft.pattern.has_band(), |ui| {
                ui.label(tr("Band height (cells)"));
                let _band = ui.add(egui::DragValue::new(&mut self.draft.band).range(1..=lab::MAX_CELLS as u16 - 1));
                #[cfg(test)]
                {
                    self.source_hits.values[1] = Some(_band.id);
                }
            });
            ui.label(tr("Packing cap"));
            let _packing = ui.add(egui::DragValue::new(&mut self.draft.packing).range(0..=lab::ONE).speed(4));
            #[cfg(test)]
            {
                self.source_hits.values[0] = Some(_count.id);
                self.source_hits.values[2] = Some(_packing.id);
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(if self.draft.pattern == Pattern::Uniform {
                tr("Pigment in all cells")
            } else {
                tr("Pigment in selected pattern cells")
            });
            let _primary = ui.add(egui::DragValue::new(&mut self.draft.primary).range(0..=lab::ONE).speed(4));
            ui.add_enabled_ui(self.draft.pattern != Pattern::Uniform, |ui| {
                ui.label(tr("Pigment in other cells"));
                let _other = ui.add(egui::DragValue::new(&mut self.draft.other).range(0..=lab::ONE).speed(4));
                #[cfg(test)]
                {
                    self.source_hits.values[4] = Some(_other.id);
                }
            });
            #[cfg(test)]
            {
                self.source_hits.values[3] = Some(_primary.id);
            }
        });
        ui.small(tr("A band or alternating pattern selects cells by position, not concentration. Alternating starts with a pattern cell at the top. Either group may contain more pigment."));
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
        if self.admitted.as_ref().is_some_and(|loaded| self.draft != loaded.draft) {
            ui.small(tr(
                "Draft changed; load explicitly. Both columns still use the original loaded sample and rates.",
            ));
        }
        ui.separator();
        let n = self.admitted.as_ref().map(|loaded| loaded.current.receipts.len() as u16);
        ui.horizontal_wrapped(|ui| {
            let previous = ui.add_enabled(n.is_some_and(|n| n > 0), egui::Button::new(tr("Return one pulse")));
            #[cfg(test)]
            {
                self.buttons[2] = Some(previous.rect);
            }
            if previous.clicked()
                && let Some(n) = n.filter(|n| *n > 0)
            {
                self.replay_loaded(n - 1);
            }
            let next =
                ui.add_enabled(n.is_some_and(|n| n < lab::MAX_PULSES), egui::Button::new(tr("Advance one pulse")));
            #[cfg(test)]
            {
                self.buttons[1] = Some(next.rect);
            }
            if next.clicked()
                && let Some(n) = n.filter(|n| *n < lab::MAX_PULSES)
            {
                self.replay_loaded(n + 1);
            }
            let eight =
                ui.add_enabled(n.is_some_and(|n| n < lab::MAX_PULSES), egui::Button::new(tr("Advance eight pulses")));
            #[cfg(test)]
            {
                self.buttons[3] = Some(eight.rect);
            }
            if eight.clicked()
                && let Some(n) = n.filter(|n| *n < lab::MAX_PULSES)
            {
                self.replay_loaded((n + 8).min(lab::MAX_PULSES));
            }
            let reset = ui.add_enabled(n.is_some(), egui::Button::new(tr("Reset loaded column")));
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
        let (Some(loaded), Some(source)) = (self.admitted.as_ref(), self.loaded_source()) else { return };
        let n = loaded.current.receipts.len();
        let rates = loaded.draft.rates;
        ui.monospace(format!(
            "{} {n}/{} · {} · {} {}",
            tr("Loaded pulses"),
            lab::MAX_PULSES,
            source.pattern.name(),
            tr("Packing cap"),
            source.packing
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
        ui.strong(tr("Loaded column conditions"));
        let band = source.band.map_or_else(|| tr("Inactive").to_owned(), |v| v.to_string());
        ui.monospace(format!(
            "{} {} · {} {}",
            tr("Loaded cells"),
            source.count,
            tr("Loaded band height (cells)"),
            band
        ));
        let other = source.other.map_or_else(|| tr("Inactive").to_owned(), |v| format!("{v}/{}", lab::ONE));
        let primary = if source.pattern == Pattern::Uniform {
            tr("Loaded all-cell pigment")
        } else {
            tr("Loaded pattern-cell pigment")
        };
        ui.monospace(format!(
            "{} {}/{} · {} {}",
            primary,
            source.primary,
            lab::ONE,
            tr("Loaded other-cell pigment"),
            other
        ));
        let copy = ui.button(tr("Copy loaded column chart data (TSV)"));
        #[cfg(test)]
        {
            self.source_hits.copy = Some(copy.rect);
        }
        if copy.clicked()
            && let Some(receipt) = self.loaded_chart_receipt()
        {
            ui.ctx().copy_text(receipt);
        }
        ui.small(tr("The comparator always replays the exact same loaded sample with diffusion alone disabled, not a new or manually altered composition."));
        ui.horizontal_wrapped(|ui| {
            ui.colored_label(PIGMENT, tr("Pigment stock"));
            ui.colored_label(CARRIER, tr("Carrier stock"));
            ui.colored_label(CAP, tr("Packing cap marker"));
        });
        profiles(ui, loaded);
        ui.small(tr("Columns read top to bottom; row fractions sum to one. Colors identify numerical stocks, not actual opacity or paint color."));
        let initial = loaded.initial.inventory();
        let current = loaded.current.after.inventory();
        let comparator = loaded.without_diffusion.after.inventory();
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
            depth(&loaded.initial),
            depth(&loaded.current.after),
            depth(&loaded.without_diffusion.after)
        ));
        ui.small(tr("Seed → current / no diffusion. Larger depth means nearer the bottom; an all-carrier column has no pigment depth."));
        if let Some(last) = loaded.current.receipts.last() {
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
fn profiles(ui: &mut Ui, p: &Loaded) {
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
            let Some(c) = f.cells().get(i) else { return };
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
    fn column_exact_authored_pattern_cells_do_not_imply_richer_pigment() {
        for (pattern, expected) in [
            (Pattern::Uniform, [100, 100, 100, 100, 100]),
            (Pattern::Top, [100, 100, 400, 400, 400]),
            (Pattern::Bottom, [400, 400, 400, 100, 100]),
            (Pattern::Alternating, [100, 400, 100, 400, 100]),
        ] {
            let seed = Draft { count: 5, band: 2, pattern, primary: 100, other: 400, packing: 512, ..Draft::default() }
                .seed()
                .unwrap();
            assert_eq!(seed.cells().iter().map(|c| c.pigment).collect::<Vec<_>>(), expected);
            for (cell, pigment) in seed.cells().iter().zip(expected) {
                assert_eq!(cell.carrier, lab::ONE - pigment);
            }
        }
    }

    #[test]
    fn native_column_loaded_inverted_pattern_source_refusal_and_exact_chart_clipboard() {
        use egui::{
            Event, FullOutput, Modifiers, OutputCommand, PointerButton, Pos2, RawInput, Shape,
            accesskit::{Action, ActionData, ActionRequest, TreeId},
        };
        let mut p = SettlingPanel::default();
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1100., 2200.));
        let mut time = 0.;
        let mut frame = |p: &mut SettlingPanel, events| {
            time += 1. / 60.;
            let mut out = ctx
                .run_ui(RawInput { screen_rect: Some(screen), time: Some(time), events, ..Default::default() }, |ui| {
                    p.show(ui)
                });
            out.textures_delta.clear();
            out
        };
        let click =
            |p: &mut SettlingPanel, at: Pos2, frame: &mut dyn FnMut(&mut SettlingPanel, Vec<Event>) -> FullOutput| {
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
        let set = |p: &mut SettlingPanel,
                   field: usize,
                   value: u16,
                   frame: &mut dyn FnMut(&mut SettlingPanel, Vec<Event>) -> FullOutput| {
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
        let copy = |p: &mut SettlingPanel, frame: &mut dyn FnMut(&mut SettlingPanel, Vec<Event>) -> FullOutput| {
            let at = p.source_hits.copy.unwrap().center();
            click(p, at, frame)
                .platform_output
                .commands
                .into_iter()
                .find_map(|cmd| match cmd {
                    OutputCommand::CopyText(text) => Some(text),
                    _ => None,
                })
                .expect("actual loaded column clipboard action")
        };
        fn has_text(shape: &Shape, query: &str) -> bool {
            match shape {
                Shape::Text(t) => t.galley.text() == query,
                Shape::Vec(children) => children.iter().any(|s| has_text(s, query)),
                _ => false,
            }
        }
        let visible = |out: &FullOutput, expected: &str| out.shapes.iter().any(|s| has_text(&s.shape, expected));
        let old_count = "Loaded cells 16 · Loaded band height (cells) Inactive";
        let old_pigment = "Loaded all-cell pigment 300/1024 · Loaded other-cell pigment Inactive";
        let _ = frame(&mut p, vec![]);
        let _ = frame(&mut p, vec![]);
        let at = p.button_rect(1).unwrap().center();
        click(&mut p, at, &mut frame);
        let old = p.evidence();
        let old_source = p.loaded_source().unwrap();
        assert_eq!(old.2.receipts.len(), 1);
        assert_eq!(
            old_source,
            LoadedSource { count: 16, pattern: Pattern::Uniform, band: None, packing: 800, primary: 300, other: None }
        );
        let inv = p.admitted.as_ref().unwrap().initial.inventory();
        assert_eq!((inv.pigment, inv.carrier), (4800, 11584));
        assert_eq!(p.admitted.as_ref().unwrap().initial.pigment_moment(), 36000);
        assert_eq!(p.admitted.as_ref().unwrap().initial.mean_depth(), Some(8.));
        let out = frame(&mut p, vec![]);
        assert!(visible(&out, old_count) && visible(&out, old_pigment));
        let old_copy = copy(&mut p, &mut frame);
        assert_eq!(old_copy, p.loaded_chart_receipt().unwrap());
        assert!(
            old_copy.contains("Band height (cells)\tinactive\n")
                && old_copy.contains("Other group pigment (per 1024)\tinactive\n")
        );

        // The upper band is a position, not a richer formulation.
        // Use actual native controls to set primary=100 < other=400.
        let at = p.source_hits.patterns[1].unwrap().center();
        click(&mut p, at, &mut frame);
        let out = frame(&mut p, vec![]);
        assert!(visible(&out, "Upper band") && visible(&out, "Pigment in selected pattern cells"));
        assert!(!visible(&out, "Pigment-rich upper band") && !visible(&out, "Pigment in rich cells"));
        for (field, value) in [(0, 4), (1, 4), (2, 200), (3, 100), (4, 400)] {
            set(&mut p, field, value, &mut frame);
        }
        assert_eq!(
            (p.draft.count, p.draft.pattern, p.draft.band, p.draft.packing, p.draft.primary, p.draft.other),
            (4, Pattern::Top, 4, 200, 100, 400)
        );
        assert_eq!(p.evidence(), old);
        assert_eq!(p.loaded_source().unwrap(), old_source);
        let out = frame(&mut p, vec![]);
        assert!(visible(&out, old_count) && visible(&out, old_pigment));
        assert_eq!(copy(&mut p, &mut frame), old_copy);
        let at = p.button_rect(0).unwrap().center();
        click(&mut p, at, &mut frame);
        assert_eq!(p.notice, Some(lab::Error::Pattern));
        assert_eq!(p.evidence(), old);
        assert_eq!(copy(&mut p, &mut frame), old_copy);
        // Correct the geometric band only; other=400 still exceeds the
        // authored packing cap. Neither invalid Load replaces the chart.
        set(&mut p, 1, 2, &mut frame);
        let at = p.button_rect(0).unwrap().center();
        click(&mut p, at, &mut frame);
        assert_eq!(p.notice, Some(lab::Error::Stock));
        assert_eq!(p.loaded_source().unwrap(), old_source);
        assert_eq!(p.evidence(), old);
        assert_eq!(copy(&mut p, &mut frame), old_copy);
        let at = p.button_rect(1).unwrap().center();
        click(&mut p, at, &mut frame);
        assert_eq!(p.loaded_source().unwrap(), old_source);
        assert_eq!(p.admitted.as_ref().unwrap().current, old.0.replay(old.1, 2).unwrap());
        assert_eq!(p.admitted.as_ref().unwrap().without_diffusion, old.0.replay(old.1.without_diffusion(), 2).unwrap());
        assert!(copy(&mut p, &mut frame).contains("Loaded pulses\t2\n"));

        // Admit the now valid inverted concentration profile: upper two
        // cells 100, remaining 400. Independent exact stock and mean.
        set(&mut p, 2, 512, &mut frame);
        let at = p.button_rect(0).unwrap().center();
        click(&mut p, at, &mut frame);
        assert!(p.notice.is_none());
        assert_eq!(
            p.loaded_source().unwrap(),
            LoadedSource {
                count: 4,
                pattern: Pattern::Top,
                band: Some(2),
                packing: 512,
                primary: 100,
                other: Some(400)
            }
        );
        assert_eq!(
            p.admitted.as_ref().unwrap().initial.cells().iter().map(|c| c.pigment).collect::<Vec<_>>(),
            [100, 100, 400, 400]
        );
        assert_eq!(
            p.admitted.as_ref().unwrap().initial.cells().iter().map(|c| c.carrier).collect::<Vec<_>>(),
            [924, 924, 624, 624]
        );
        let inv = p.admitted.as_ref().unwrap().initial.inventory();
        assert_eq!((inv.pigment, inv.carrier), (1000, 3096));
        assert_eq!(p.admitted.as_ref().unwrap().initial.pigment_moment(), 2100);
        assert_eq!(p.admitted.as_ref().unwrap().initial.mean_depth(), Some(2.6));
        let count = "Loaded cells 4 · Loaded band height (cells) 2";
        let concentration = "Loaded pattern-cell pigment 100/1024 · Loaded other-cell pigment 400/1024";
        let out = frame(&mut p, vec![]);
        assert!(visible(&out, count) && visible(&out, concentration));
        assert!(!visible(&out, old_count) && !visible(&out, old_pigment));
        let report = copy(&mut p, &mut frame);
        assert_ne!(report, old_copy);
        for exact in [
            "Loaded pulses\t2\n",
            "Cells\t4\n",
            "Pattern\tupper_band\n",
            "Band height (cells)\t2\n",
            "Packing cap (per 1024)\t512\n",
            "Primary group pigment (per 1024)\t100\n",
            "Other group pigment (per 1024)\t400\n",
            "Control diffusion weight (per 1024)\t0\n",
        ] {
            assert!(report.contains(exact), "{exact}");
        }
        let mut lines = report.lines().skip_while(|line| !line.starts_with("cell_from_top\t"));
        assert_eq!(lines.next().unwrap().split('\t').count(), 8);
        for (i, region) in ["pattern", "pattern", "other", "other"].into_iter().enumerate() {
            let row: Vec<_> = lines.next().unwrap().split('\t').collect();
            assert_eq!(row[0].parse::<usize>().unwrap(), i + 1);
            assert_eq!(row[1], region);
            let values: Vec<u16> = row[2..].iter().map(|v| v.parse().unwrap()).collect();
            let s = p.admitted.as_ref().unwrap().initial.cells()[i];
            let a = p.admitted.as_ref().unwrap().current.after.cells()[i];
            let b = p.admitted.as_ref().unwrap().without_diffusion.after.cells()[i];
            assert_eq!(values, [s.pigment, s.carrier, a.pigment, a.carrier, b.pigment, b.carrier]);
        }
        assert!(lines.next().unwrap().starts_with("inventory\t"));
        for (kind, column) in [
            ("seed", &p.admitted.as_ref().unwrap().initial),
            ("current", &p.admitted.as_ref().unwrap().current.after),
            ("no_diffusion", &p.admitted.as_ref().unwrap().without_diffusion.after),
        ] {
            let row: Vec<_> = lines.next().unwrap().split('\t').collect();
            assert_eq!(row[0], kind);
            let inv = column.inventory();
            assert_eq!(row[1].parse::<u32>().unwrap(), inv.pigment);
            assert_eq!(row[2].parse::<u32>().unwrap(), inv.carrier);
            assert_eq!(row[3].parse::<u64>().unwrap(), column.pigment_moment());
            assert_eq!(row[4].parse::<f64>().unwrap().to_bits(), column.mean_depth().unwrap().to_bits());
        }
        assert!(lines.next().is_none());

        // Choosing a Uniform draft disables the authored band and other
        // controls. The previous loaded Top conditions stay visible until
        // successful Load; the new Uniform receipt marks both inactive.
        let loaded = p.evidence();
        let at = p.source_hits.patterns[0].unwrap().center();
        click(&mut p, at, &mut frame);
        assert_eq!(p.draft.pattern, Pattern::Uniform);
        // The old other concentration is above this new cap, but that
        // geometric group is explicitly inactive in Uniform.
        set(&mut p, 2, 100, &mut frame);
        assert_eq!(p.draft.other, 400);
        let out = frame(&mut p, vec![]);
        assert!(visible(&out, count) && visible(&out, concentration));
        assert_eq!(p.evidence(), loaded);
        assert_eq!(copy(&mut p, &mut frame), report);
        let at = p.button_rect(0).unwrap().center();
        click(&mut p, at, &mut frame);
        assert_eq!(
            p.loaded_source().unwrap(),
            LoadedSource { count: 4, pattern: Pattern::Uniform, band: None, packing: 100, primary: 100, other: None }
        );
        assert_eq!(
            p.admitted.as_ref().unwrap().initial.cells().iter().map(|c| c.pigment).collect::<Vec<_>>(),
            [100; 4]
        );
        let uniform = copy(&mut p, &mut frame);
        assert!(
            uniform.contains("Pattern\tuniform\n")
                && uniform.contains("Band height (cells)\tinactive\n")
                && uniform.contains("Other group pigment (per 1024)\tinactive\n")
        );
        let out = frame(&mut p, vec![]);
        assert!(
            visible(&out, "Loaded cells 4 · Loaded band height (cells) Inactive")
                && visible(&out, "Loaded all-cell pigment 100/1024 · Loaded other-cell pigment Inactive")
        );

        // An actual all-carrier loaded column has no pigment mean; its
        // exact chart-data receipt must distinguish undefined from zero.
        set(&mut p, 3, 0, &mut frame);
        let at = p.button_rect(0).unwrap().center();
        click(&mut p, at, &mut frame);
        assert!(p.notice.is_none());
        assert_eq!(p.loaded_source().unwrap().primary, 0);
        assert!(p.admitted.as_ref().unwrap().initial.mean_depth().is_none());
        let carrier = copy(&mut p, &mut frame);
        for region in ["seed", "current", "no_diffusion"] {
            assert!(carrier.contains(&format!("{region}\t0\t4096\t0\tundefined\n")));
        }
        eprintln!(
            "NATIVE SETTLING LOADED INVERTED POSITIONAL CONCENTRATION, REFUSED DRAFT, EXACT CHART CLIPBOARD AND INACTIVE UNIFORM EXECUTED"
        );
    }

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
            primary: 300,
            other: 0,
            packing: lab::ONE,
            rates: Rates { settling: lab::ONE, hindrance: 0, diffusion: 0 },
        };
        panel.requested = 1;
        click(&mut panel, 0, &mut frame);
        assert_eq!(
            panel.admitted.as_ref().unwrap().current.after.cells().iter().map(|c| c.pigment).collect::<Vec<_>>(),
            [0, 300, 0]
        );
        assert_eq!(
            panel.admitted.as_ref().unwrap().current.after,
            panel.admitted.as_ref().unwrap().without_diffusion.after
        );
        let loaded = panel.evidence();
        panel.draft.rates.diffusion = lab::MAX_DIFFUSION;
        frame(&mut panel, vec![]);
        assert_eq!(panel.evidence(), loaded, "draft edits and idle cannot change either loaded column");
        click(&mut panel, 3, &mut frame);
        assert_eq!(panel.admitted.as_ref().unwrap().current.receipts.len(), 9);
        assert_eq!(
            panel.admitted.as_ref().unwrap().current,
            panel.admitted.as_ref().unwrap().initial.replay(panel.admitted.as_ref().unwrap().draft.rates, 9).unwrap()
        );
        assert_eq!(panel.admitted.as_ref().unwrap().current, panel.admitted.as_ref().unwrap().without_diffusion);
    }
}
