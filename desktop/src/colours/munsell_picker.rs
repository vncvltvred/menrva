//! The Munsell atlas is a discrete surface-colour picker, not a continuous
//! ColourModel. Only the visible page is painted; the core owns the colour
//! science, canonical notation, gamut status and perceptual nearest match.
use std::sync::OnceLock;

mod solid;
mod study;
pub(crate) use study::{
    NumericRefusal, SetupRefusal, numeric_field_with_limit_width, setup_field_with_width, setup_value_refusal,
};

use egui::{Align2, Color32, Id, Key, Modifiers, Rect, Response, Sense, Stroke, StrokeKind, Ui, UiBuilder, pos2, vec2};
use menrva_core::{
    NativeAtlasTarget, Palettes,
    munsell::{MunsellChip, chips, hue_label, nearest, notation},
    tr,
};

use super::{MODEL_BUTTON, of_hex, srgb};
use crate::look::{Weight, argb, pc, text, text_in};
use crate::panel::PANEL_TITLE;

/// Fits the existing floating and compact picker footprints, including the
/// animation onion-tint picker. The docked atlas can use a taller viewport.
pub(crate) const COMPACT_BODY: f32 = 290.0;
pub(super) const DOCKED_BODY: f32 = 440.0;
const CELL: f32 = 26.0;
const VALUE_LABEL: f32 = 34.0;
const CHROMA_LABEL: f32 = 22.0;
const HEADER: f32 = 92.0;
const FOOTER: f32 = 76.0;
const FAMILIES: [&str; 10] = ["R", "YR", "Y", "GY", "G", "BG", "B", "PB", "P", "RP"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Direction {
    Horizontal(bool),
    Vertical(bool),
    Edge(bool),
}

struct Tile {
    index: usize,
    row: usize,
    col: usize,
    chip: &'static MunsellChip,
    note: String,
}
struct Page {
    values: Vec<u8>,
    chromas: Vec<u8>,
    tiles: Vec<Tile>,
}

fn describe(chip: &MunsellChip, note: &str) -> String {
    let hex = format!("#{:06X}", chip.rgb);
    if chip.in_gamut {
        format!("{note} · {hex}")
    } else {
        format!("{note} · {}; {} {hex}", tr("Outside sRGB"), tr("Clipped preview"))
    }
}

impl Page {
    fn build(hue: Option<u8>) -> Self {
        // The neutral spine (C=0) is included on each hue leaf, as in the
        // atlas, and also independently browseable as a neutral page.
        let included: Vec<_> = chips().iter().enumerate().filter(|(_, c)| c.hue.is_none() || c.hue == hue).collect();
        let mut values: Vec<u8> = included.iter().map(|(_, chip)| chip.value_tenths).collect();
        values.sort_unstable_by(|a, b| b.cmp(a));
        values.dedup();
        // Keep the true C coordinates, including empty lattice positions.
        // Published chromatic data use even C steps; an odd step, if present
        // in the admitted core data, gets its own ordinary column.
        let max = included.iter().map(|(_, chip)| chip.chroma).max().unwrap_or(0);
        let step = if included.iter().all(|(_, chip)| chip.chroma % 2 == 0) { 2 } else { 1 };
        let chromas: Vec<u8> = (0..=max).step_by(step).collect();
        let mut tiles: Vec<Tile> = included
            .into_iter()
            .filter_map(|(index, chip)| {
                Some(Tile {
                    index,
                    row: values.iter().position(|&v| v == chip.value_tenths)?,
                    col: chromas.iter().position(|&v| v == chip.chroma)?,
                    chip,
                    note: notation(chip),
                })
            })
            .collect();
        tiles.sort_unstable_by_key(|v| (v.row, v.col, v.index));
        Self { values, chromas, tiles }
    }

    fn tile(&self, index: usize) -> Option<&Tile> {
        self.tiles.iter().find(|p| p.index == index)
    }

    fn neighbor(&self, index: usize, direction: Direction) -> Option<usize> {
        let old = self.tile(index)?;
        let next = match direction {
            Direction::Horizontal(right) => self
                .tiles
                .iter()
                .filter(|t| t.row == old.row && if right { t.col > old.col } else { t.col < old.col })
                .min_by_key(|t| t.col.abs_diff(old.col)),
            Direction::Vertical(down) => self
                .tiles
                .iter()
                .filter(|t| if down { t.row > old.row } else { t.row < old.row })
                .min_by_key(|t| (t.row.abs_diff(old.row), t.col.abs_diff(old.col), t.col)),
            Direction::Edge(right) => {
                let row = self.tiles.iter().filter(|t| t.row == old.row);
                if right { row.max_by_key(|t| t.col) } else { row.min_by_key(|t| t.col) }
            }
        };
        next.map(|t| t.index)
    }
}

fn atlas(hue: Option<u8>) -> &'static Page {
    static PAGES: OnceLock<[Page; 40]> = OnceLock::new();
    static NEUTRAL: OnceLock<Page> = OnceLock::new();
    let pages = PAGES.get_or_init(|| std::array::from_fn(|i| Page::build(Some(i as u8))));
    hue.and_then(|h| pages.get(usize::from(h))).unwrap_or_else(|| NEUTRAL.get_or_init(|| Page::build(None)))
}

#[derive(Default)]
pub(crate) struct MunsellPicker {
    target_turn: Option<u64>,
    current: Option<u32>,
    closest: Option<(usize, f64)>,
    hue: Option<u8>,
    family: u8,
    candidate: Option<usize>,
    reveal: bool,
    study: study::StudyState,
    solid: solid::SolidState,
    #[cfg(test)]
    visible: Vec<(usize, Rect)>,
    #[cfg(test)]
    use_rect: Option<Rect>,
    #[cfg(test)]
    grid_scope: Option<Id>,
}

impl MunsellPicker {
    pub(crate) fn reset(&mut self) {
        *self = Self::default();
    }

    /// The existing atlas candidate belongs to its previous paint
    /// destination, even when both destinations have the same RGB code.
    /// Return to the atlas and let the next sync re-establish the nearest
    /// reference. Detached authored study inputs remain available for an
    /// explicit later study; neither they nor a stale focus commit paint.
    pub(super) fn follow_target_turn(&mut self, turn: u64) {
        if self.target_turn == Some(turn) {
            return;
        }
        self.target_turn = Some(turn);
        self.current = None;
        self.closest = None;
        self.candidate = None;
        self.hue = None;
        self.family = 0;
        self.reveal = true;
        self.study.open = false;
        self.study.candidate_changed(None);
        self.study.reset_current_reference();
        self.solid.open = false;
    }

    fn sync(&mut self, rgb: u32) {
        if self.current != Some(rgb) {
            self.current = Some(rgb);
            self.closest = nearest(rgb);
            self.center_nearest();
        }
    }

    fn center_nearest(&mut self) {
        self.candidate = self.closest.and_then(|(i, _)| chips().get(i).map(|_| i));
        self.hue = self.candidate.and_then(|i| chips().get(i)).and_then(|chip| chip.hue);
        if let Some(hue) = self.hue {
            self.family = hue / 4;
        }
        self.reveal = true;
        self.study.candidate_changed(self.candidate);
        if self.solid.open {
            self.solid.location(self.candidate);
        }
    }

    fn page(&mut self, hue: Option<u8>) {
        if self.hue == hue {
            return;
        }
        let (v, c) =
            self.candidate.and_then(|i| chips().get(i)).map_or((50, 4), |chip| (chip.value_tenths, chip.chroma));
        self.hue = hue;
        if let Some(h) = hue {
            self.family = h / 4;
        }
        // Choose a real sample close in the atlas coordinates. This is
        // chart navigation only; it is NEVER a new nearest RGB claim.
        self.candidate = atlas(hue)
            .tiles
            .iter()
            .filter(|t| t.chip.hue == hue)
            .min_by_key(|t| {
                let chip = t.chip;
                (chip.value_tenths.abs_diff(v), chip.chroma.abs_diff(c), t.index)
            })
            .map(|t| t.index);
        self.reveal = true;
        self.study.candidate_changed(self.candidate);
    }

    fn select(&mut self, index: usize) {
        if self.candidate != Some(index) && atlas(self.hue).tile(index).is_some() {
            self.candidate = Some(index);
            self.study.candidate_changed(self.candidate);
        }
    }

    fn chosen(&self, explicit_approximation: bool) -> Option<u32> {
        let c = self.candidate.and_then(|i| chips().get(i))?;
        (c.in_gamut || explicit_approximation).then_some(c.rgb)
    }

    fn apply(&mut self, approx: bool) -> Option<u32> {
        let rgb = self.chosen(approx)?;
        // Keep the actual explicitly chosen reference, even if a second
        // notation quantized to these same eight-bit screen values.
        self.current = Some(rgb);
        self.closest = nearest(rgb);
        Some(rgb)
    }

    fn keyboard(&mut self, ui: &Ui, grid: Id) -> Option<u32> {
        let index = self.candidate?;
        if !ui.memory(|m| m.has_focus(grid.with(index))) {
            return None;
        }
        let direction = ui.input_mut(|i| {
            [
                (Key::ArrowRight, Direction::Horizontal(true)),
                (Key::ArrowLeft, Direction::Horizontal(false)),
                (Key::ArrowDown, Direction::Vertical(true)),
                (Key::ArrowUp, Direction::Vertical(false)),
                (Key::Home, Direction::Edge(false)),
                (Key::End, Direction::Edge(true)),
            ]
            .into_iter()
            .find_map(|(key, d)| i.consume_key(Modifiers::NONE, key).then_some(d))
        });
        if let Some(direction) = direction
            && let Some(next) = atlas(self.hue).neighbor(index, direction)
        {
            self.select(next);
            ui.memory_mut(|m| m.request_focus(grid.with(next)));
            self.reveal = true;
            ui.ctx().request_repaint();
        }
        if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter)) {
            // Keyboard Enter may apply an exact screen color, not an
            // outside-gamut approximation by implication. The labelled
            // explicit approximation button is available to all inputs.
            return self.apply(false);
        }
        None
    }

    /// Paint the current atlas leaf in the existing panel coordinates.
    /// Returns a color only on explicit action; caller owns the real color,
    /// tool/document history and alpha/opacity.
    pub(crate) fn show(&mut self, ui: &mut Ui, rect: Rect, rgb: u32, palettes: &Palettes) -> Option<u32> {
        self.show_with_target(ui, rect, rgb, palettes, None)
    }

    pub(crate) fn show_with_target(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        rgb: u32,
        palettes: &Palettes,
        target: Option<&NativeAtlasTarget>,
    ) -> Option<u32> {
        if chips().is_empty() {
            text_in(
                ui.painter(),
                rect.center(),
                Align2::CENTER_CENTER,
                tr("Munsell atlas unavailable"),
                13.0,
                Weight::Medium,
                argb(PANEL_TITLE),
                rect.width() - 8.0,
            );
            return None;
        }
        self.sync(rgb);
        if self.study.open {
            return self.show_study(ui, rect, rgb, palettes, target);
        }
        if self.solid.open {
            return self.show_solid(ui, rect, palettes);
        }
        let base = ui.scope_id().with("munsell atlas");
        let grid_id = base.with("chip");
        #[cfg(test)]
        {
            self.grid_scope = Some(grid_id);
        }
        let apply = self.keyboard(ui, grid_id);
        let family_width = rect.width() / 10.0;
        for (f, label) in FAMILIES.into_iter().enumerate() {
            let r = Rect::from_min_size(
                pos2(rect.left() + f as f32 * family_width, rect.top()),
                vec2(family_width - 1.0, 25.0),
            );
            if control(ui, r, base.with(("family", f)), label, self.hue.is_some() && self.family == f as u8, true)
                .clicked()
            {
                let step = self.hue.map_or(1, |h| h % 4);
                self.page(Some(f as u8 * 4 + step));
            }
        }
        let sub_width = rect.width() / 6.0;
        for step in 0..4u8 {
            let hue = self.family * 4 + step;
            let r = Rect::from_min_size(
                pos2(rect.left() + f32::from(step) * sub_width, rect.top() + 27.0),
                vec2(sub_width - 1.0, 25.0),
            );
            if control(ui, r, base.with(("hue", step)), hue_label(hue), self.hue == Some(hue), true).clicked() {
                self.page(Some(hue));
            }
        }
        let neutral =
            Rect::from_min_size(pos2(rect.left() + 4.0 * sub_width, rect.top() + 27.0), vec2(sub_width - 1.0, 25.0));
        if control(ui, neutral, base.with("neutral"), "N", self.hue.is_none(), true).clicked() {
            self.page(None);
        }
        let recenter =
            Rect::from_min_size(pos2(rect.left() + 5.0 * sub_width, rect.top() + 27.0), vec2(sub_width - 1.0, 25.0));
        if control(ui, recenter, base.with("nearest"), tr("Nearest"), false, self.closest.is_some()).clicked() {
            self.center_nearest();
        }

        let swatch = Rect::from_min_size(pos2(rect.left() + 2.0, rect.top() + 55.0), vec2(26.0, 26.0));
        ui.painter().rect_filled(swatch, 4, srgb(of_hex(rgb)));
        ui.painter().rect_stroke(swatch, 4, Stroke::new(1.0, argb(PANEL_TITLE)), StrokeKind::Inside);
        let ink = argb(PANEL_TITLE);
        let study_button = Rect::from_min_size(pos2(rect.right() - 56.0, rect.top() + 54.0), vec2(56.0, 27.0));
        if control(ui, solid::entry_rect(rect), base.with("solid"), tr("Solid"), false, true)
            .on_hover_text(tr("Explore the actual Munsell color tree, horizontal slices and opposing hue sections."))
            .clicked()
        {
            self.open_solid();
            ui.ctx().request_repaint();
        }
        if control(ui, study_button, base.with("study"), tr("Study"), false, self.candidate.is_some()).clicked() {
            self.open_study();
        }
        let current = format!("{} #{rgb:06X}", tr("Current"));
        text_in(
            ui.painter(),
            pos2(rect.left() + 34.0, rect.top() + 60.0),
            Align2::LEFT_CENTER,
            &current,
            12.0,
            Weight::Medium,
            ink,
            (rect.width() - 146.0).max(1.0),
        );
        let closest = self.closest.and_then(|(i, d)| chips().get(i).map(|chip| (chip, d))).map_or_else(
            || tr("No atlas match").to_owned(),
            |(chip, d)| format!("{} {}  ·  ΔE00 {d:.2}", tr("Nearest"), notation(chip)),
        );
        text_in(
            ui.painter(),
            pos2(rect.left() + 34.0, rect.top() + 76.0),
            Align2::LEFT_CENTER,
            &closest,
            11.0,
            Weight::Regular,
            ink,
            (rect.width() - 146.0).max(1.0),
        );
        let current_details =
            Rect::from_min_size(pos2(rect.left() + 34., rect.top() + 54.), vec2((rect.width() - 146.).max(1.), 27.));
        ui.interact(current_details, base.with("solid current detail"), Sense::hover())
            .on_hover_text(format!("{current}\n{closest}")); // i18n: literal (joins localized current and closest details)
        text(
            ui.painter(),
            pos2(rect.left() + 2.0, rect.top() + 88.0),
            Align2::LEFT_CENTER,
            tr("V ↓ / C →    × outside sRGB"),
            11.0,
            Weight::Regular,
            ink,
        );

        let chart = Rect::from_min_max(
            pos2(rect.left(), rect.top() + HEADER),
            pos2(rect.right(), (rect.bottom() - FOOTER).max(rect.top() + HEADER + 26.0)),
        );
        let page = atlas(self.hue);
        let reveal = std::mem::take(&mut self.reveal);
        #[cfg(test)]
        self.visible.clear();
        ui.scope_builder(UiBuilder::new().max_rect(chart), |ui| {
            ui.set_clip_rect(ui.clip_rect().intersect(chart));
            egui::ScrollArea::both()
                .id_salt(base.with("chart scroll"))
                .max_width(chart.width())
                .max_height(chart.height())
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let content = vec2(
                        VALUE_LABEL + page.chromas.len() as f32 * CELL,
                        CHROMA_LABEL + page.values.len() as f32 * CELL,
                    );
                    let (grid, _) = ui.allocate_exact_size(content, Sense::hover());
                    for (i, chroma) in page.chromas.iter().enumerate() {
                        text(
                            ui.painter(),
                            pos2(grid.left() + VALUE_LABEL + (i as f32 + 0.5) * CELL, grid.top() + CHROMA_LABEL / 2.0),
                            Align2::CENTER_CENTER,
                            &chroma.to_string(),
                            11.0,
                            Weight::Regular,
                            ink,
                        );
                    }
                    for (i, value) in page.values.iter().enumerate() {
                        let label = if value % 10 == 0 {
                            (value / 10).to_string()
                        } else {
                            format!("{}.{}", value / 10, value % 10)
                        };
                        text(
                            ui.painter(),
                            pos2(grid.left() + VALUE_LABEL / 2.0, grid.top() + CHROMA_LABEL + (i as f32 + 0.5) * CELL),
                            Align2::CENTER_CENTER,
                            &label,
                            11.0,
                            Weight::Regular,
                            ink,
                        );
                    }
                    for tile in &page.tiles {
                        let cell = Rect::from_min_size(
                            pos2(
                                grid.left() + VALUE_LABEL + tile.col as f32 * CELL,
                                grid.top() + CHROMA_LABEL + tile.row as f32 * CELL,
                            ),
                            vec2(CELL, CELL),
                        )
                        .shrink(1.0);
                        let chip = tile.chip;
                        let label = describe(chip, &tile.note);
                        let is_selected = self.candidate == Some(tile.index);
                        let sense = if is_selected { Sense::click() } else { Sense::CLICK };
                        let response = ui.interact(cell, grid_id.with(tile.index), sense);
                        response
                            .widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, is_selected, &label));
                        if response.clicked() {
                            self.select(tile.index);
                            response.request_focus();
                            ui.ctx().request_repaint();
                        }
                        if reveal && is_selected {
                            ui.scroll_to_rect(cell, None);
                        }
                        if !ui.is_rect_visible(cell) {
                            continue;
                        }
                        #[cfg(test)]
                        if ui.clip_rect().contains(cell.center()) {
                            self.visible.push((tile.index, cell));
                        }
                        ui.painter().rect_filled(cell, 3, srgb(of_hex(chip.rgb)));
                        if !chip.in_gamut {
                            for (a, b) in [
                                (cell.left_top() + vec2(3.0, 3.0), cell.right_bottom() - vec2(3.0, 3.0)),
                                (cell.right_top() + vec2(-3.0, 3.0), cell.left_bottom() + vec2(3.0, -3.0)),
                            ] {
                                ui.painter().line_segment([a, b], Stroke::new(3.0, Color32::BLACK));
                                ui.painter().line_segment([a, b], Stroke::new(1.0, Color32::WHITE));
                            }
                        }
                        if self.candidate == Some(tile.index) || response.has_focus() {
                            outline(ui, cell);
                        }
                        response.on_hover_text(label);
                    }
                });
        });

        self.footer(ui, rect, base).or(apply)
    }

    fn footer(&mut self, ui: &Ui, rect: Rect, base: Id) -> Option<u32> {
        let ink = argb(PANEL_TITLE);
        let mut apply = None;
        let footer = rect.bottom() - FOOTER + 4.0;
        if let Some(chip) = self.candidate.and_then(|i| chips().get(i)) {
            let sample = Rect::from_min_size(pos2(rect.left() + 2.0, footer + 2.0), vec2(28.0, 38.0));
            ui.painter().rect_filled(sample, 4, srgb(of_hex(chip.rgb)));
            ui.painter().rect_stroke(sample, 4, Stroke::new(1.0, argb(PANEL_TITLE)), StrokeKind::Inside);
            let name =
                if chip.in_gamut { notation(chip) } else { format!("{} · {}", notation(chip), tr("Outside sRGB")) };
            text_in(
                ui.painter(),
                pos2(rect.left() + 36.0, footer + 9.0),
                Align2::LEFT_CENTER,
                &name,
                13.0,
                Weight::Medium,
                ink,
                rect.width() - 38.0,
            );
            let [r, g, b] = [16, 8, 0].map(|shift| (chip.rgb >> shift) & 255);
            let hex = format!("#{:06X}   RGB {r} {g} {b}", chip.rgb);
            text_in(
                ui.painter(),
                pos2(rect.left() + 36.0, footer + 25.0),
                Align2::LEFT_CENTER,
                &hex,
                11.0,
                Weight::Regular,
                ink,
                rect.width() - 38.0,
            );
            let status = if chip.in_gamut {
                tr("sRGB atlas approximation")
            } else {
                tr("Clipped preview · approximation only")
            };
            text_in(
                ui.painter(),
                pos2(rect.left() + 36.0, footer + 39.0),
                Align2::LEFT_CENTER,
                status,
                10.5,
                Weight::Regular,
                ink,
                rect.width() - 38.0,
            );
            let w = (rect.width() - 4.0) / 2.0;
            let copy = Rect::from_min_size(pos2(rect.left(), rect.bottom() - 26.0), vec2(w, 26.0));
            let use_rect = Rect::from_min_size(pos2(rect.left() + w + 4.0, rect.bottom() - 26.0), vec2(w, 26.0));
            #[cfg(test)]
            {
                self.use_rect = Some(use_rect);
            }
            let copy_label = if chip.in_gamut { tr("Copy HEX") } else { tr("Copy approx. HEX") };
            let use_label = if chip.in_gamut { tr("Use color") } else { tr("Use clipped approx.") };
            if control(ui, copy, base.with("copy"), copy_label, false, true).clicked() {
                ui.ctx().copy_text(format!("#{:06X}", chip.rgb));
            }
            if control(ui, use_rect, base.with("apply"), use_label, true, true)
                .on_hover_text(tr("Atlas values are sRGB approximations. Other canvas profiles can interpret the same encoded RGB differently."))
                .clicked() {
                apply = self.apply(!chip.in_gamut);
            }
        }
        apply
    }
}

fn outline(ui: &Ui, rect: Rect) {
    ui.painter().rect_stroke(rect, 3, Stroke::new(3.0, Color32::BLACK), StrokeKind::Inside);
    ui.painter().rect_stroke(rect.shrink(1.0), 2, Stroke::new(1.5, Color32::WHITE), StrokeKind::Inside);
}
fn control(ui: &Ui, rect: Rect, id: Id, label: &str, selected: bool, enabled: bool) -> Response {
    let response = ui.interact(rect, id, if enabled { Sense::click() } else { Sense::hover() });
    let fill = if selected { argb(pc::ACCENT) } else { argb(MODEL_BUTTON) };
    ui.painter().rect_filled(rect, 4, fill);
    let ink = if selected { Color32::WHITE } else { argb(PANEL_TITLE) };
    text_in(ui.painter(), rect.center(), Align2::CENTER_CENTER, label, 11.5, Weight::Medium, ink, rect.width() - 2.0);
    if response.has_focus() {
        outline(ui, rect);
    }
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, enabled, selected, label));
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::colours::{Colours, Mode, to_hex};
    use egui::{Context, Event, PointerButton, Pos2, RawInput};
    use menrva_core::CanvasSession;

    #[test]
    fn munsell_native_atlas_all_pages_keep_actual_sparse_coordinates() {
        let source = chips();
        assert!(!source.is_empty());
        let mut seen = vec![0; source.len()];
        for hue in (0..40).map(Some).chain(std::iter::once(None)) {
            let p = atlas(hue);
            assert!(!p.tiles.is_empty());
            assert!(p.values.windows(2).all(|a| a[0] > a[1]));
            assert!(p.chromas.windows(2).all(|a| a[0] < a[1]));
            let mut positions = std::collections::BTreeSet::new();
            for t in &p.tiles {
                let c = &source[t.index];
                assert!(positions.insert((t.row, t.col)));
                assert_eq!((p.values[t.row], p.chromas[t.col]), (c.value_tenths, c.chroma));
                assert!(c.hue == hue || c.hue.is_none());
                if c.hue == hue {
                    seen[t.index] += 1;
                }
            }
            // Some atlas cells are absent, and real outside-screen-gamut
            // and ordinary real displayable cells are different statuses.
            if hue.is_some() {
                assert!(p.values.len() * p.chromas.len() >= p.tiles.len());
            }
        }
        assert!(seen.into_iter().all(|n| n == 1), "every actual reference in its own page");
        assert!(source.iter().any(|c| !c.in_gamut));
        assert!(source.iter().any(|c| c.in_gamut && c.hue.is_some()));
        let high = source.iter().enumerate().find(|(_, c)| c.hue == Some(30) && c.value_tenths == 10 && c.chroma == 38);
        assert!(high.is_some(), "actual 7.5PB 1/38 from real.dat must be reachable, not silently capped");
        let (i, _) = high.unwrap();
        assert!(atlas(Some(30)).tile(i).is_some());
    }

    #[test]
    fn munsell_native_state_exact_candidate_and_explicit_clipped_approximation() {
        let rgb = 0x3F72B1;
        let mut picker = MunsellPicker::default();
        picker.sync(rgb);
        let (near, _) = picker.closest.unwrap();
        assert!(chips()[near].in_gamut);
        assert_eq!(picker.current, Some(rgb));
        assert_eq!(picker.candidate, Some(near));
        // Page browsing chooses a reference, not an underlying paint color.
        picker.page(Some(30));
        assert_eq!(picker.current, Some(rgb));
        let i = atlas(Some(30)).tiles.iter().find(|t| !chips()[t.index].in_gamut).unwrap().index;
        picker.select(i);
        assert_eq!(picker.chosen(false), None);
        assert_eq!(picker.apply(false), None);
        assert_eq!(picker.current, Some(rgb));
        let preview = chips()[i].rgb;
        assert_eq!(picker.chosen(true), Some(preview));
        assert_eq!(picker.apply(true), Some(preview));
        assert_eq!(picker.candidate, Some(i));
        picker.sync(preview);
        assert_eq!(picker.candidate, Some(i), "preserve exact selected notation after commit");
        picker.sync(0xFFFFFF);
        assert_eq!(picker.hue, None);
        assert_eq!(chips()[picker.candidate.unwrap()].rgb, 0xFFFFFF);
        picker.reset();
        picker.sync(0x000000);
        assert_eq!(picker.hue, None);
        assert_eq!(chips()[picker.candidate.unwrap()].rgb, 0x000000);
    }

    fn pointer(at: Pos2, pressed: bool) -> Vec<Event> {
        vec![
            Event::PointerMoved(at),
            Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE },
        ]
    }

    #[test]
    fn munsell_native_keyboard_and_clipboard_are_explicit() {
        let ctx = Context::default();
        crate::look::install_fonts(&ctx);
        let mut picker = MunsellPicker::default();
        let rgb = 0x35547B;
        let rect = Rect::from_min_size(pos2(16.0, 16.0), vec2(350.0, 440.0));
        let file = std::env::temp_dir().join(format!("procraft-munsell-key-test-{}.json", std::process::id()));
        let palettes = Palettes::open(file.to_string_lossy().into_owned());
        let mut step = 0;
        let mut frame = |picker: &mut MunsellPicker, events: Vec<Event>| {
            step += 1;
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(500.0, 550.0))),
                time: Some(f64::from(step) / 60.0),
                events,
                ..RawInput::default()
            };
            let mut selected = None;
            let mut output = ctx.run_ui(raw, |ui| selected = picker.show(ui, rect, rgb, palettes.as_ref()));
            // The headless interaction test intentionally does not submit textures.
            output.textures_delta.clear();
            (selected, output.platform_output.commands)
        };
        let key = |key, pressed| {
            vec![Event::Key { key, physical_key: Some(key), pressed, repeat: false, modifiers: Modifiers::NONE }]
        };
        for _ in 0..3 {
            assert_eq!(frame(&mut picker, vec![]).0, None);
        }
        // Click an actual visible chip with an in-gamut horizontal neighbor.
        let page = atlas(picker.hue);
        let (from, at, next, arrow) = picker
            .visible
            .iter()
            .find_map(|&(from, at)| {
                [(true, Key::ArrowRight), (false, Key::ArrowLeft)].into_iter().find_map(|(right, arrow)| {
                    let next = page.neighbor(from, Direction::Horizontal(right))?;
                    (chips()[from].in_gamut && chips()[next].in_gamut && chips()[next].rgb != rgb)
                        .then_some((from, at, next, arrow))
                })
            })
            .expect("visible adjacent in-gamut tiles");
        assert_eq!(frame(&mut picker, pointer(at.center(), true)).0, None);
        assert_eq!(frame(&mut picker, pointer(at.center(), false)).0, None);
        assert_eq!(picker.candidate, Some(from));
        assert_eq!(frame(&mut picker, key(arrow, true)).0, None);
        assert_eq!(picker.candidate, Some(next));
        frame(&mut picker, key(arrow, false));
        assert_eq!(picker.current, Some(rgb));
        let copy = pos2(rect.left() + (rect.width() - 4.0) / 4.0, rect.bottom() - 13.0);
        assert_eq!(frame(&mut picker, pointer(copy, true)).0, None);
        let (changed, commands) = frame(&mut picker, pointer(copy, false));
        assert_eq!(changed, None);
        assert!(
            commands.iter().any(
                |cmd| matches!(cmd, egui::OutputCommand::CopyText(s) if s == &format!("#{:06X}", chips()[next].rgb))
            )
        );
        assert_eq!(picker.current, Some(rgb));
        // Re-focus a chip by pointer, and Enter commits only that candidate.
        let position = picker.visible.iter().find(|(i, _)| *i == next).expect("revealed neighbor").1.center();
        assert_eq!(frame(&mut picker, pointer(position, true)).0, None);
        assert_eq!(frame(&mut picker, pointer(position, false)).0, None);
        assert_eq!(frame(&mut picker, key(Key::Enter, true)).0, Some(chips()[next].rgb));
    }

    #[test]
    fn munsell_native_background_owner_survives_panel_frames_without_leaking_to_brush() {
        let mut colours = Colours::default();
        let mut background = MunsellPicker::default();
        let brush_rgb = 0x35547B;
        // Same numerical RGB on the two owners makes accidental reuse of
        // the staged candidate particularly hard to detect without swapping.
        let background_rgb = brush_rgb;
        colours.panel_shown(true);
        colours.munsell.sync(brush_rgb);
        let brush_index = colours.munsell.candidate;
        colours.swap_munsell(&mut background);
        colours.munsell.sync(background_rgb);
        let bg_index = menrva_core::munsell::lookup_notation("5R 5/2").unwrap();
        colours.munsell.page(chips()[bg_index].hue);
        colours.munsell.select(bg_index);
        colours.munsell.open_study();
        colours.swap_munsell(&mut background);
        assert_eq!(colours.munsell.candidate, brush_index);
        assert!(!colours.munsell.study.open);
        // Actual main frame calls panel_shown(false) for a Layers picker.
        for _ in 0..3 {
            colours.panel_shown(false);
            colours.swap_munsell(&mut background);
            colours.munsell.sync(background_rgb);
            assert_eq!(colours.munsell.candidate, Some(bg_index));
            assert!(colours.munsell.study.open);
            colours.swap_munsell(&mut background);
        }
        assert!(colours.munsell.candidate.is_none());
        assert!(!colours.munsell.study.open);
        colours.panel_shown(true);
        colours.munsell.sync(brush_rgb);
        assert_eq!(colours.munsell.candidate, brush_index);
        assert!(!colours.munsell.study.open);
    }

    #[test]
    fn munsell_native_mask_and_brush_owner_equal_rgb_distinct_staged_state_and_focus() {
        let (ctx, mut look, mut drop) =
            (Context::default(), crate::look::Look::default(), crate::colour_drop::ColourDrop::default());
        crate::look::install_fonts(&ctx);
        let session = CanvasSession::new(64, 64);
        let mut colours = Colours { mode: Mode::Munsell, ..Colours::default() };
        let neutral = menrva_core::munsell::lookup_notation("N 5/").unwrap();
        let shared = chips()[neutral].rgb;
        let layer = session.layers().iter().find(|l| l.current && l.kind == menrva_core::LayerType::Paint).unwrap().id;
        let follow = |c: &mut Colours| {
            c.follow_mask(
                &session,
                session.layers().iter().any(|l| l.current && l.kind == menrva_core::LayerType::Mask),
            );
        };
        // Use real layer/mask custody and give both paint roles the exact
        // same committed RGB. A cache keyed only by RGB cannot distinguish.
        colours.set_rgb(&session, shared);
        let mask = session.add_mask(layer).unwrap();
        assert!(session.layers().iter().any(|l| l.current && l.id == mask && l.kind == menrva_core::LayerType::Mask));
        follow(&mut colours);
        colours.set_rgb(&session, shared);
        assert!(session.select_layer(layer));
        follow(&mut colours);
        let (brush_hsv, mask_hsv) = colours.brush_and_mask();
        // Achromatic HSV can retain a different remembered hue while
        // its actual displayed RGB is exactly identical.
        assert_eq!(to_hex(crate::colours::hsv_to_rgb(brush_hsv)), shared);
        assert_eq!(to_hex(crate::colours::hsv_to_rgb(mask_hsv)), shared);
        assert_eq!(to_hex(colours.rgb()), shared);
        session.set_brush_opacity(0.37);
        let opacity = session.info().opacity;
        let secondary = colours.secondary;
        let palette = colours.palettes.list();
        let history_before = colours.history.colours();
        colours.panel_shown(true);
        let button = Rect::from_min_size(pos2(1000., 10.), vec2(40., 40.));
        let mut history = true;
        let mut step = 0;
        let mut run = |c: &mut Colours, events: Vec<Event>| -> Rect {
            let mut shown = Rect::NOTHING;
            step += 1;
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200., 850.))),
                time: Some(f64::from(step) / 60.),
                events,
                ..Default::default()
            };
            let mut output = ctx.run_ui(raw, |ui| {
                shown = c.show(ui.ctx(), &mut look, &session, &mut drop, button, &mut history, &mut Vec::new());
            });
            output.textures_delta.clear();
            crate::panel::body(shown)
        };
        let _ = run(&mut colours, vec![]);
        let _ = run(&mut colours, vec![]);
        assert_eq!(colours.munsell.current, Some(shared));
        assert_eq!(colours.munsell.candidate, Some(neutral));
        let brush_scope = colours.munsell.grid_scope.unwrap();
        let (brush_stage, brush_cell) = colours
            .munsell
            .visible
            .iter()
            .copied()
            .find(|(i, r)| *i != neutral && chips()[*i].in_gamut && chips()[*i].rgb != shared && r.is_positive())
            .expect("actual visible alternate brush atlas chip");
        run(&mut colours, pointer(brush_cell.center(), true));
        run(&mut colours, pointer(brush_cell.center(), false));
        assert_eq!(colours.munsell.candidate, Some(brush_stage));
        assert!(ctx.memory(|m| m.has_focus(brush_scope.with(brush_stage))));
        assert_eq!(to_hex(colours.rgb()), shared);
        assert_eq!(session.color(), colours.rgb().to_vec());
        // Entering the mask role with the SAME color used to keep this
        // brush candidate and focused widget (sync(shared) was a no-op).
        assert!(session.select_layer(mask));
        follow(&mut colours);
        colours.panel_shown(true);
        let _ = run(&mut colours, vec![]);
        assert_eq!(colours.munsell.current, Some(shared));
        assert_eq!(colours.munsell.candidate, Some(neutral));
        assert_eq!(colours.other_munsell.candidate, Some(brush_stage));
        assert!(!colours.munsell.study.open);
        let mask_scope = colours.munsell.grid_scope.unwrap();
        assert_ne!(mask_scope, brush_scope);
        assert!(!ctx.memory(|m| m.has_focus(mask_scope.with(brush_stage))));
        let enter = Event::Key {
            key: Key::Enter,
            physical_key: Some(Key::Enter),
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        let _ = run(&mut colours, vec![enter]);
        assert_eq!(colours.munsell.candidate, Some(neutral));
        assert_eq!(to_hex(colours.rgb()), shared, "brush's old focus cannot commit on mask");
        assert_eq!(session.color(), colours.rgb().to_vec());

        // Stage a separate mask reference by actual swatch and enter its
        // Study. No commit, no change in brush's stored source identity.
        let (mask_stage, mask_cell) = colours
            .munsell
            .visible
            .iter()
            .copied()
            .find(|(i, r)| {
                *i != neutral
                    && *i != brush_stage
                    && chips()[*i].in_gamut
                    && chips()[*i].rgb != shared
                    && r.is_positive()
            })
            .expect("actual visible alternate mask atlas chip");
        run(&mut colours, pointer(mask_cell.center(), true));
        let body = run(&mut colours, pointer(mask_cell.center(), false));
        assert_eq!(colours.munsell.candidate, Some(mask_stage));
        let study_at = pos2(body.right() - 8. - 28., body.top() + crate::colours::HEADER_HEIGHT + 2. + 67.5);
        run(&mut colours, pointer(study_at, true));
        run(&mut colours, pointer(study_at, false));
        run(&mut colours, vec![]);
        assert!(colours.munsell.study.open);
        assert_eq!(to_hex(colours.rgb()), shared);
        assert!(session.select_layer(layer));
        follow(&mut colours);
        colours.panel_shown(true);
        run(&mut colours, vec![]);
        assert_eq!(colours.munsell.candidate, Some(brush_stage));
        assert!(!colours.munsell.study.open);
        assert_eq!(colours.munsell.grid_scope, Some(brush_scope));
        assert_eq!(colours.other_munsell.candidate, Some(mask_stage));
        assert!(colours.other_munsell.study.open);
        assert!(session.select_layer(mask));
        follow(&mut colours);
        colours.panel_shown(true);
        run(&mut colours, vec![]);
        assert_eq!(colours.munsell.candidate, Some(mask_stage));
        assert!(colours.munsell.study.open);
        let use_at = colours.munsell.use_rect.unwrap().center();
        run(&mut colours, pointer(use_at, true));
        run(&mut colours, pointer(use_at, false));
        let mask_selected = chips()[mask_stage].rgb;
        assert_eq!(to_hex(colours.rgb()), mask_selected);
        assert_eq!(session.color(), colours.rgb().to_vec());
        assert_eq!(colours.munsell.candidate, Some(mask_stage));
        assert_eq!(colours.brush_and_mask().0, brush_hsv);
        assert_eq!(session.info().opacity, opacity);
        assert_eq!(colours.secondary, secondary);
        assert_eq!(colours.history.colours(), history_before);
        assert_eq!(colours.palettes.list(), palette);
        assert!(session.select_layer(layer));
        follow(&mut colours);
        colours.panel_shown(true);
        run(&mut colours, vec![]);
        assert_eq!(to_hex(colours.rgb()), shared);
        assert_eq!(session.color(), colours.rgb().to_vec());
        assert_eq!(colours.munsell.candidate, Some(brush_stage));
        assert_eq!(colours.other_munsell.candidate, Some(mask_stage));

        // Existing Layers background owner uses the same visible panel
        // while separately swapping its stage. Exercise its same-code
        // case too, without touching either brush or mask stage.
        let mut background = MunsellPicker::default();
        colours.background = true;
        colours.swap_munsell(&mut background);
        run(&mut colours, vec![]);
        assert_eq!(colours.munsell.candidate, Some(neutral));
        let background_scope = colours.munsell.grid_scope.unwrap();
        assert_ne!(background_scope, brush_scope);
        assert_ne!(background_scope, mask_scope);
        let (background_stage, cell) = colours
            .munsell
            .visible
            .iter()
            .copied()
            .find(|(i, r)| {
                *i != neutral && *i != brush_stage && *i != mask_stage && chips()[*i].in_gamut && r.is_positive()
            })
            .expect("actual visible alternate background chip");
        run(&mut colours, pointer(cell.center(), true));
        run(&mut colours, pointer(cell.center(), false));
        assert_eq!(colours.munsell.candidate, Some(background_stage));
        colours.swap_munsell(&mut background);
        colours.background = false;
        assert_eq!(colours.munsell.candidate, Some(brush_stage));
        assert_eq!(colours.other_munsell.candidate, Some(mask_stage));
        assert_eq!(background.candidate, Some(background_stage));
        assert_eq!(session.color(), colours.rgb().to_vec());
        // Existing panel closure discards transient stages on BOTH
        // ordinary roles, not the separately owned Layers popover.
        colours.panel_shown(false);
        assert!(colours.munsell.candidate.is_none() && colours.other_munsell.candidate.is_none());
        assert_eq!(background.candidate, Some(background_stage));
        std::mem::drop(run);

        // Actual floating panel also draws through owner-scoped widget
        // IDs; closing/reopening did not resurrect the old stages.
        colours.floating = Some(pos2(250., 150.));
        colours.panel_shown(false);
        // This test observes the floating widget's interaction, not painting.
        // Keep any real backend texture commands from each frame; the
        // already-warmed font atlas need not emit an update on every frame.
        let mut floating_textures = Vec::new();
        let mut floating = |c: &mut Colours| {
            step += 1;
            let mut output = ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200., 850.))),
                    time: Some(f64::from(step) / 60.),
                    ..Default::default()
                },
                |ui| {
                    let _ = c.show_floating(ui.ctx(), &mut look, &session, &mut Vec::new());
                },
            );
            floating_textures.push((
                std::mem::take(&mut output.textures_delta.set),
                std::mem::take(&mut output.textures_delta.free),
            ));
            assert!(output.textures_delta.is_empty());
            output
        };
        let _ = floating(&mut colours);
        let _ = floating(&mut colours);
        assert_eq!(colours.munsell.candidate, Some(neutral));
        let floating_brush = colours.munsell.grid_scope.unwrap();
        assert!(session.select_layer(mask));
        follow(&mut colours);
        let _ = floating(&mut colours);
        assert_eq!(colours.munsell.current, Some(mask_selected));
        assert_eq!(colours.munsell.candidate, nearest(mask_selected).map(|(i, _)| i));
        assert_ne!(colours.munsell.grid_scope, Some(floating_brush));
        assert!(!colours.munsell.study.open);
        assert_eq!(session.info().opacity, opacity);
        assert_eq!(colours.palettes.list(), palette);
        assert_eq!(floating_textures.len(), 3, "every floating frame's texture commands observed");
        eprintln!("NATIVE MUNSELL MASK BRUSH BACKGROUND OWNER STAGES, REAL DOCKED AND FLOATING FOCUS CUSTODY EXECUTED");
    }

    #[test]
    fn munsell_native_same_rgb_document_and_profile_target_custody() {
        use menrva_engine::profile::Profile;
        let (ctx, mut look, mut drop) =
            (Context::default(), crate::look::Look::default(), crate::colour_drop::ColourDrop::default());
        crate::look::install_fonts(&ctx);
        let first = CanvasSession::new(64, 64);
        let second = CanvasSession::new(64, 64);
        assert!(first.set_new_profile(Profile::Srgb.name().to_owned()));
        assert!(second.set_new_profile(Profile::DisplayP3.name().to_owned()));
        let mut colours = Colours { mode: Mode::Munsell, ..Colours::default() };
        let neutral = menrva_core::munsell::lookup_notation("N 5/").unwrap();
        let shared = chips()[neutral].rgb;
        colours.set_rgb(&first, shared);
        first.set_brush_opacity(0.37);
        second.set_brush_opacity(0.61);
        let old_opacity = first.info().opacity;
        let next_opacity = second.info().opacity;
        let secondary = colours.secondary;
        let history_before = colours.history.colours();
        let palettes = colours.palettes.list();
        colours.panel_shown(true);
        let button = Rect::from_min_size(pos2(1000., 10.), vec2(40., 40.));
        let mut history = true;
        let mut step = 0;
        let mut run = |c: &mut Colours, session: &CanvasSession, events: Vec<Event>, floating: bool| -> Rect {
            let mut shown = Rect::NOTHING;
            step += 1;
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200., 850.))),
                time: Some(f64::from(step) / 60.),
                events,
                ..Default::default()
            };
            let mut output = ctx.run_ui(raw, |ui| {
                if floating {
                    shown = c.show_floating(ui.ctx(), &mut look, session, &mut Vec::new()).unwrap();
                } else {
                    shown = c.show(ui.ctx(), &mut look, session, &mut drop, button, &mut history, &mut Vec::new());
                }
            });
            output.textures_delta.clear();
            crate::panel::body(shown)
        };
        let alternate = |c: &Colours| {
            c.munsell
                .visible
                .iter()
                .copied()
                .find(|(i, r)| *i != neutral && chips()[*i].in_gamut && chips()[*i].rgb != shared && r.is_positive())
                .expect("actual visible alternate exact swatch")
        };
        let enter = |pressed| Event::Key {
            key: Key::Enter,
            physical_key: Some(Key::Enter),
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        run(&mut colours, &first, vec![], false);
        run(&mut colours, &first, vec![], false);
        let (old, old_cell) = alternate(&colours);
        run(&mut colours, &first, pointer(old_cell.center(), true), false);
        run(&mut colours, &first, pointer(old_cell.center(), false), false);
        let before_scope = colours.munsell.grid_scope.unwrap();
        assert_eq!(colours.munsell.candidate, Some(old));
        assert!(ctx.memory(|m| m.has_focus(before_scope.with(old))));
        assert_eq!(to_hex(colours.rgb()), shared);
        run(&mut colours, &first, vec![], false);
        assert_eq!(colours.munsell.candidate, Some(old), "ordinary stable frames preserve the staged exact chip");
        assert_eq!(colours.munsell.grid_scope, Some(before_scope));

        // Actual profile assignment and the current-color conversion used
        // by Canvas Information. D65 neutral numbers remain identical.
        let from = first.profile();
        assert!(first.change_profile(Profile::DisplayP3.name().to_owned()));
        let turned = crate::canvas_info::colour_in(shared, &from, &first.profile());
        assert_eq!(turned, shared);
        colours.set_rgb(&first, turned);
        colours.follow_munsell_target(&first);
        run(&mut colours, &first, vec![enter(true)], false);
        run(&mut colours, &first, vec![enter(false)], false);
        let p3_scope = colours.munsell.grid_scope.unwrap();
        assert_ne!(p3_scope, before_scope);
        assert_eq!(colours.munsell.current, Some(shared));
        assert_eq!(colours.munsell.candidate, Some(neutral));
        assert!(!ctx.memory(|m| m.has_focus(p3_scope.with(old))));
        assert_eq!(to_hex(colours.rgb()), shared, "old focused P3-stage Enter cannot commit");
        assert_eq!(first.color(), colours.rgb().to_vec());

        // A genuine freshly staged P3 chip remains noncommitting, then
        // press (but do not release) its existing Use control.
        let (stage, cell) = alternate(&colours);
        run(&mut colours, &first, pointer(cell.center(), true), false);
        run(&mut colours, &first, pointer(cell.center(), false), false);
        assert_eq!(colours.munsell.candidate, Some(stage));
        let button = colours.munsell.use_rect.unwrap().center();
        run(&mut colours, &first, pointer(button, true), false);
        assert_eq!(to_hex(colours.rgb()), shared);

        // The actual interface reuses Colours and sends its chosen color
        // to the newly opened artwork. Equal dimensions/profile/RGB do
        // not carry the candidate or old held widget into that artwork.
        assert_eq!(first.profile(), second.profile());
        colours.follow_munsell_target(&second);
        colours.send(&second);
        run(&mut colours, &second, pointer(button, false), false);
        run(&mut colours, &second, vec![], false);
        let second_scope = colours.munsell.grid_scope.unwrap();
        assert_ne!(second_scope, p3_scope);
        assert_eq!(colours.munsell.candidate, Some(neutral));
        assert_eq!(to_hex(colours.rgb()), shared, "old Use release cannot commit to another document");
        assert_eq!(second.color(), colours.rgb().to_vec());
        assert_eq!(first.color(), colours.rgb().to_vec());

        // The new owner can still explicitly stage and commit a real
        // exact chip. The atlas's existing raw sRGB-code semantics and
        // non-sRGB approximation warning are deliberately unchanged.
        let (fresh, cell) = alternate(&colours);
        run(&mut colours, &second, pointer(cell.center(), true), false);
        run(&mut colours, &second, pointer(cell.center(), false), false);
        assert_eq!(colours.munsell.candidate, Some(fresh));
        assert_eq!(to_hex(colours.rgb()), shared);
        let use_at = colours.munsell.use_rect.unwrap().center();
        run(&mut colours, &second, pointer(use_at, true), false);
        run(&mut colours, &second, pointer(use_at, false), false);
        assert_eq!(to_hex(colours.rgb()), chips()[fresh].rgb);
        assert_eq!(second.color(), colours.rgb().to_vec());
        assert_eq!(to_hex(first.color().try_into().unwrap()), shared);
        run(&mut colours, &second, vec![], false);
        assert_eq!(colours.munsell.candidate, Some(fresh), "explicit identity survives the same active target");

        colours.set_rgb(&second, shared);
        colours.floating = Some(pos2(250., 150.));
        colours.panel_shown(false); // still shown by the floating owner
        run(&mut colours, &second, vec![], true);
        run(&mut colours, &second, vec![], true);
        let (stale, cell) = alternate(&colours);
        run(&mut colours, &second, pointer(cell.center(), true), true);
        run(&mut colours, &second, pointer(cell.center(), false), true);
        let floats = colours.munsell.grid_scope.unwrap();
        assert_eq!(colours.munsell.candidate, Some(stale));
        assert!(ctx.memory(|m| m.has_focus(floats.with(stale))));
        // No explicit UI owner hook here: the floating native draw
        // itself must follow a changed document encoding.
        assert!(second.set_new_profile(Profile::Srgb.name().to_owned()));
        run(&mut colours, &second, vec![enter(true)], true);
        run(&mut colours, &second, vec![enter(false)], true);
        assert_ne!(colours.munsell.grid_scope, Some(floats));
        assert_eq!(colours.munsell.candidate, Some(neutral));
        assert_eq!(to_hex(colours.rgb()), shared);
        assert_eq!(second.color(), colours.rgb().to_vec());
        let (study, cell) = alternate(&colours);
        run(&mut colours, &second, pointer(cell.center(), true), true);
        run(&mut colours, &second, pointer(cell.center(), false), true);
        assert_eq!(colours.munsell.candidate, Some(study));
        colours.munsell.open_study();
        run(&mut colours, &second, vec![], true);
        assert!(colours.munsell.study.open);
        assert!(second.set_new_profile(Profile::SrgbV4Appearance.name().to_owned()));
        run(&mut colours, &second, vec![], true);
        assert!(!colours.munsell.study.open);
        assert_eq!(colours.munsell.candidate, Some(neutral));
        assert_eq!(to_hex(colours.rgb()), shared);
        assert_eq!(first.info().opacity, old_opacity);
        assert_eq!(second.info().opacity, next_opacity);
        assert_eq!(colours.secondary, secondary);
        assert_eq!(colours.history.colours(), history_before);
        assert_eq!(colours.palettes.list(), palettes);
        eprintln!("NATIVE MUNSELL SAME-CODE ARTWORK PROFILE STAGE FOCUS AND HELD RELEASE CUSTODY EXECUTED");
    }

    #[test]
    fn munsell_native_docked_tab_select_commit_and_background_owner() {
        let (ctx, mut look, mut drop) =
            (Context::default(), crate::look::Look::default(), crate::colour_drop::ColourDrop::default());
        crate::look::install_fonts(&ctx);
        let session = CanvasSession::new(64, 64);
        let mut colours = Colours::default();
        let original = 0x35547B;
        colours.set_rgb(&session, original);
        session.set_brush_opacity(0.37);
        let opacity = session.info().opacity;
        let secondary = colours.secondary;
        colours.panel_shown(true);
        let button = Rect::from_min_size(pos2(1000.0, 10.0), vec2(40.0, 40.0));
        let mut history = true;
        let mut step = 0;
        let mut run = |colours: &mut Colours, events: Vec<Event>| -> Rect {
            let mut shown = Rect::NOTHING;
            step += 1;
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 850.0))),
                time: Some(f64::from(step) / 60.0),
                events,
                ..RawInput::default()
            };
            let mut output = ctx.clone().run_ui(raw, |ui| {
                shown = colours.show(ui.ctx(), &mut look, &session, &mut drop, button, &mut history, &mut Vec::new());
            });
            output.textures_delta.clear();
            crate::panel::body(shown)
        };
        let body = run(&mut colours, vec![]);
        run(&mut colours, vec![]);
        let tab = pos2(body.left() + body.width() * 5.5 / 6.0, body.bottom() - 35.0);
        run(&mut colours, pointer(tab, true));
        run(&mut colours, pointer(tab, false));
        run(&mut colours, vec![]);
        run(&mut colours, vec![]);
        assert_eq!(colours.mode, Mode::Munsell);
        assert!(colours.takes_keys());
        assert!(!colours.modal());
        assert_eq!(to_hex(colours.rgb()), original);
        assert_eq!(session.info().opacity, opacity);

        // Pick an actually visible, in-gamut atlas tile in the real
        // native widget, with RGB distinct from the original.
        let (index, cell) = colours
            .munsell
            .visible
            .iter()
            .copied()
            .find(|(i, r)| {
                let chip = &chips()[*i];
                chip.in_gamut && chip.rgb != original && r.is_positive()
            })
            .expect("visible displayable swatch");
        run(&mut colours, pointer(cell.center(), true));
        run(&mut colours, pointer(cell.center(), false));
        run(&mut colours, vec![]);
        assert_eq!(colours.munsell.candidate, Some(index));
        assert_eq!(to_hex(colours.rgb()), original, "browsing/clicking a swatch stages but does not recolor");
        assert_eq!(session.color(), colours.rgb().to_vec());
        let use_at = colours.munsell.use_rect.unwrap().center();
        run(&mut colours, pointer(use_at, true));
        run(&mut colours, pointer(use_at, false));
        let expected = chips()[index].rgb;
        assert_eq!(to_hex(colours.rgb()), expected);
        assert_eq!(session.color(), colours.rgb().to_vec());
        assert_eq!(session.info().opacity, opacity);
        assert_eq!(colours.secondary, secondary);
        colours.panel_shown(false);
        assert!(colours.previous(&session));
        assert_eq!(to_hex(colours.rgb()), original);
        // Background picker has a different existing color owner; the
        // exact same native action must not send anything to the brush.
        let old = session.color();
        colours.background = true;
        run(&mut colours, vec![]);
        run(&mut colours, vec![]);
        let (j, r) = colours
            .munsell
            .visible
            .iter()
            .copied()
            .find(|(i, _)| chips()[*i].in_gamut && chips()[*i].rgb != original)
            .unwrap();
        run(&mut colours, pointer(r.center(), true));
        run(&mut colours, pointer(r.center(), false));
        run(&mut colours, vec![]);
        assert_eq!(colours.munsell.candidate, Some(j));
        let apply = colours.munsell.use_rect.unwrap().center();
        run(&mut colours, pointer(apply, true));
        run(&mut colours, pointer(apply, false));
        assert_eq!(to_hex(colours.rgb()), chips()[j].rgb);
        assert_eq!(session.color(), old);
        assert_eq!(session.info().opacity, opacity);
    }
}
