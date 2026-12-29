//! The compact colour picker other screens open (a gradient map's stop, Custom Canvas's
//! background, a plugin's colour), as the Android app's (ui/ColorPanel.kt, CompactColors): "Colors", a picker per
//! mode and the modes as icons, 260 wide; no swatches, history or palette. It edits a colour of its
//! own, which the screen that opened it takes as it changes.

use menrva_core::tr;

use crate::scroll::ScrollArea;
use egui::{Align2, Color32, Rect, Sense, Ui, UiBuilder, Vec2, pos2, vec2};
use menrva_core::{HueControl, Palettes, SLIDER_HUES, hue_at, hue_position};

use crate::colours::{
    self, EMPTY_SLOT, HarmonyKind, Mode, Pickers, SWATCH_EDGE, hex_pad, hex_row, hsv_to_rgb, hue_slider, of_hex,
    paint_fixed_row, rgb_of, set, slider_row, srgb, take_rgb, to_hex,
};
use crate::look::{Look, Weight, argb, pc, text};
use crate::panel::{self, PANEL_TITLE};

const WIDTH: f32 = 260.0;
const FILL: u32 = 0xFF1E1E1E;
const GROUP: u32 = 0xFF292929;
const HEX_FIELD: u32 = 0xFF343434;
/// "Colors" (9 above it, 5 below), and the tabs under the picker.
pub const TITLE: f32 = 42.0;
pub const TABS: f32 = 52.0;
/// The picker with its tallest page (Value), the arrow included.
pub const TALLEST: f32 = TITLE + 290.0 + TABS + panel::ARROW_HEIGHT;

/// What the picker did this frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Picked {
    /// The colour changed to this (0xRRGGBB).
    Colour(u32),
    /// A tap off it closed it.
    Closed,
}

pub struct CompactColours {
    /// The colour, as hue, saturation and brightness of its sRGB values (0..1).
    pub hsv: [f32; 3],
    mode: Mode,
    pickers: Pickers,
    munsell: colours::munsell_picker::MunsellPicker,
    /// Value shows red, green and blue (else hue, saturation and brightness); the hex keypad's
    /// digits typed, while it is open.
    rgb_shown: bool,
    hex: Option<String>,
    /// Its arrow under it (pointing down at what it colours), else above it.
    pub arrow_below: bool,
    /// The colour as it opened, shown beside the colour now at the title's right (a click goes back
    /// to it).
    pub before: Option<[f32; 3]>,
}

impl CompactColours {
    /// One for `rgb` (0xRRGGBB); a grey opens at `grey_hue` (0..1).
    pub fn new(rgb: u32, grey_hue: f32) -> CompactColours {
        let mut hsv = [grey_hue, 0.0, 0.0];
        take_rgb(&mut hsv, rgb);
        CompactColours {
            hsv,
            mode: Mode::Disc,
            pickers: Pickers::default(),
            munsell: colours::munsell_picker::MunsellPicker::default(),
            rgb_shown: false,
            hex: None,
            arrow_below: true,
            before: None,
        }
    }

    pub fn rgb(&self) -> u32 {
        to_hex(hsv_to_rgb(self.hsv))
    }

    /// The hex keypad or atlas takes the hardware keys.
    pub fn takes_keys(&self) -> bool {
        self.hex.is_some()
            || self.mode == Mode::Munsell
            || self.mode == Mode::Harmony && self.pickers.reference_lab.open
    }

    /// Only the hex keypad intercepts Escape; the atlas page may close.
    pub(crate) fn takes_escape(&self) -> bool {
        self.hex.is_some()
    }

    /// How tall the mode shown's picker is.
    fn body_height(&self) -> f32 {
        match self.mode {
            Mode::Disc => 4.0 + 240.0 + 6.0,
            Mode::Classic => 248.0 + 40.0,
            Mode::Harmony => 10.0 + 200.0 + 8.0 + 36.0,
            Mode::Value => 36.0 + 6.0 + 188.0 + 6.0 + 44.0 + 10.0,
            Mode::Palettes => 240.0,
            Mode::Munsell => colours::munsell_picker::COMPACT_BODY,
        }
    }

    /// Its size, the arrow under it included.
    pub fn size(&self) -> Vec2 {
        vec2(WIDTH, TITLE + self.body_height() + TABS + panel::ARROW_HEIGHT)
    }

    /// Shows it at `rect` (as big as [`Self::size`]), its arrow under it pointing at `tip`, over
    /// everything; Harmony with the colour panel's `harmony` kind, Palettes with its `palettes`.
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        look: &mut Look,
        rect: Rect,
        tip: f32,
        palettes: &Palettes,
        harmony: HarmonyKind,
        p3: bool,
    ) -> Option<Picked> {
        let screen = ctx.content_rect();
        let left = rect.left().clamp(screen.left(), (screen.right() - rect.width()).max(screen.left()));
        let top = rect.top().clamp(screen.top(), (screen.bottom() - rect.height()).max(screen.top()));
        let rect = Rect::from_min_size(pos2(left, top), rect.size());
        let before = self.hsv;
        let mut closed = false;
        let mut value_hex = Rect::NOTHING;
        egui::Area::new(egui::Id::unique("compact colours")).fixed_pos(screen.min).order(egui::Order::Tooltip).show(
            ctx,
            |ui| {
                // allocated, so the canvas under it takes no touch
                closed = ui.allocate_rect(screen, Sense::click_and_drag()).clicked();
                ui.interact(rect, ui.scope_id().with("on"), Sense::click_and_drag());
                let body = panel::solid_frame(
                    ui,
                    look,
                    "compact colours",
                    rect,
                    tip - rect.left(),
                    self.arrow_below,
                    panel::POPOVER_CORNER,
                    FILL,
                );
                text(
                    ui.painter(),
                    pos2(body.left() + 18.0, body.top() + 9.0),
                    Align2::LEFT_TOP,
                    tr("Colors"),
                    23.0,
                    Weight::Bold,
                    argb(PANEL_TITLE),
                );
                if let Some(before) = self.before {
                    let at = pos2(body.right() - 16.0 - 43.0, body.top() + 10.0);
                    let swatch = Rect::from_min_size(at, vec2(43.0, 25.0));
                    let (was, now) = swatch.split_left_right_at_fraction(0.5);
                    let left = egui::CornerRadius { nw: 6, sw: 6, ne: 0, se: 0 };
                    let right = egui::CornerRadius { nw: 0, sw: 0, ne: 6, se: 6 };
                    ui.painter().rect_filled(was, left, srgb(hsv_to_rgb(before)));
                    ui.painter().rect_filled(now, right, srgb(of_hex(self.rgb())));
                    let edge = egui::Stroke::new(1.0, argb(SWATCH_EDGE));
                    ui.painter().rect_stroke(swatch, 6, edge, egui::StrokeKind::Inside);
                    let id = ui.scope_id().with("colour before"); // i18n: literal
                    if ui.interact(was, id, Sense::click()).clicked() {
                        self.hsv = before;
                    }
                }
                let top = body.top() + TITLE;
                value_hex = self.picker(ui, body.left(), top, palettes, harmony, p3);
                let tabs = Rect::from_min_size(pos2(body.left(), top + self.body_height()), vec2(WIDTH, TABS));
                self.tabs(ui, look, tabs);
            },
        );
        self.keypad(ctx, look, value_hex);
        if (self.mode == Mode::Munsell || self.mode == Mode::Harmony && self.pickers.reference_lab.open)
            && crate::ui::escape(ctx)
        {
            closed = true;
        }
        if closed {
            Some(Picked::Closed)
        } else if self.hsv != before {
            Some(Picked::Colour(self.rgb()))
        } else {
            None
        }
    }

    /// The mode shown's picker, 260 wide from (`left`, `top`); Harmony with the colour panel's
    /// `harmony` kind (for a canvas in P3, `p3`, or sRGB), Palettes with its `palettes`. Returns
    /// Value's hex row (else nothing).
    pub fn picker(
        &mut self,
        ui: &mut Ui,
        left: f32,
        top: f32,
        palettes: &Palettes,
        harmony: HarmonyKind,
        p3: bool,
    ) -> Rect {
        match self.mode {
            Mode::Disc => {
                let disc = Rect::from_min_size(pos2(left + 10.0, top + 4.0), vec2(240.0, 240.0));
                self.pickers.disc(ui, &mut self.hsv, disc);
            }
            Mode::Classic => {
                let square = Rect::from_min_size(pos2(left + 6.0, top), vec2(248.0, 248.0));
                self.pickers.square(ui, &mut self.hsv, square);
                // the hue only, 240 wide under the square
                let row = Rect::from_min_size(pos2(left + 10.0, square.bottom()), vec2(240.0, 36.0));
                hue_slider(ui, row, "compact hue", &mut self.hsv);
            }
            Mode::Harmony => {
                // This fixed margin is wholly outside the old wheel
                // and brightness hit rectangles, including the embedded
                // compact animation tint picker.
                let toggle = Rect::from_min_size(pos2(left + 2., top + 10.), vec2(26., 28.));
                self.pickers.reference_lab.toggle(ui, toggle, true);
                let wheel = Rect::from_min_size(pos2(left + 30.0, top + 10.0), vec2(200.0, 200.0));
                let row = Rect::from_min_size(pos2(left + 10.0, wheel.bottom() + 8.0), vec2(240.0, 36.0));
                if self.pickers.reference_lab.open {
                    let rgb = self.rgb();
                    let area = Rect::from_min_max(pos2(left + 30., top + 4.), pos2(left + WIDTH - 6., row.bottom()));
                    self.pickers.reference_lab.show(ui, area, rgb, harmony, None, None);
                } else {
                    self.pickers.harmony(ui, &mut self.hsv, wheel, harmony, p3);
                    self.pickers.harmony_brightness(ui, row, &mut self.hsv, p3);
                }
            }
            Mode::Value => return self.value(ui, left + 10.0, top),
            Mode::Palettes => {
                let list = Rect::from_min_size(pos2(left, top), vec2(WIDTH, 240.0));
                self.palettes(ui, list, palettes);
            }
            Mode::Munsell => {
                let area = Rect::from_min_size(
                    pos2(left + 6.0, top),
                    vec2(WIDTH - 12.0, colours::munsell_picker::COMPACT_BODY),
                );
                let current = self.rgb();
                if let Some(rgb) = self.munsell.show(ui, area, current, palettes) {
                    take_rgb(&mut self.hsv, rgb);
                }
            }
        }
        Rect::NOTHING
    }

    /// The modes as icons at `rect` (260 by [`TABS`]); a tap shows that mode.
    pub fn tabs(&mut self, ui: &Ui, look: &mut Look, rect: Rect) {
        if let Some(mode) = tabs_row(ui, look, rect, self.mode) {
            if mode != self.mode {
                self.munsell.reset();
            }
            self.mode = mode;
            self.hex = None;
        }
    }

    /// The hex keypad over Value's hex row `hex_row`, while it is open.
    pub fn keypad(&mut self, ctx: &egui::Context, look: &mut Look, hex_row: Rect) {
        if let Some(rgb) = hex_pad(ctx, look, &mut self.hex, hex_row) {
            take_rgb(&mut self.hsv, rgb);
        }
    }

    /// Value: HSB or RGB (a switch picks), then the hex code; 240 wide from `left`. Returns the
    /// hex row.
    fn value(&mut self, ui: &Ui, left: f32, top: f32) -> Rect {
        value_view(ui, (left, top), &mut self.hsv, &mut self.rgb_shown, &mut self.hex, (GROUP, HEX_FIELD))
    }

    /// The palettes' swatches, one grid after another (10 across, rounded 8), a tap taking a
    /// colour.
    fn palettes(&mut self, ui: &mut Ui, rect: Rect, palettes: &Palettes) {
        let list = palettes.compact_swatches();
        let mut taken = None;
        ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
            ScrollArea::vertical().id_salt("compact palettes").show(ui, |ui| {
                ui.spacing_mut().item_spacing = vec2(0.0, 10.0);
                ui.add_space(4.0 - 10.0);
                // Match egui's coarse fill-rect culling only on its regular,
                // untransformed path. Preserve debug/alternate tessellation
                // behavior and leave a conservative border around the viewport.
                let clip = compact_paint_clip(ui);
                for (n, p) in list.iter().enumerate() {
                    let (line, _) = ui.allocate_exact_size(vec2(rect.width(), 72.0), Sense::hover());
                    for (row, cells) in p.as_chunks::<10>().0.iter().enumerate() {
                        let strip = Rect::from_min_size(
                            pos2(line.left() + 10.0, line.top() + 24.0 * row as f32),
                            vec2(line.width() - 20.0, 24.0),
                        );
                        let corners = match row {
                            0 => [8.0, 8.0, 0.0, 0.0],
                            2 => [0.0, 0.0, 8.0, 8.0],
                            _ => [0.0; 4],
                        };
                        let paint = clip.is_none_or(|clip| clip.intersects(strip.expand(1.0)));
                        for (i, (cell, rgb)) in
                            paint_fixed_row(ui, strip, cells, EMPTY_SLOT, corners, paint).into_iter().enumerate()
                        {
                            let id = ui.scope_id().with(("compact swatch", n, row, i));
                            if let Some(c) = rgb
                                && ui.interact(cell, id, Sense::click()).clicked()
                            {
                                taken = Some(c);
                            }
                        }
                    }
                }
                ui.add_space(4.0);
            });
        });
        if let Some(c) = taken {
            take_rgb(&mut self.hsv, c);
        }
    }
}

/// Skip offscreen swatch *shapes* only, never the registered widgets.
fn compact_paint_clip(ui: &Ui) -> Option<Rect> {
    let coarse = ui.ctx().tessellation_options(|options| {
        options.coarse_tessellation_culling && !options.debug_ignore_clip_rects && !options.debug_paint_clip_rects
    });
    let ordinary =
        ui.ctx().layer_transform_to_global(ui.layer_id()).is_none_or(|t| t == egui::emath::TSTransform::IDENTITY);
    (coarse && ordinary).then(|| ui.clip_rect())
}

/// The modes as a row of icons, the one shown blue; returns the one tapped.
pub(crate) fn tabs_row(ui: &Ui, look: &mut Look, rect: Rect, mode: Mode) -> Option<Mode> {
    let w = rect.width() / colours::MODE_TABS.len() as f32;
    let mut chosen = None;
    for (i, (icon, label, m)) in colours::MODE_TABS.into_iter().enumerate() {
        let tab = Rect::from_min_size(pos2(rect.left() + w * i as f32, rect.top()), vec2(w, rect.height()));
        let response = ui.interact(tab, ui.scope_id().with(("compact tab", i)), Sense::click());
        response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, m == mode, tr(label)));
        if response.clicked() {
            chosen = Some(m);
        }
        // the tabs' 36 glyphs, a little smaller here. The new atlas also
        // carries its name in the compact strip so it is discoverable.
        let ink = if m == mode { argb(pc::ACCENT) } else { argb(PANEL_TITLE) };
        if m == Mode::Munsell {
            look.icon(ui, icon, pos2(tab.center().x, tab.top() + 18.0), 27.0, ink);
            crate::look::text_in(
                ui.painter(),
                pos2(tab.center().x, tab.top() + 40.0),
                Align2::CENTER_CENTER,
                tr(label),
                10.0,
                Weight::Medium,
                ink,
                w - 2.0,
            );
        } else {
            look.icon(ui, icon, tab.center(), 33.0, ink);
        }
        response.on_hover_text(tr(label));
    }
    chosen
}

/// Value's picker for `hsv`: HSB or RGB (a switch picks, `rgb_shown`), then the hex code (`hex`
/// the keypad's digits while it is open); 240 wide from `at`, its groups filled `fills` (the
/// groups', the hex field's). Returns the hex row.
pub(crate) fn value_view(
    ui: &Ui,
    (left, top): (f32, f32),
    hsv: &mut [f32; 3],
    rgb_shown: &mut bool,
    hex: &mut Option<String>,
    (group_fill, field_fill): (u32, u32),
) -> Rect {
    let switch = Rect::from_min_size(pos2(left, top), vec2(240.0, 36.0));
    ui.painter().rect_filled(switch, 9, argb(group_fill));
    for (i, label) in ["HSB", "RGB"].into_iter().enumerate() {
        let half = Rect::from_min_size(pos2(left + 120.0 * i as f32, top), vec2(120.0, 36.0));
        let on = *rgb_shown == (i == 1);
        if on {
            ui.painter().rect_filled(half, 9, argb(pc::ACCENT));
        }
        let (ink, weight) = if on { (Color32::WHITE, Weight::SemiBold) } else { (argb(PANEL_TITLE), Weight::Regular) };
        text(ui.painter(), half.center(), Align2::CENTER_CENTER, label, 15.0, weight, ink);
        if ui.interact(half, ui.scope_id().with(("value switch", i)), Sense::click()).clicked() {
            *rgb_shown = i == 1;
        }
    }
    let group = Rect::from_min_size(pos2(left, switch.bottom() + 6.0), vec2(240.0, 188.0));
    ui.painter().rect_filled(group, 10, argb(group_fill));
    let rgb = to_hex(hsv_to_rgb(*hsv));
    let [r, g, b] = [rgb >> 16 & 0xFF, rgb >> 8 & 0xFF, rgb & 0xFF];
    let now = *hsv;
    for i in 0..3 {
        let row =
            Rect::from_min_size(pos2(group.left() + 12.0, group.top() + 10.0 + 62.0 * i as f32), vec2(216.0, 44.0));
        let (letter, value, colours, shown): (&str, f32, Vec<Color32>, String) = match (*rgb_shown, i) {
            (false, 0) => (
                "H",
                hue_position(HueControl::Slider, now[0]),
                SLIDER_HUES.iter().map(|h| srgb(hsv_to_rgb([h / 360.0, 1.0, 1.0]))).collect(),
                format!("{}\u{b0}", (now[0] * 360.0).round() as i32),
            ),
            (false, 1) => (
                "S",
                now[1],
                vec![srgb(hsv_to_rgb([now[0], 0.0, now[2]])), srgb(hsv_to_rgb([now[0], 1.0, now[2]]))],
                format!("{}%", (now[1] * 100.0).round() as i32),
            ),
            (false, _) => (
                "B",
                now[2],
                vec![Color32::BLACK, srgb(hsv_to_rgb([now[0], now[1], 1.0]))],
                format!("{}%", (now[2] * 100.0).round() as i32),
            ),
            (true, 0) => ("R", r as f32 / 255.0, vec![rgb_of(0, g, b), rgb_of(255, g, b)], r.to_string()),
            (true, 1) => ("G", g as f32 / 255.0, vec![rgb_of(r, 0, b), rgb_of(r, 255, b)], g.to_string()),
            _ => ("B", b as f32 / 255.0, vec![rgb_of(r, g, 0), rgb_of(r, g, 255)], b.to_string()),
        };
        let ink = argb(PANEL_TITLE);
        let y = row.center().y;
        text(ui.painter(), pos2(row.left(), y), Align2::LEFT_CENTER, letter, 15.0, Weight::Regular, ink);
        text(ui.painter(), pos2(row.right(), y), Align2::RIGHT_CENTER, &shown, 15.0, Weight::Regular, ink);
        let track = Rect::from_min_max(pos2(row.left() + 20.0, y - 18.0), pos2(row.right() - 48.0, y + 18.0));
        let Some(to) = slider_row(ui, track, ("compact value", *rgb_shown, i), value, &colours) else {
            continue;
        };
        let byte = (to * 255.0).round() as u32;
        match (*rgb_shown, i) {
            (false, 0) => _ = set(&mut hsv[0], hue_at(HueControl::Slider, to)),
            (false, 1) => _ = set(&mut hsv[1], to),
            (false, _) => _ = set(&mut hsv[2], to),
            (true, 0) => take_rgb(hsv, byte << 16 | g << 8 | b),
            (true, 1) => take_rgb(hsv, r << 16 | byte << 8 | b),
            _ => take_rgb(hsv, r << 16 | g << 8 | byte),
        }
    }
    let row = Rect::from_min_size(pos2(left, group.bottom() + 6.0), vec2(240.0, 44.0));
    hex_row(ui, row, rgb, hex, group_fill, field_fill);
    row
}

#[cfg(test)]
mod reference_lab_tests {
    use super::*;
    use egui::{Context, Event, Modifiers, PointerButton, Pos2, RawInput};
    #[test]
    fn native_compact_palette_fixed_rows_preserve_triangles_hit_ids_offscreen_keyboard_and_scrolling() {
        use menrva_engine::palette::{Palette, write_store};

        let file = std::env::temp_dir().join(format!("menrva-compact-fixed-rows-{}.json", std::process::id()));
        let rows = (0..40)
            .map(|n| {
                Palette::new(
                    format!("Fixture {n}"),
                    (0..30).map(|i| if i == 9 || i == 20 { None } else { Some((n * 30 + i + 1) * 0x0101) }),
                )
            })
            .collect::<Vec<_>>();
        std::fs::write(&file, write_store(&rows, 17)).unwrap();
        let original = std::fs::read(&file).unwrap();
        let palettes = Palettes::open(file.to_string_lossy().into_owned());
        assert_eq!(palettes.list().len(), 40);
        let rect = Rect::from_min_size(pos2(10.0, 10.0), vec2(260.0, 240.0));
        let legacy_ctx = Context::default();
        let fixed_ctx = Context::default();
        let mut legacy = CompactColours::new(0xabcdef, 0.5);
        let mut fixed = CompactColours::new(0xabcdef, 0.5);
        // Exercise the actual pre-change path alongside the new picker in
        // the same executable, with identical contexts, events and palette.
        let old_picker = |pick: &mut CompactColours, ui: &mut Ui, ids: &mut Vec<(egui::Id, u32)>| {
            let list = palettes.list();
            let mut taken = None;
            ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
                ScrollArea::vertical().id_salt("compact palettes").show(ui, |ui| {
                    ui.spacing_mut().item_spacing = vec2(0.0, 10.0);
                    ui.add_space(4.0 - 10.0);
                    for (n, p) in list.iter().enumerate() {
                        let (line, _) = ui.allocate_exact_size(vec2(rect.width(), 72.0), Sense::hover());
                        for row in 0..3 {
                            let cells: Vec<Option<u32>> =
                                (0..10).map(|c| p.colors.get(row * 10 + c).copied().flatten()).collect();
                            let strip = Rect::from_min_size(
                                pos2(line.left() + 10.0, line.top() + 24.0 * row as f32),
                                vec2(line.width() - 20.0, 24.0),
                            );
                            let corners = match row {
                                0 => [8.0, 8.0, 0.0, 0.0],
                                2 => [0.0, 0.0, 8.0, 8.0],
                                _ => [0.0; 4],
                            };
                            // Literal pre-change paint_row geometry, not the
                            // new shared helper: this is the comparison oracle.
                            let n_cells = cells.len().max(1);
                            let w = strip.width() / n_cells as f32;
                            let [tl, tr, br, bl] = corners;
                            let mut placed = Vec::with_capacity(cells.len());
                            for (i, c) in cells.iter().enumerate() {
                                let cell = Rect::from_min_size(
                                    pos2(strip.left() + w * i as f32, strip.top()),
                                    vec2(w, strip.height()),
                                );
                                let first = i == 0;
                                let last = i + 1 == n_cells;
                                let radius = egui::CornerRadius {
                                    nw: if first { tl as u8 } else { 0 },
                                    sw: if first { bl as u8 } else { 0 },
                                    ne: if last { tr as u8 } else { 0 },
                                    se: if last { br as u8 } else { 0 },
                                };
                                let fill = c.map_or(argb(EMPTY_SLOT), |rgb| srgb(of_hex(rgb)));
                                ui.painter().rect_filled(cell.expand2(vec2(0.25, 0.0)), radius, fill);
                                placed.push((cell, *c));
                            }
                            for (i, (cell, rgb)) in placed.into_iter().enumerate() {
                                let id = ui.scope_id().with(("compact swatch", n, row, i));
                                if let Some(c) = rgb {
                                    ids.push((id, c));
                                    if ui.interact(cell, id, Sense::click()).clicked() {
                                        taken = Some(c);
                                    }
                                }
                            }
                        }
                    }
                    ui.add_space(4.0);
                });
            });
            if let Some(c) = taken {
                take_rgb(&mut pick.hsv, c);
            }
        };
        let render = |ctx: &Context, pick: &mut CompactColours, old: bool, events: Vec<Event>, time| {
            let mut ids = Vec::new();
            let mut out = ctx.clone().run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(300., 300.))),
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ui| {
                    // Actual picker scope; all test-controlled scroll offsets are delivered as real input.
                    ids.clear(); // run_ui may repeat a layout pass.
                    if old {
                        old_picker(pick, ui, &mut ids);
                    } else {
                        pick.palettes(ui, rect, palettes.as_ref());
                    }
                },
            );
            let painted = out
                .shapes
                .iter()
                .filter(|shape| {
                    matches!(&shape.shape, egui::Shape::Rect(r)
                    if (r.rect.width() - 24.5).abs() < 0.001 && (r.rect.height() - 24.0).abs() < 0.001)
                })
                .count();
            // Compare ordered drawable triangles and scissors, not empty
            // primitive batches that can disappear with early culling.
            let mut triangles = Vec::new();
            for primitive in ctx.tessellate(std::mem::take(&mut out.shapes), out.pixels_per_point) {
                let egui::epaint::Primitive::Mesh(mesh) = primitive.primitive else {
                    panic!("unexpected paint callback")
                };
                for indices in mesh.indices.as_chunks::<3>().0 {
                    triangles.push((
                        primitive.clip_rect,
                        mesh.texture_id,
                        [
                            mesh.vertices[indices[0] as usize],
                            mesh.vertices[indices[1] as usize],
                            mesh.vertices[indices[2] as usize],
                        ],
                    ));
                }
            }
            out.textures_delta.clear();
            (painted, triangles, ids, pick.hsv)
        };
        // Establish each native scroll area's prior geometry before the
        // paired visible pass; don't infer any work on a sizing/discard pass.
        for step in 1..=2 {
            let time = f64::from(step) / 60.0;
            render(&legacy_ctx, &mut legacy, true, vec![], time);
            render(&fixed_ctx, &mut fixed, false, vec![], time);
        }
        let mut time = 2.0 / 60.0;
        let mut pair = |events: Vec<Event>| {
            time += 1.0 / 60.0;
            let (old_count, old_mesh, ids, old_hsv) = render(&legacy_ctx, &mut legacy, true, events.clone(), time);
            let (fixed_count, fixed_mesh, _, fixed_hsv) = render(&fixed_ctx, &mut fixed, false, events, time);
            assert_eq!(old_mesh, fixed_mesh, "exact drawable swatch geometry/colour/order");
            assert_eq!(old_hsv.map(f32::to_bits), fixed_hsv.map(f32::to_bits));
            assert_eq!(old_count, 40 * 30);
            assert_eq!(ids.len(), 40 * 28);
            for &(id, _) in &ids {
                let old = legacy_ctx.read_response(id).unwrap();
                let new = fixed_ctx.read_response(id).unwrap();
                assert_eq!(new.rect, old.rect);
                assert_eq!(new.interact_rect, old.interact_rect);
            }
            (fixed_count, ids, fixed_hsv)
        };
        pair(vec![]);
        let (painted, ids, _) = pair(vec![]);
        assert!(painted > 0 && painted < 200, "painted {painted} instead of 1200 swatches");
        let (first, _) = ids[0];
        let (last, last_rgb) = *ids.last().unwrap();
        assert!(!fixed_ctx.read_response(last).unwrap().interact_rect.is_positive());
        // Offscreen Sense::click can still activate from keyboard/accessibility.
        // Do not skip these registrations just to save painting.
        legacy_ctx.memory_mut(|m| m.request_focus(last));
        fixed_ctx.memory_mut(|m| m.request_focus(last));
        let (_, _, keyboard) = pair(vec![Event::Key {
            key: egui::Key::Enter,
            physical_key: Some(egui::Key::Enter),
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }]);
        assert_eq!(to_hex(hsv_to_rgb(keyboard)), last_rgb);
        pair(vec![Event::Key {
            key: egui::Key::Enter,
            physical_key: Some(egui::Key::Enter),
            pressed: false,
            repeat: false,
            modifiers: Modifiers::NONE,
        }]);
        let initial_top = fixed_ctx.read_response(first).unwrap().rect.top();
        pair(vec![
            Event::PointerMoved(pos2(120., 106.)),
            Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: vec2(0., -370.0),
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Wheel,
                modifiers: Modifiers::NONE,
            },
        ]);
        for _ in 0..12 {
            pair(vec![]);
        }
        assert!(fixed_ctx.read_response(first).unwrap().rect.top() < initial_top - 72.0);
        let (tap, rgb) = ids
            .into_iter()
            .find(|(id, _)| {
                let hit = fixed_ctx.read_response(*id).unwrap();
                hit.interact_rect.is_positive()
                    && hit.interact_rect.width() >= 20.0
                    && hit.interact_rect.height() >= 20.0
            })
            .unwrap();
        let at = fixed_ctx.read_response(tap).unwrap().interact_rect.center();
        pair(vec![Event::PointerMoved(at)]);
        pair(vec![Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        }]);
        let (_, _, picked) = pair(vec![Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::NONE,
        }]);
        assert_eq!(to_hex(hsv_to_rgb(picked)), rgb);
        // Explicit alternate tessellation settings must bypass UI culling.
        legacy_ctx.tessellation_options_mut(|o| o.coarse_tessellation_culling = false);
        fixed_ctx.tessellation_options_mut(|o| o.coarse_tessellation_culling = false);
        assert_eq!(pair(vec![]).0, 40 * 30);
        assert_eq!(palettes.default_palette(), 17);
        assert_eq!(std::fs::read(&file).unwrap(), original);
        drop(palettes);
        let _ = std::fs::remove_file(file);
    }

    #[test]
    fn colour_education_native_compact_harmony_margin_is_nondestructive() {
        let ctx = Context::default();
        crate::look::install_fonts(&ctx);
        let file = std::env::temp_dir().join(format!("procraft-compact-reference-{}.json", std::process::id()));
        let palettes = Palettes::open(file.to_string_lossy().into_owned());
        let rgb = 0x31547b;
        let mut c = CompactColours::new(rgb, 0.5);
        c.mode = Mode::Harmony;
        let mut step = 0;
        let mut run = |c: &mut CompactColours, events: Vec<Event>| {
            step += 1;
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(300., 320.))),
                time: Some(f64::from(step) / 60.),
                events,
                ..Default::default()
            };
            let mut out = ctx.clone().run_ui(raw, |ui| {
                c.picker(ui, 10., 10., palettes.as_ref(), HarmonyKind::SplitComplementary, false);
            });
            out.textures_delta.clear();
        };
        run(&mut c, vec![]);
        run(&mut c, vec![]);
        assert!(!c.pickers.reference_lab.open && !c.takes_keys());
        let at = pos2(25., 34.);
        let press = |pressed| {
            vec![
                Event::PointerMoved(at),
                Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE },
            ]
        };
        run(&mut c, press(true));
        run(&mut c, press(false));
        run(&mut c, vec![]);
        assert!(c.pickers.reference_lab.open && c.takes_keys());
        assert_eq!(c.rgb(), rgb);
        run(&mut c, press(true));
        run(&mut c, press(false));
        run(&mut c, vec![]);
        assert!(!c.pickers.reference_lab.open && !c.takes_keys());
        assert_eq!(c.rgb(), rgb);
    }
}
