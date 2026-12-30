//! The colour panel, as the Android app's (ui/ColorPanel.kt): the current and second colours, a
//! picker per mode (Disc: a hue ring round a saturation/brightness disc; Classic: a
//! saturation/brightness square and three sliders; Harmony: a hue/saturation wheel with the
//! colour's companions; Value: number sliders and the hex code), the history, the default
//! palette's swatches and the mode tabs.

use menrva_core::tr;

use crate::scroll::{ScrollArea, ScrollOffset};
use egui::{Align2, Color32, Pos2, Rect, Sense, TextureHandle, TextureOptions, Ui, UiBuilder, pos2, vec2};
use std::sync::Arc;
use std::time::{Duration, Instant};

use menrva_core::{
    CanvasSession, ColourHistory, ColourModel, ColourPlace, HueControl, KeptColours, Palettes, Plugins, SLIDER_HUES,
    colours_in_p3, harmony_wheel, hue_at, hue_position, oklab_of, oklab_slid, oklab_to_rgb, oklab_tracks, p3_hsv_of,
    p3_hsv_to_rgb,
};

use crate::colour_drop::{ColourDrop, Touch};
use crate::icons;
use crate::look::{Look, Shade, Themed, Weight, argb, pc, text};
use crate::panel::{self, PANEL_TITLE};

mod floating;
pub(crate) mod munsell_picker;
pub(crate) mod reference_lab;

const PANEL_WIDTH: f32 = 376.0;
/// How far the grabber is dragged before the panel floats, points.
const UNDOCK_DRAG: f32 = 30.0;
const HEADER_HEIGHT: f32 = 64.0;
const RING_OUTER: f32 = 182.0;
const RING_INNER: f32 = 124.0;
const DISC_RADIUS: f32 = 105.0;
const PICKER: f32 = 364.0;
pub(crate) const SWATCH_EDGE: Themed = Themed(0xFF5A5A5A, 0xFFC0C0C0);
const MODEL_BUTTON: Themed = Themed(0xFF3A3A3A, 0xFFDCDCDC);
const GRABBER: Themed = Themed(0x7AC6C6C6, 0xFFB0B0B0);
const SET_CELL: Themed = Themed(0x2E5B5B5B, 0xFFD7D7D7);
const CLEAR_TEXT: Themed = Themed(0xFFB5B5B5, 0xFF4A4A4A);
const EMPTY_SWATCH: Themed = Themed(0xFF2A2A2A, 0xFFD9D9D9);
pub(crate) const EMPTY_SLOT: Themed = Themed(0xFF555555, 0xFFC8C8C8);
/// The history's strip: its last colours, as many as it keeps.
const HISTORY_SHOWN: usize = 10;
/// Classic's square, Harmony's wheel (its radius), and their rows.
const SQUARE: f32 = 344.0;
const HARMONY_RADIUS: f32 = 149.0;
const SLIDER_ROW: f32 = 36.0;
/// Value's groups of sliders and its hex row.
const VALUE_GROUP: Themed = Themed(0xFF434343, 0xFFD5D5D5);
const VALUE_GROUP_HEIGHT: f32 = 167.0;
const HEX_ROW: Themed = Themed(0xFF414141, 0xFFD8D8D8);
const HEX_FIELD: Themed = Themed(0xFF4B4B4B, 0xFFCFCFCF);
/// The hex keypad beside the panel.
const HEX_PAD: (f32, f32) = (259.0, 340.0);
const HEX_PAD_FILL: u32 = 0xFF616161;
const HEX_PAD_EDGE: u32 = 0xFF262626;
const HEX_KEY_FILL: u32 = 0xFF6C6C6C;
const HEX_KEY_HELD: u32 = 0xFF8A8A8A;
const HEX_KEY_INK: u32 = 0xFFEEEEEE;
const HEX_BACK_INK: u32 = 0xFFBABABA;
/// Palettes: the Compact/Cards switch, then the list of palettes, each a card.
const PALETTE_LIST: f32 = 577.0;
/// Windows shorter than this get the short panel: the history or the palette (as its "•••" menu
/// says), not both, and the pickers tighter (see [`Shape`]).
const SHORT_SCREEN: f32 = 900.0;
/// Short, the classic square takes the height left over: the window less the bar and arrow (56),
/// the header (64), the sliders (108), the palette (142), the tabs (70) and a 25 margin.
const SHORT_CLASSIC_REST: f32 = 465.0;
/// The palettes' list takes the height left over, up to its measured height: the screen less the
/// bar and arrow (56), the header (64), the Compact and Cards switch (44), the tabs (70) and a 25
/// margin.
const PALETTES_REST: f32 = 259.0;
/// What the panel leaves under it, as the short classic panel does: its picker scrolls in a window
/// too short for that.
const PANEL_MARGIN: f32 = 17.0;
/// The short panel's menu: its width, edge and corners.
const SHORT_MENU_WIDTH: f32 = 252.0;
const SHORT_MENU_EDGE: u32 = 0x24FFFFFF;
const SHORT_MENU_CORNER: f32 = 17.0;

/// The pickers' sizes, full or short: Classic's square's height, Harmony's wheel (its radius, the
/// space above it and under it), Value's groups (their height, the gap between rows and above the
/// first), and the palettes' list.
#[derive(Clone, Copy, Debug)]
struct Shape {
    square: f32,
    harmony_radius: f32,
    harmony_top: f32,
    harmony_gap: f32,
    value_group: f32,
    value_gap: f32,
    value_top: f32,
    palette_list: f32,
}

impl Shape {
    fn of(short: bool, screen_height: f32) -> Shape {
        if short {
            Shape {
                square: (screen_height - SHORT_CLASSIC_REST).clamp(150.0, SQUARE),
                harmony_radius: HARMONY_RADIUS - 1.0,
                harmony_top: 4.0,
                harmony_gap: 10.0,
                // the rows 51 apart instead of 53
                value_group: 151.0,
                value_gap: 7.0,
                value_top: 3.0,
                palette_list: (screen_height - PALETTES_REST).clamp(120.0, 458.0),
            }
        } else {
            Shape {
                square: SQUARE,
                harmony_radius: HARMONY_RADIUS,
                harmony_top: 10.0,
                harmony_gap: 31.0,
                value_group: VALUE_GROUP_HEIGHT,
                value_gap: 9.0,
                value_top: 9.0,
                palette_list: PALETTE_LIST,
            }
        }
    }
}
pub(super) const PALETTE_TILE: f32 = 120.0;

#[cfg(test)]
std::thread_local! {
    // Named projection input slots, copied filled entries, Compact fixed rows.
    static PALETTE_CARD_WORK: std::cell::Cell<[usize; 3]> = const { std::cell::Cell::new([0; 3]) };
}
/// A swatch held this long is taken out of its palette.
const SWATCH_HOLD: std::time::Duration = std::time::Duration::from_millis(400);

/// A grid of nine squares (Create new palette), as the Android app draws it.
const MENU_GRID: icons::Icon = icons::Icon {
    name: "menu-grid",
    width: 40.0,
    height: 40.0,
    parts: &[
        icons::Part {
            d: "M12.3 11.5h3.4a0.8 0.8 0 0 1 0.8 0.8v3.4a0.8 0.8 0 0 1-0.8 0.8h-3.4a0.8 0.8 0 0 1-0.8-0.8v-3.4a0.8 0.8 0 0 1 0.8-0.8z",
            stroke: 0.0,
            fill: true,
            even_odd: false,
        },
        icons::Part {
            d: "M18.5 11.5h3.4a0.8 0.8 0 0 1 0.8 0.8v3.4a0.8 0.8 0 0 1-0.8 0.8h-3.4a0.8 0.8 0 0 1-0.8-0.8v-3.4a0.8 0.8 0 0 1 0.8-0.8z",
            stroke: 0.0,
            fill: true,
            even_odd: false,
        },
        icons::Part {
            d: "M24.7 11.5h3.4a0.8 0.8 0 0 1 0.8 0.8v3.4a0.8 0.8 0 0 1-0.8 0.8h-3.4a0.8 0.8 0 0 1-0.8-0.8v-3.4a0.8 0.8 0 0 1 0.8-0.8z",
            stroke: 0.0,
            fill: true,
            even_odd: false,
        },
        icons::Part {
            d: "M12.3 17.7h3.4a0.8 0.8 0 0 1 0.8 0.8v3.4a0.8 0.8 0 0 1-0.8 0.8h-3.4a0.8 0.8 0 0 1-0.8-0.8v-3.4a0.8 0.8 0 0 1 0.8-0.8z",
            stroke: 0.0,
            fill: true,
            even_odd: false,
        },
        icons::Part {
            d: "M18.5 17.7h3.4a0.8 0.8 0 0 1 0.8 0.8v3.4a0.8 0.8 0 0 1-0.8 0.8h-3.4a0.8 0.8 0 0 1-0.8-0.8v-3.4a0.8 0.8 0 0 1 0.8-0.8z",
            stroke: 0.0,
            fill: true,
            even_odd: false,
        },
        icons::Part {
            d: "M24.7 17.7h3.4a0.8 0.8 0 0 1 0.8 0.8v3.4a0.8 0.8 0 0 1-0.8 0.8h-3.4a0.8 0.8 0 0 1-0.8-0.8v-3.4a0.8 0.8 0 0 1 0.8-0.8z",
            stroke: 0.0,
            fill: true,
            even_odd: false,
        },
        icons::Part {
            d: "M12.3 23.9h3.4a0.8 0.8 0 0 1 0.8 0.8v3.4a0.8 0.8 0 0 1-0.8 0.8h-3.4a0.8 0.8 0 0 1-0.8-0.8v-3.4a0.8 0.8 0 0 1 0.8-0.8z",
            stroke: 0.0,
            fill: true,
            even_odd: false,
        },
        icons::Part {
            d: "M18.5 23.9h3.4a0.8 0.8 0 0 1 0.8 0.8v3.4a0.8 0.8 0 0 1-0.8 0.8h-3.4a0.8 0.8 0 0 1-0.8-0.8v-3.4a0.8 0.8 0 0 1 0.8-0.8z",
            stroke: 0.0,
            fill: true,
            even_odd: false,
        },
        icons::Part {
            d: "M24.7 23.9h3.4a0.8 0.8 0 0 1 0.8 0.8v3.4a0.8 0.8 0 0 1-0.8 0.8h-3.4a0.8 0.8 0 0 1-0.8-0.8v-3.4a0.8 0.8 0 0 1 0.8-0.8z",
            stroke: 0.0,
            fill: true,
            even_odd: false,
        },
    ],
};

/// The panel's modes, as its tabs list them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Disc,
    Classic,
    Harmony,
    Value,
    Palettes,
    Munsell,
}

/// Which colours go with the colour in Harmony: the hues turned from it (degrees).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HarmonyKind {
    #[default]
    Complementary,
    SplitComplementary,
    Analogous,
    Triadic,
    Tetradic,
}

impl HarmonyKind {
    const ALL: [HarmonyKind; 5] = [
        HarmonyKind::Complementary,
        HarmonyKind::SplitComplementary,
        HarmonyKind::Analogous,
        HarmonyKind::Triadic,
        HarmonyKind::Tetradic,
    ];

    fn label(self) -> &'static str {
        match self {
            HarmonyKind::Complementary => tr("Complementary"),
            HarmonyKind::SplitComplementary => tr("Split Complementary"),
            HarmonyKind::Analogous => tr("Analogous"),
            HarmonyKind::Triadic => tr("Triadic"),
            HarmonyKind::Tetradic => tr("Tetradic"),
        }
    }

    fn turns(self) -> &'static [f32] {
        match self {
            HarmonyKind::Complementary => &[180.0],
            HarmonyKind::SplitComplementary => &[150.0, 210.0],
            HarmonyKind::Analogous => &[30.0, -30.0],
            HarmonyKind::Triadic => &[120.0, 240.0],
            HarmonyKind::Tetradic => &[90.0, 180.0, 270.0],
        }
    }
}

/// The colours the panel shows and changes.
pub struct Colours {
    /// The colour painted with, as hue, saturation and brightness of its sRGB values (0..1).
    pub hsv: [f32; 3],
    /// The colour not in use: masks' (black at first) while a layer of another kind is current,
    /// the brush colour while a mask is.
    other: [f32; 3],
    /// Whether a mask is current, the colour then the one masks paint with.
    on_mask: bool,
    /// The second colour (secondary colour dynamics), sRGB.
    pub secondary: [f32; 3],
    /// The colours painted with lately, kept by the shared core (each canvas adds to it).
    pub history: Arc<ColourHistory>,
    /// The brush colour, the masks' and the second colour as last left, kept by the shared core in
    /// their file as they change (see [`Colours::keep`]).
    kept: Arc<KeptColours>,
    /// The palettes, kept by the shared core (the default one shows here).
    pub palettes: Arc<Palettes>,
    pickers: Pickers,
    munsell: munsell_picker::MunsellPicker,
    /// The inactive brush/mask owner follows the other HSV, never the same RGB.
    other_munsell: munsell_picker::MunsellPicker,
    munsell_target: Option<menrva_core::NativeAtlasTarget>,
    munsell_target_turn: u64,
    /// The mode shown.
    pub mode: Mode,
    pub harmony: HarmonyKind,
    harmony_menu: crate::menu::Menu,
    /// The hex keypad is open: the digits typed on it since.
    hex: Option<String>,
    /// Palettes: shown as cards of named tiles (else compact grids); one renamed in place (which,
    /// the name typed, focused yet); the menu of one (which, and where its button is); the plus's
    /// menu; a swatch held (which palette and slot, since when, whether the hold has acted).
    palette_cards: bool,
    renaming_palette: Option<(u32, String, bool, String)>,
    palette_note: Option<PaletteNoteEditor>,
    palette_menu: crate::menu::Menu,
    palette_menu_for: Option<(u32, Rect)>,
    new_palette_menu: crate::menu::Menu,
    new_palette_button: Rect,
    swatch_press: Option<(u32, usize, std::time::Instant, bool)>,
    /// The menu of a swatch held (which palette and slot, and where the swatch is).
    swatch_menu: crate::menu::Menu,
    swatch_menu_for: Option<(u32, u32, Rect)>,
    /// The short panel's "•••" (where it is) and its menu.
    short_dots: Rect,
    /// How far the picker is scrolled, in a window too short for all of it.
    scrolled: ScrollOffset,
    short_menu: crate::menu::Menu,
    /// Plugins' menus at Classic's corner: their choices (none: no button), the button there and
    /// its menu, and a choice picked from it, for the app to make and keep.
    classic_choices: Vec<menrva_core::PluginChoice>,
    classic_button: Rect,
    classic_menu: crate::menu::Menu,
    pub classic_chosen: Option<String>,
    /// Floating: where the window is (its top-left), where the pointer holds its grabber while
    /// it moves, and whether its Value shows red, green and blue.
    pub floating: Option<Pos2>,
    floating_grab: Option<egui::Vec2>,
    floating_rgb: bool,
    /// How big the floating window shows next to the rest of the interface, and whether it shows
    /// Classic's picker alone, as plugins say; and how it is drawn onto the window (for what opens
    /// from it).
    floating_scale: f32,
    floating_picker_only: bool,
    floating_transform: egui::emath::TSTransform,
    /// The floating panels' layout, while a plugin lays them out: the window goes where it has it,
    /// snapping, folding and kept; and whether it changed something to keep.
    pub layout: Option<std::sync::Arc<menrva_core::PanelLayout>>,
    pub layout_changed: bool,
    /// The colour model's button left of the swatches, its menu, and a model chosen there (for
    /// the preferences to keep).
    model_button: Rect,
    model_menu: crate::menu::Menu,
    pub model_chosen: Option<ColourModel>,
    /// Where the colour stands in the model as last set or worked out: kept while that is the
    /// colour, so a grey or black keeps its hue and saturation.
    place: ColourPlace,
    /// The panel picks the background's colour (the Layers panel's Background color row tapped):
    /// titled so, with a tick that closes it, and its colour sent to no brush (the interface takes
    /// it to the background); and the tick tapped.
    pub background: bool,
    pub background_done: bool,
    /// A plugin has the sliders step one unit at a click on either end, and the swatch show the
    /// colour as the panel opened (`before`, while it is open) beside the colour now (interface 12).
    pub steps: bool,
    pub before_shown: bool,
    before: Option<u32>,
}

impl Default for Colours {
    fn default() -> Colours {
        // kept from one run to the next (a test's colours leave the file be)
        let kept = if cfg!(test) {
            KeptColours::new()
        } else {
            KeptColours::open(crate::files::app_dir().join("colour").to_string_lossy().into_owned())
        };
        let three = |c: Vec<f32>| <[f32; 3]>::try_from(c).ok();
        Colours {
            // as last left, else the blue a first start has (as Android's)
            hsv: three(kept.brush()).unwrap_or(menrva_core::FIRST_BRUSH_COLOUR),
            other: three(kept.mask()).unwrap_or(menrva_core::FIRST_MASK_COLOUR),
            // as last left, else white (a first start's)
            secondary: three(kept.second()).unwrap_or(menrva_core::FIRST_SECOND_COLOUR),
            kept,
            on_mask: false,
            // kept from one run to the next, as the palettes are (a test's strokes leave the
            // file be)
            history: if cfg!(test) {
                ColourHistory::new()
            } else {
                ColourHistory::open(crate::files::app_dir().join("colour-history.json").to_string_lossy().into_owned())
            },
            palettes: Palettes::open(crate::files::app_dir().join("palettes.json").to_string_lossy().into_owned()),
            pickers: Pickers::default(),
            munsell: munsell_picker::MunsellPicker::default(),
            other_munsell: munsell_picker::MunsellPicker::default(),
            munsell_target: None,
            munsell_target_turn: 0,
            steps: false,
            before_shown: false,
            before: None,
            mode: Mode::default(),
            harmony: HarmonyKind::default(),
            harmony_menu: crate::menu::Menu::default(),
            hex: None,
            palette_cards: false,
            renaming_palette: None,
            palette_note: None,
            palette_menu: crate::menu::Menu::default(),
            palette_menu_for: None,
            new_palette_menu: crate::menu::Menu::default(),
            swatch_menu: crate::menu::Menu::default(),
            swatch_menu_for: None,
            new_palette_button: Rect::NOTHING,
            swatch_press: None,
            short_dots: Rect::NOTHING,
            scrolled: ScrollOffset::default(),
            short_menu: crate::menu::Menu::default(),
            classic_choices: Vec::new(),
            classic_button: Rect::NOTHING,
            classic_menu: crate::menu::Menu::default(),
            classic_chosen: None,
            floating: None,
            floating_grab: None,
            floating_rgb: false,
            floating_scale: 1.0,
            floating_picker_only: false,
            floating_transform: egui::emath::TSTransform::IDENTITY,
            layout: None,
            layout_changed: false,
            model_button: Rect::NOTHING,
            model_menu: crate::menu::Menu::default(),
            model_chosen: None,
            place: ColourPlace::default(),
            background: false,
            background_done: false,
        }
    }
}

struct PaletteNoteEditor {
    draft: menrva_core::PaletteNoteDraft,
    text: String,
    failed: bool,
}

impl Colours {
    /// The colour model the disc, Classic and the Value sliders work in.
    pub fn model(&self) -> ColourModel {
        self.pickers.model
    }

    pub fn set_model(&mut self, model: ColourModel) {
        self.pickers.model = model;
    }

    /// The colour in the colour model: as last set while it is still the colour, else worked
    /// out afresh (a grey keeping the hue it had).
    fn model_coords(&self) -> [f32; 3] {
        self.place.coords_of(self.model(), self.hsv, to_hex(self.rgb()))
    }

    /// The colour set to `coords` in the colour model.
    fn set_model_coords(&mut self, coords: [f32; 3]) {
        let model = self.model();
        self.hsv = model.to_hsv(coords, self.hsv[0]);
        if model != ColourModel::Hsb {
            self.place.keep_coords(model, coords, to_hex(self.rgb()));
        }
    }

    /// The disc picker in `rect`, in the colour model; whether it changed the colour.
    pub(crate) fn model_disc(&mut self, ui: &Ui, rect: Rect) -> bool {
        let mut coords = self.model_coords();
        let changed = self.pickers.disc(ui, &mut coords, rect);
        if changed {
            self.set_model_coords(coords);
        }
        changed
    }

    /// Whether Classic's picker (a picker plugin's) has the hue on a ring of its own, in place of
    /// the hue slider.
    pub(crate) fn hue_ringed(&self) -> bool {
        self.pickers.ringed(self.hsv[0])
    }

    /// Whether Classic shows a plugin's triangle in place of its square.
    pub fn set_triangle(&mut self, on: bool) {
        self.pickers.triangle = on;
    }

    /// The picker plugin on, if any, and the session its picture is drawn with: Classic's square is
    /// its.
    pub fn set_picker(&mut self, picker: Option<(Arc<Plugins>, Arc<CanvasSession>)>) {
        self.pickers.picker = picker;
    }

    /// The choices plugins' menus offer at Classic's corner (none: no button there).
    pub fn set_classic_menu(&mut self, choices: Vec<menrva_core::PluginChoice>) {
        self.classic_choices = choices;
    }

    /// How big the floating window shows next to the rest of the interface (1: as the rest), and
    /// whether it shows Classic's picker alone, as the plugins on say.
    pub fn set_floating_look(&mut self, plugins: &Plugins) {
        self.floating_scale = plugins.interface_part_scale(menrva_core::InterfacePart::Floating);
        self.floating_picker_only = plugins.floating_picker_only();
    }

    /// Classic's square in `rect`, in the colour model; whether it changed the colour.
    pub(crate) fn model_square(&mut self, ui: &Ui, rect: Rect) -> bool {
        let mut coords = self.model_coords();
        let changed = self.pickers.square(ui, &mut coords, rect);
        if changed {
            self.set_model_coords(coords);
        }
        changed
    }

    /// Classic's slider for channel `channel` (0 the hue) in `rect`, in the colour model; whether
    /// it changed the colour.
    pub(crate) fn model_slider(&mut self, ui: &Ui, rect: Rect, id: &str, channel: usize) -> bool {
        let model = self.model();
        let coords = self.model_coords();
        let tracks = classic_tracks(model, coords);
        let Some((place, colours)) = tracks.get(channel) else { return false };
        let step = if channel == 0 { SliderStep::Hue(coords[0]) } else { SliderStep::Linear(0.01) };
        let Some(to) = slider_row_stepped(ui, rect, id, *place, colours, self.steps.then_some(step)) else {
            return false;
        };
        let slid = model.slid(coords, channel, to);
        let changed = slid != coords;
        if changed {
            self.set_model_coords(slid);
        }
        changed
    }

    /// How much room HSY′'s sliders take under the disc (none for another model).
    fn luma_sliders_height(&self) -> f32 {
        if self.model() == ColourModel::Hsy { SLIDER_ROW * 2.0 + 4.0 } else { 0.0 }
    }

    /// HSY′'s saturation and luma sliders, from `top` across `body`; whether they changed the
    /// colour.
    fn luma_sliders(&mut self, ui: &Ui, body: Rect, top: f32) -> bool {
        let model = ColourModel::Hsy;
        let coords = self.model_coords();
        let mut changed = None;
        for (i, letter) in [(1usize, "S"), (2, "Y\u{2032}")] {
            let row = Rect::from_min_size(
                pos2(body.left() + 8.0, top + SLIDER_ROW * (i - 1) as f32),
                vec2(body.width() - 16.0, SLIDER_ROW),
            );
            let ink = argb(PANEL_TITLE);
            text(
                ui.painter(),
                pos2(row.left() + 13.0, row.center().y),
                Align2::LEFT_CENTER,
                letter,
                15.0,
                Weight::Regular,
                ink,
            );
            let value = coords.get(i).copied().unwrap_or(0.0);
            let shown = format!("{}%", (value * 100.0).round() as i32);
            text(
                ui.painter(),
                pos2(row.right() - 10.0, row.center().y),
                Align2::RIGHT_CENTER,
                &shown,
                15.0,
                Weight::Regular,
                ink,
            );
            let gradient: Vec<Color32> = model.along(coords, i, 12).into_iter().map(|c| srgb(of_hex(c))).collect();
            let track = Rect::from_min_max(pos2(row.left() + 40.0, row.top()), pos2(row.right() - 56.0, row.bottom()));
            if let Some(to) = slider_row(ui, track, ("luma slider", i), value, &gradient) {
                changed = Some((i, to));
            }
        }
        let Some((i, to)) = changed else { return false };
        let mut c = coords;
        if let Some(slot) = c.get_mut(i) {
            *slot = to;
        }
        self.set_model_coords(c);
        true
    }

    /// The colour model's button: its name in a small box, a tap on which opens its menu.
    fn model_button(&mut self, ui: &Ui, rect: Rect) {
        self.model_button = rect;
        ui.painter().rect_filled(rect, 6, argb(MODEL_BUTTON));
        let ink = argb(PANEL_TITLE);
        text(
            ui.painter(),
            pos2(rect.left() + 8.0, rect.center().y),
            Align2::LEFT_CENTER,
            self.model().label(),
            13.0,
            Weight::Regular,
            ink,
        );
        // a small downward chevron, as a menu's button has
        let c = pos2(rect.right() - 9.0, rect.center().y);
        let stroke = egui::Stroke::new(1.4, ink);
        ui.painter().line_segment([c + vec2(-3.5, -1.8), c + vec2(0.0, 1.8)], stroke);
        ui.painter().line_segment([c + vec2(0.0, 1.8), c + vec2(3.5, -1.8)], stroke);
        if ui.interact(rect, ui.scope_id().with("colour model"), Sense::click()).clicked() {
            self.model_menu.open();
        }
    }

    /// The colour models as a menu under their button, the one in use ticked.
    fn model_menu(&mut self, ctx: &egui::Context, look: &mut Look, backdrops: &mut Vec<f32>) {
        let width = 160.0;
        let rect = Rect::from_min_size(
            pos2(self.model_button.right() - width, self.model_button.bottom() + 6.0),
            vec2(width, 9.0 * 2.0 + 38.0 * ColourModel::ALL.len() as f32),
        );
        let names = ColourModel::ALL.map(|model| model.label());
        let current = ColourModel::ALL.iter().position(|model| *model == self.model()).unwrap_or(names.len());
        let how = crate::menu::Names { corner: 18.0, inset: 18.0, size: 16.0 };
        let from = self.model_button.center_bottom();
        let picked = self.model_menu.pick(ctx, look, backdrops, "colour models", rect, from, &names, current, how);
        let chosen = picked.and_then(|i| ColourModel::ALL.get(i).copied());
        if let Some(model) = chosen {
            self.set_model(model);
            self.model_chosen = Some(model);
            self.model_menu.close();
        }
    }

    /// The colour painted with, sRGB.
    pub fn rgb(&self) -> [f32; 3] {
        hsv_to_rgb(self.hsv)
    }

    pub fn set_rgb(&mut self, session: &CanvasSession, rgb: u32) {
        take_rgb(&mut self.hsv, rgb);
        self.send(session);
    }

    /// The colour and the previous one trade places (the colour button held, or the quick menu's
    /// Previous colour), so another hold comes back; false if there is none to go to.
    pub fn previous(&mut self, session: &CanvasSession) -> bool {
        let Some(before) = self.history.swap_previous(to_hex(self.rgb()), self.on_mask) else { return false };
        self.set_rgb(session, before);
        true
    }

    /// The eyedropper picked `rgb`: the colour it replaces is the previous colour.
    pub fn picked(&mut self, session: &CanvasSession, rgb: u32) {
        let before = to_hex(self.rgb());
        self.set_rgb(session, rgb);
        self.history.chose(before, to_hex(self.rgb()), self.on_mask);
    }

    /// The Layers background popover owns its own staged atlas. Swap that
    /// state alongside its HSV for the duration of the shared picker draw.
    /// A simultaneous floating brush picker keeps its separate candidate.
    pub(crate) fn swap_munsell(&mut self, other: &mut munsell_picker::MunsellPicker) {
        std::mem::swap(&mut self.munsell, other);
    }
    /// A staged atlas is not a persistent second color. Leaving the
    /// ordinary picker clears both brush/mask owners. The separately
    /// swapped Layers background owner clears only its own state.
    fn reset_munsell_panel(&mut self) {
        self.munsell.reset();
        if !self.background {
            self.other_munsell.reset();
        }
    }

    /// All three roles observe one actual artwork/profile generation.
    /// Inactive roles are invalidated only when next drawn (including a
    /// separately swapped background); the other HSV and palettes stay put.
    pub(crate) fn follow_munsell_target(&mut self, session: &CanvasSession) {
        let target = session.native_atlas_target();
        if self.munsell_target.as_ref() != Some(&target) {
            self.munsell_target = Some(target);
            self.munsell_target_turn = self.munsell_target_turn.wrapping_add(1);
        }
    }

    /// The real docked and floating atlas use separate widget IDs for
    /// brush, mask and Layers background, as well as separate staged
    /// state. Equal RGB must not transfer keyboard focus, scroll or
    /// other native widget memory to the different color owner.
    fn show_munsell_owned(&mut self, ui: &mut Ui, area: Rect, session: &CanvasSession) -> Option<u32> {
        self.follow_munsell_target(session);
        let turn = self.munsell_target_turn;
        self.munsell.follow_target_turn(turn);
        let owner = if self.background {
            2u8
        } else if self.on_mask {
            1u8
        } else {
            0u8
        };
        let current = to_hex(self.rgb());
        let clip = ui.clip_rect();
        let mut owned = ui.new_child(UiBuilder::new().id_salt(("munsell owner", owner, turn)).max_rect(area)); // i18n: literal — stable widget identity.
        owned.set_clip_rect(clip);
        // A mask's scalar code has no document RGB/press interpretation.
        // Background and brush retain independent stage and study owners.
        let target = if self.on_mask && !self.background { None } else { self.munsell_target.as_ref() };
        self.munsell.show_with_target(&mut owned, area, current, self.palettes.as_ref(), target)
    }
    pub(crate) fn swap_reference_lab(&mut self, other: &mut reference_lab::ReferenceLab) {
        std::mem::swap(&mut self.pickers.reference_lab, other);
    }
    /// Layers has a real docked picker even if a plugin-only floating
    /// brush picker intentionally does not display the selected mode.
    pub(crate) fn takes_background_keys(&self) -> bool {
        self.mode == Mode::Munsell || self.mode == Mode::Value && self.hex.is_some()
    }

    /// Whether the colour panel shows (docked, `docked`, or floating), told each frame: closed on
    /// another colour than it opened on, that one is the previous colour.
    pub fn panel_shown(&mut self, docked: bool) {
        let shown = docked || self.floating.is_some();
        self.history.panel_shown(shown, to_hex(self.rgb()), self.on_mask);
        // The atlas is a staged candidate, never a persistent second color.
        // While the Layers background picker is active it owns this panel too.
        if !shown && !self.background {
            self.reset_munsell_panel();
        }
        // the colour as it opened, while it is open
        self.before = if shown { self.before.or(Some(to_hex(self.rgb()))) } else { None };
    }

    /// The current and second colours trade places.
    pub fn swap(&mut self, session: &CanvasSession) {
        let was = self.rgb();
        let [h, s, v] = rgb_to_hsv(self.secondary);
        self.hsv = [if s > 0.0 { h } else { self.hsv[0] }, s, v];
        self.secondary = was;
        self.send(session);
    }

    /// A mask became current, or stopped being: the colour trades places with the other kind's,
    /// as masks paint with a colour of their own.
    pub fn follow_mask(&mut self, session: &CanvasSession, on_mask: bool) {
        if on_mask == self.on_mask {
            return;
        }
        self.on_mask = on_mask;
        std::mem::swap(&mut self.hsv, &mut self.other);
        std::mem::swap(&mut self.munsell, &mut self.other_munsell);
        self.send(session);
    }

    /// A Pigment Lab preview must not select a mask or a background color.
    pub(crate) fn accepts_pigment_preview(&self) -> bool {
        !self.on_mask && !self.background
    }

    /// The brush colour and masks', whichever is in use.
    pub fn brush_and_mask(&self) -> ([f32; 3], [f32; 3]) {
        if self.on_mask { (self.other, self.hsv) } else { (self.hsv, self.other) }
    }

    /// The brush colour, the masks' and the second colour kept for the next start, told every
    /// frame: the core writes them as they change (soon, off this thread), so a run ended any way
    /// at all keeps them.
    pub fn keep(&self) {
        let (brush, mask) = self.brush_and_mask();
        self.kept.keep(brush.to_vec(), mask.to_vec());
        self.kept.keep_second(self.secondary.to_vec());
    }

    pub fn send(&self, session: &CanvasSession) {
        // picking the background's colour, the brush keeps its own
        if self.background {
            return;
        }
        let [r, g, b] = self.rgb();
        session.set_color(r, g, b);
        let [r, g, b] = self.secondary;
        session.set_secondary_color(r, g, b);
    }

    /// Shows the panel hanging from `button`; returns where it is (points). In a short window it
    /// shows the history or the palette, as `history_shown` says (its menu sets it).
    #[allow(clippy::too_many_arguments)]
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        look: &mut Look,
        session: &CanvasSession,
        drop: &mut ColourDrop,
        button: Rect,
        history_shown: &mut bool,
        backdrops: &mut Vec<f32>,
    ) -> Rect {
        let screen = panel::screen(ctx);
        let (left, arrow_x) = panel::place(ctx, PANEL_WIDTH, button.center().x);
        let top = screen.top() + pc::BAR_HEIGHT;
        // the header (with Harmony's kind under its title), the picker, the history (44 and 36),
        // the palette (44 and three rows of 36) and the tabs (70); short, the history or the
        // palette (34 and its rows) and the pickers tighter
        let short = screen.height() < SHORT_SCREEN;
        let shape = Shape::of(short, screen.height());
        let has_palette = (self.palettes.default_palette() as usize) < self.palettes.palette_count();
        let history = *history_shown || !has_palette;
        let header = match self.mode {
            Mode::Harmony => HEADER_HEIGHT + 14.0,
            // short, the disc reaches up into the header's last 7
            Mode::Disc if short => HEADER_HEIGHT - 7.0,
            _ => HEADER_HEIGHT,
        };
        let picker_height = match self.mode {
            Mode::Disc if short => PICKER + 3.0 + self.luma_sliders_height(),
            Mode::Disc => 8.0 + PICKER + 17.0 + self.luma_sliders_height(),
            Mode::Palettes => 8.0 + PICKER + 17.0,
            Mode::Classic => shape.square + SLIDER_ROW * 3.0,
            Mode::Harmony => shape.harmony_top + shape.harmony_radius * 2.0 + shape.harmony_gap + SLIDER_ROW,
            Mode::Value => shape.value_group * 2.0 + 6.0 + 6.0 + 44.0 + if short { 2.0 } else { 0.0 },
            Mode::Munsell => (screen.height() - pc::BAR_HEIGHT - PANEL_MARGIN - panel::ARROW_HEIGHT - header - 70.0)
                .clamp(munsell_picker::COMPACT_BODY + 4.0, munsell_picker::DOCKED_BODY),
        };
        let bottom = match (short, history) {
            (false, _) => 80.0 + 44.0 + 108.0,
            (true, true) => 44.0 + 36.0,
            (true, false) => 34.0 + 108.0,
        };
        let whole = if self.mode == Mode::Palettes {
            panel::ARROW_HEIGHT + HEADER_HEIGHT + 36.0 + 8.0 + shape.palette_list + 70.0
        } else if self.mode == Mode::Munsell {
            // The discrete chart gets the picker viewport; history/palettes
            // remain on their existing tabs, not in the chart's own scroll.
            panel::ARROW_HEIGHT + header + picker_height + 70.0
        } else {
            panel::ARROW_HEIGHT + header + picker_height + bottom + 8.0 + 70.0
        };
        let height = whole.min(screen.height() - pc::BAR_HEIGHT - PANEL_MARGIN);
        let overflow = whole - height;
        if overflow <= 0.0 {
            self.scrolled = ScrollOffset::default();
        }
        let mut hex_row = Rect::NOTHING;
        let rect = Rect::from_min_size(pos2(left, top), vec2(PANEL_WIDTH, height));
        let rect = panel::hung_rect(ctx, rect, whole, PANEL_MARGIN);
        panel::area(ctx, egui::Id::unique("colour panel"), rect).show(ctx, |ui| {
            ui.allocate_rect(rect, Sense::click());
            panel::frame(ui, look, "colour frame", rect, arrow_x, backdrops);
            let body = panel::body_in(ui.ctx(), rect);
            if self.background {
                // titled so on every page, with a tick 12 in from the right that closes it
                panel::header(ui, look, body, "Background", 20.0, false, false);
                let tick = Rect::from_min_size(pos2(body.right() - 12.0 - 44.0, body.top() + 19.0), vec2(44.0, 44.0));
                ui.painter().circle_filled(tick.center(), 22.0, argb(pc::ACCENT));
                look.icon(ui, &icons::DONE_TICK, tick.center(), 40.0, Color32::WHITE);
                if ui.interact(tick, ui.scope_id().with("background done"), Sense::click()).clicked() {
                    self.background_done = true;
                }
            } else if self.mode == Mode::Palettes {
                panel::header(ui, look, body, tr("Palettes"), 20.0, false, false);
                // the plus: a new palette, from a file or a picture, or the examples back
                let plus = Rect::from_min_size(pos2(body.right() - 17.0 - 40.0, body.top() + 12.0), vec2(40.0, 41.0));
                look.icon(ui, &icons::PLUS_MEDIUM, plus.center(), 41.0, argb(panel::PANEL_GLYPH));
                self.new_palette_button = plus;
                if ui.interact(plus, ui.scope_id().with("new palette"), Sense::click()).clicked() {
                    self.new_palette_menu.open();
                }
            } else {
                panel::header(ui, look, body, tr("Colors"), 20.0, false, false);
            }
            // the current colour (edged) and the second, which swaps with it when tapped
            let swatch = vec2(43.0, 25.0);
            let second = Rect::from_min_size(pos2(body.right() - 20.0 - swatch.x, body.top() + 21.5), swatch);
            let first = second.translate(vec2(-(swatch.x + 7.0), 0.0));
            if self.mode != Mode::Palettes && !self.background {
                // the colour model, for the pages that work in one
                if !matches!(self.mode, Mode::Harmony | Mode::Munsell) {
                    let model = Rect::from_min_size(pos2(first.left() - 8.0 - 70.0, first.top()), vec2(70.0, swatch.y));
                    self.model_button(ui, model);
                }
                match self.before.filter(|_| self.before_shown) {
                    // a plugin's: the colour before (a click goes back to it) beside the colour now
                    Some(before) => {
                        let was = Rect::from_min_max(first.min, pos2(first.center().x, first.max.y));
                        let now = Rect::from_min_max(pos2(first.center().x, first.min.y), first.max);
                        let left = egui::CornerRadius { nw: 6, sw: 6, ne: 0, se: 0 };
                        let right = egui::CornerRadius { nw: 0, sw: 0, ne: 6, se: 6 };
                        ui.painter().rect_filled(was, left, srgb(of_hex(before)));
                        ui.painter().rect_filled(now, right, srgb(self.rgb()));
                        if ui.interact(was, ui.scope_id().with("colour before"), Sense::click()).clicked() {
                            self.set_rgb(session, before);
                        }
                    }
                    None => {
                        ui.painter().rect_filled(first, 6, srgb(self.rgb()));
                    }
                }
                ui.painter().rect_stroke(first, 6, egui::Stroke::new(1.0, argb(SWATCH_EDGE)), egui::StrokeKind::Inside);
                ui.painter().rect_filled(second, 6, srgb(self.secondary));
                if ui.interact(second, ui.scope_id().with("swap"), Sense::click()).clicked() {
                    self.swap(session);
                }
            }
            let grabber = Rect::from_center_size(pos2(body.center().x, body.top() + 6.0), vec2(40.0, 4.0));
            ui.painter().rect_filled(grabber, 2, argb(GRABBER));
            // dragged out by its grabber, the panel floats as a window of its own (not while
            // it picks the background's colour)
            let handle = Rect::from_center_size(pos2(body.center().x, body.top() + 15.0), vec2(150.0, 30.0));
            let held = ui.interact(handle, ui.scope_id().with("undock"), Sense::drag());
            if !self.background
                && held.dragged()
                && let (Some(p), Some(from)) = (held.interact_pointer_pos(), ui.input(|i| i.pointer.press_origin()))
                && let p = panel::to_window(ctx) * p
                && p.distance(from) > UNDOCK_DRAG
            {
                self.float_at(p - floating::GRAB * self.floating_scale);
            }

            let top = body.top() + header;
            if self.mode == Mode::Harmony {
                self.harmony_kind_button(ui, body);
            }
            // on a window too short for it all the picker scrolls, by the wheel or a drag
            // between its controls, the tabs staying
            let clip = ui.clip_rect();
            let top = if overflow > 0.0 {
                let view = Rect::from_min_max(pos2(body.left(), top), pos2(body.right(), body.bottom() - 70.0));
                let grab = ui.interact(view, ui.scope_id().with("scroll"), Sense::drag());
                let now = ui.input(|i| i.time);
                let extent = view.height();
                if grab.dragged_by(egui::PointerButton::Primary) {
                    self.scrolled.drag(-grab.drag_delta().y, overflow, extent);
                } else if grab.drag_stopped_by(egui::PointerButton::Primary) {
                    let speed = panel::in_panel_by(ctx, ui.input(|i| i.pointer.velocity())).y;
                    self.scrolled.release(-speed, overflow, extent, now);
                } else if self.scrolled.advance(now) {
                    ui.request_repaint();
                } else {
                    // at rest in a window grown since: within its new reach
                    self.scrolled.position = self.scrolled.position.clamp(0.0, overflow);
                }
                let wheel = if ui.rect_contains_pointer(view) {
                    ui.input_mut(|i| std::mem::take(&mut i.smooth_scroll_delta.y))
                } else {
                    0.0
                };
                if wheel != 0.0 {
                    self.scrolled.wheel(-wheel, overflow);
                }
                ui.set_clip_rect(clip.intersect(view));
                top - self.scrolled.position
            } else {
                top
            };
            match self.mode {
                Mode::Palettes => self.palettes_view(ui, look, session, body, top, shape.palette_list),
                Mode::Disc => {
                    let at = pos2(body.left() + 6.0, top + if short { 0.0 } else { 8.0 });
                    let picker = Rect::from_min_size(at, vec2(PICKER, PICKER));
                    if self.model_disc(ui, picker) {
                        self.send(session);
                    }
                    // HSY′: its saturation and luma on sliders under the wheel
                    if self.model() == ColourModel::Hsy && self.luma_sliders(ui, body, picker.bottom() + 4.0) {
                        self.send(session);
                    }
                }
                Mode::Classic => self.classic(ui, session, body, top, shape.square),
                Mode::Harmony => self.harmony(ui, session, body, top, shape),
                Mode::Value => hex_row = self.value(ui, session, body, top, shape),
                Mode::Munsell => {
                    let area = Rect::from_min_size(
                        pos2(body.left() + 8.0, top + 2.0),
                        vec2(body.width() - 16.0, picker_height - 4.0),
                    );
                    if let Some(rgb) = self.show_munsell_owned(ui, area, session) {
                        self.set_rgb(session, rgb);
                    }
                }
            }

            if !matches!(self.mode, Mode::Palettes | Mode::Munsell) && short {
                // the history or the palette, as the "•••" beside its title says
                let y = top + picker_height;
                let band = if history { 44.0 } else { 34.0 };
                if history {
                    let at = pos2(body.left() + 21.0, y + 13.0);
                    text(ui.painter(), at, Align2::LEFT_TOP, tr("History"), 14.0, Weight::SemiBold, argb(PANEL_TITLE));
                    self.history_strip(ui, session, body, y + band);
                } else {
                    let at = pos2(body.left() + 21.0, y + 8.0);
                    let name = self.palette_name();
                    text(ui.painter(), at, Align2::LEFT_TOP, &name, 14.0, Weight::SemiBold, argb(PANEL_TITLE));
                    self.palette_rows(ui, session, drop, rect, body, y + band);
                }
                // three dots in a 44 x 34 box 9 in from the right, level with the title
                let dots =
                    Rect::from_min_size(pos2(body.right() - 9.0 - 44.0, y + (band - 34.0) / 2.0), vec2(44.0, 34.0));
                for i in -1..=1 {
                    ui.painter().circle_filled(dots.center() + vec2(i as f32 * 6.5, 0.0), 1.8, argb(PANEL_TITLE));
                }
                self.short_dots = dots;
                if ui.interact(dots, ui.scope_id().with("short menu"), Sense::click()).clicked() {
                    self.short_menu.open();
                }
            } else if !matches!(self.mode, Mode::Palettes | Mode::Munsell) {
                let mut y = top + picker_height;
                // the history: its title, Clear, and the last ten colours
                let ink = argb(PANEL_TITLE);
                text(
                    ui.painter(),
                    pos2(body.left() + 21.0, y + 13.0),
                    Align2::LEFT_TOP,
                    tr("History"),
                    14.0,
                    Weight::SemiBold,
                    ink,
                );
                let clear = Rect::from_min_size(pos2(body.right() - 16.0 - 86.0, y + 11.0), vec2(86.0, 22.5));
                ui.painter().rect_filled(clear, 7, argb(SET_CELL));
                crate::look::text_in(
                    ui.painter(),
                    clear.center(),
                    Align2::CENTER_CENTER,
                    tr("Clear"),
                    13.0,
                    Weight::Regular,
                    argb(CLEAR_TEXT),
                    clear.width() - 8.0,
                );
                if ui.interact(clear, ui.scope_id().with("clear history"), Sense::click()).clicked() {
                    self.history.clear();
                }
                y += 44.0;
                self.history_strip(ui, session, body, y);
                y += 36.0;
                let name = self.palette_name();
                text(
                    ui.painter(),
                    pos2(body.left() + 21.0, y + 13.0),
                    Align2::LEFT_TOP,
                    &name,
                    14.0,
                    Weight::SemiBold,
                    ink,
                );
                y += 44.0;
                self.palette_rows(ui, session, drop, rect, body, y);
            }
            ui.set_clip_rect(clip);
            let tabs = Rect::from_min_max(pos2(body.left(), body.bottom() - 70.0), body.max);
            if let Some(mode) = mode_tabs(ui, look, tabs, self.mode) {
                if mode != self.mode {
                    self.reset_munsell_panel();
                }
                self.mode = mode;
                self.hex = None;
                self.scrolled = ScrollOffset::default();
            }
        });
        if self.mode == Mode::Harmony {
            self.harmony_menu(ctx, look, rect, backdrops);
        }
        if !matches!(self.mode, Mode::Palettes | Mode::Munsell) {
            self.model_menu(ctx, look, backdrops);
        }
        if self.mode == Mode::Classic {
            self.classic_menu(ctx, look, backdrops);
        }
        // the keypad by its row as it shows
        if self.mode == Mode::Value
            && let Some(rgb) = hex_pad(ctx, look, &mut self.hex, panel::to_window(ctx).mul_rect(hex_row))
        {
            self.set_rgb(session, rgb);
        }
        if self.mode == Mode::Palettes {
            self.palette_menu(ctx, look, backdrops);
            self.new_palette_menu(ctx, look, backdrops);
        } else if short && self.mode != Mode::Munsell {
            self.short_menu(ctx, look, history, history_shown, backdrops);
        }
        self.swatch_menu(ctx, look, backdrops);
        rect
    }

    /// The last ten colours painted with, in a strip 36 tall from `y`; one tapped is taken.
    fn history_strip(&mut self, ui: &Ui, session: &CanvasSession, body: Rect, y: f32) {
        let strip = Rect::from_min_size(pos2(body.left() + 8.0, y), vec2(body.width() - 16.0, 36.0));
        let kept = self.history.colours();
        let history: Vec<Option<u32>> = (0..HISTORY_SHOWN).map(|i| kept.get(i).copied()).collect();
        if let Some((Some(c), _)) = swatch_row(ui, strip, &history, EMPTY_SWATCH, [8.0, 8.0, 8.0, 8.0], "history") {
            self.set_rgb(session, c);
        }
    }

    /// The active palette's name.
    fn palette_name(&self) -> String {
        let index = self.palettes.default_palette();
        self.palettes.palette_name_at(index).unwrap_or_default()
    }

    /// The active palette's three rows of ten from `y`, in the panel at `panel`: a filled swatch
    /// tapped gives its colour, held opens its menu, and dragged out fills where it is let go (off
    /// this panel); an empty one tapped keeps the current colour there.
    fn palette_rows(
        &mut self,
        ui: &Ui,
        session: &CanvasSession,
        drop: &mut ColourDrop,
        panel: Rect,
        body: Rect,
        y: f32,
    ) {
        let index = self.palettes.default_palette();
        let (name, colors) = self.palettes.palette_info_at(index).map(|p| (p.name, p.colors)).unwrap_or_default();
        self.paint_palette_rows(ui, session, drop, panel, body, y, index, &name, &colors);
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_palette_rows(
        &mut self,
        ui: &Ui,
        session: &CanvasSession,
        drop: &mut ColourDrop,
        panel: Rect,
        body: Rect,
        mut y: f32,
        index: u32,
        name: &str,
        colors: &[Option<u32>],
    ) {
        for row in 0..3 {
            let cells: Vec<Option<u32>> = (0..10).map(|c| colors.get(row * 10 + c).copied().flatten()).collect();
            let line = Rect::from_min_size(pos2(body.left() + 8.0, y), vec2(body.width() - 16.0, 36.0));
            let corners = match row {
                0 => [8.0, 8.0, 0.0, 0.0],
                2 => [0.0, 0.0, 8.0, 8.0],
                _ => [0.0; 4],
            };
            for (i, (cell, rgb)) in paint_row(ui, line, &cells, EMPTY_SLOT, corners).into_iter().enumerate() {
                let slot = row * 10 + i;
                let id = palette_swatch_id(ui, "active palette", index, name, slot, rgb);
                let response =
                    ui.interact(cell, id, if rgb.is_some() { Sense::click_and_drag() } else { Sense::click() });
                palette_swatch_access(ui, &response, name, slot, rgb, false);
                match rgb {
                    Some(c) => match drop.source_response(ui, session, &response, c, true, Some(panel)) {
                        Some(Touch::Tap) => self.set_rgb(session, c),
                        Some(Touch::Hold) => self.hold_swatch(index, slot as u32, cell),
                        Some(Touch::Dragged) | None => {}
                    },
                    // The empty slot has its own identity, so a press on
                    // a colour cleared meanwhile cannot tap that slot.
                    None => {
                        if response.clicked() {
                            self.fill_palette_slot(ui, &response, "active palette", index, name, slot);
                        }
                    }
                }
            }
            y += 36.0;
        }
    }

    /// The short panel's menu under its "•••": Color history or Active palette (a radio each,
    /// setting `history_shown`), and with the history shown, Clear history. Its right edge is 16
    /// left of the dots, its top 32 under their box's.
    fn short_menu(
        &mut self,
        ctx: &egui::Context,
        look: &mut Look,
        history: bool,
        history_shown: &mut bool,
        backdrops: &mut Vec<f32>,
    ) {
        let height = 6.0 + 40.0 * 2.0 + if history { 11.0 + 1.0 + 10.0 + 40.0 + 9.5 } else { 7.0 };
        let dots = self.short_dots;
        let rect = Rect::from_min_size(pos2(dots.left() - 246.0, dots.top() + 32.0), vec2(SHORT_MENU_WIDTH, height));
        let glass = crate::menu::Glass {
            fill: crate::menu::OVER_PANEL,
            edge: Some(SHORT_MENU_EDGE),
            frost: false,
            corner: SHORT_MENU_CORNER,
            shadow: false,
        };
        let mut chosen = None;
        self.short_menu.show(ctx, "short colour menu", rect, rect.right_top(), glass, backdrops, |ui| {
            for (i, (label, on)) in [(tr("Color history"), true), (tr("Active palette"), false)].into_iter().enumerate()
            {
                let row = Rect::from_min_size(
                    pos2(rect.left(), rect.top() + 6.0 + 40.0 * i as f32),
                    vec2(rect.width(), 40.0),
                );
                let at = pos2(row.left() + 20.0, row.center().y);
                text(ui.painter(), at, Align2::LEFT_CENTER, label, 18.0, Weight::Regular, argb(crate::menu::INK));
                crate::actions::radio(ui, look, pos2(row.right() - 19.0 - 9.0, row.center().y), on == history);
                if ui.interact(row, ui.scope_id().with(("short menu", i)), Sense::click()).clicked() {
                    chosen = Some(Some(on));
                }
            }
            if history {
                let rule = Rect::from_min_max(
                    pos2(rect.left() + 16.0, rect.top() + 6.0 + 80.0 + 11.0),
                    pos2(rect.right() - 15.0, rect.top() + 6.0 + 80.0 + 12.0),
                );
                ui.painter().rect_filled(rule, 0, argb(pc::GLASS_MENU_EDGE));
                let row = Rect::from_min_size(pos2(rect.left(), rule.bottom() + 10.0), vec2(rect.width(), 40.0));
                let danger = argb(crate::menu::DANGER);
                // a 41 frame centred 29.5 in
                look.icon(ui, &icons::SWEEP, pos2(row.left() + 29.5, row.center().y), 41.0, danger);
                let at = pos2(row.left() + 9.0 + 41.0 + 2.0, row.center().y);
                text(ui.painter(), at, Align2::LEFT_CENTER, tr("Clear history"), 18.0, Weight::Regular, danger);
                if ui.interact(row, ui.scope_id().with("short clear"), Sense::click()).clicked() {
                    chosen = Some(None);
                }
            }
        });
        match chosen {
            Some(Some(on)) => *history_shown = on,
            Some(None) => self.history.clear(),
            None => return,
        }
        self.short_menu.close();
    }
}

/// The pictures the pickers draw with, kept while they still fit, and what a drag on the disc
/// moves. Each set of pickers (the panel's, a compact picker's) has its own.
#[derive(Default)]
pub struct Pickers {
    /// The colour model the disc works in.
    pub model: ColourModel,
    /// The disc's picture for its hue, and the ring's (each with its size in pixels and the model
    /// it shows).
    disc: Option<(u32, usize, ColourModel, TextureHandle)>,
    ring: Option<(usize, ColourModel, TextureHandle)>,
    /// What a drag that started on the disc picker, or on a picker plugin's Classic, moves: the hue
    /// on a ring (true), or the rest.
    on_ring: Option<bool>,
    /// The disc pinched open or springing back (none: at its own size, at rest).
    disc_pinch: Option<DiscPinch>,
    /// The colour as a press on the disc found it (put back if a second finger makes it a pinch),
    /// and whether the press became a pinch (it picks nothing more then).
    disc_press: Option<([f32; 3], bool)>,
    /// Classic's square for its hue (with the model it shows), and Harmony's wheel for its
    /// brightness.
    square: Option<(u32, usize, ColourModel, TextureHandle)>,
    wheel: Option<(u32, usize, TextureHandle)>,
    /// A plugin has Classic show a triangle in place of its square (HSB), or a picker plugin draws
    /// it (its picture and where touches land); the picture for its hue and size, and whether a
    /// picker plugin's.
    pub triangle: bool,
    pub picker: Option<(Arc<Plugins>, Arc<CanvasSession>)>,
    triangle_picture: Option<(u32, usize, Option<u64>, TextureHandle)>,
    /// Harmony's hue, saturation and brightness (Display P3) as dragged to, with the colour they
    /// made: kept while that is the colour, not worked out again from it (a dark or greyish
    /// colour's would wander, and black's be lost).
    harmony_held: Option<(u32, bool, [f32; 3])>,
    /// Study-only overlay; default leaves the geometric wheel and its
    /// complete ordinary interactive region unchanged.
    pub(crate) reference_lab: reference_lab::ReferenceLab,
}

/// The disc picker pinched: how large its disc shows (1 its own size; the core's rule says how far
/// a pinch takes it), the fingers' spread so far while they are down, and the spring it settles on
/// once they lift.
#[derive(Clone, Copy, Debug)]
struct DiscPinch {
    shown: f32,
    fingers: Option<f32>,
    target: f32,
    speed: f32,
    /// A touch screen's pinch (else a trackpad's, which ends once it has been still a moment).
    touch: bool,
    last: Instant,
}

/// How long a trackpad's pinch must be still to have ended.
const PINCH_QUIET: Duration = Duration::from_millis(200);

/// The disc's spring as a pinch lets go: about 0.3 s, half damped.
const DISC_STIFFNESS: f32 = 438.6;
const DISC_DAMPING: f32 = 0.5;

impl DiscPinch {
    /// A step of `dt` seconds along the spring toward its target; whether it has come to rest.
    fn settle(&mut self, dt: f32) -> bool {
        let damping = 2.0 * DISC_DAMPING * DISC_STIFFNESS.sqrt();
        // a few small steps a frame keep the spring steady at any frame rate
        let steps = (dt / 0.004).ceil().clamp(1.0, 32.0);
        let h = dt / steps;
        for _ in 0..steps as usize {
            let pull = -DISC_STIFFNESS * (self.shown - self.target) - damping * self.speed;
            self.speed += pull * h;
            self.shown += self.speed * h;
        }
        let rest = (self.shown - self.target).abs() < 1e-3 && self.speed.abs() < 1e-2;
        if rest {
            self.shown = self.target;
            self.speed = 0.0;
        }
        rest
    }
}

impl Pickers {
    /// The disc's scale now: pinched open it grows over the ring (1 at its own size).
    fn disc_zoom(&self) -> f32 {
        self.disc_pinch.map_or(1.0, |p| p.shown)
    }

    /// Two fingers pinching on the disc picker at `rect` (a touch screen's, or a trackpad's under
    /// the pointer): the disc follows them, and once they lift springs to its own size or grown
    /// over the ring, whichever it passed half of. A press that becomes a pinch has its colour put
    /// back. Whether a pinch is under way.
    fn follow_disc_pinch(&mut self, ctx: &egui::Context, rect: Rect, hsv: &mut [f32; 3]) -> bool {
        let (touch, trackpad, pointer, dt) = ctx.input(|i| {
            let trackpad = crate::input::trackpad_zoom_delta(&i.events);
            (i.multi_touch(), trackpad, i.pointer.hover_pos(), i.stable_dt.min(0.1))
        });
        let now = Instant::now();
        let zoom = self.disc_zoom();
        let started = |p: Option<Pos2>| p.is_some_and(|p| rect.contains(panel::in_panel(ctx, p)));
        let (delta, by_touch) = match (touch, trackpad) {
            (Some(t), _) if self.disc_pinch.is_some_and(|p| p.fingers.is_some()) || started(Some(t.start_pos)) => {
                (Some(t.zoom_delta), true)
            }
            (None, Some(z)) if self.disc_pinch.is_some_and(|p| p.fingers.is_some()) || started(pointer) => {
                (Some(z), false)
            }
            _ => (None, false),
        };
        if let Some(delta) = delta {
            // a press that began picking is put back, and picks nothing more
            if let Some((was, pinched)) = self.disc_press.as_mut()
                && !*pinched
            {
                *hsv = *was;
                *pinched = true;
            }
            let p = self.disc_pinch.get_or_insert(DiscPinch {
                shown: zoom,
                fingers: None,
                target: zoom,
                speed: 0.0,
                touch: by_touch,
                last: now,
            });
            let fingers = p.fingers.unwrap_or(p.shown) * delta;
            p.fingers = Some(fingers);
            p.shown = menrva_core::disc_pinch_scale(fingers);
            p.speed = 0.0;
            p.touch = by_touch;
            p.last = now;
            if !by_touch {
                ctx.request_repaint_after(PINCH_QUIET);
            }
            return true;
        }
        let Some(p) = self.disc_pinch.as_mut() else { return false };
        if let Some(fingers) = p.fingers {
            // the fingers lifted (a trackpad's pinch still for a while): it settles
            if !p.touch && p.last.elapsed() < PINCH_QUIET {
                ctx.request_repaint_after(PINCH_QUIET.saturating_sub(p.last.elapsed()));
                return true;
            }
            p.fingers = None;
            p.target = menrva_core::disc_pinch_settle(fingers);
        }
        if p.settle(dt) {
            if p.target <= 1.0 {
                self.disc_pinch = None;
            }
        } else {
            ctx.request_repaint();
        }
        false
    }

    /// The disc picker in `rect` (364 square, or smaller and scaled alike): a hue ring (radii 124
    /// to 182, its hues running anticlockwise from the right) round the saturation/brightness disc
    /// (radius 105). Pinched open, the disc grows over the ring. Returns whether it changed `hsv`.
    pub fn disc(&mut self, ui: &Ui, hsv: &mut [f32; 3], rect: Rect) -> bool {
        let ctx = ui.ctx().clone();
        let ppp = ctx.pixels_per_point();
        let k = rect.width() / PICKER;
        let (disc_radius, ring_inner, ring_outer) = (DISC_RADIUS * k, RING_INNER * k, RING_OUTER * k);
        let centre = rect.center();
        let before = *hsv;
        let response = ui.interact(rect, ui.scope_id().with("disc"), Sense::click_and_drag());
        if response.is_pointer_button_down_on() {
            self.disc_press.get_or_insert((before, false));
        } else {
            self.disc_press = None;
        }
        let pinching = self.follow_disc_pinch(&ctx, rect, hsv);
        let zoom = self.disc_zoom();
        // grown, the disc covers as much of the ring as it reaches; the ring keeps its size
        // (both shrink a little together when pinched past the disc's own size)
        let whole = zoom.min(1.0);
        let (disc_radius, ring_inner, ring_outer) = (disc_radius * zoom, ring_inner * whole, ring_outer * whole);
        let picks = !pinching && !self.disc_press.is_some_and(|(_, pinched)| pinched);
        if let Some(p) = response.interact_pointer_pos().filter(|_| picks) {
            let d = p - centre;
            let ring = *self.on_ring.get_or_insert(d.length() > ((disc_radius + ring_inner) / 2.0).max(disc_radius));
            if ring {
                let turn = ((-d.y).atan2(d.x) / std::f32::consts::TAU + 1.0) % 1.0;
                hsv[0] = self.model.ring_hue(turn);
            } else {
                // (HSY′'s disc is Krita's wheel: hue round it and saturation out, worked out on
                // linear light at the colour's luma; the ring and sliders on the encoded values)
                *hsv = self.model.disc_pick(*hsv, [d.x / disc_radius, d.y / disc_radius]);
            }
        }
        // a double-click (or double-tap) on the disc snaps the colour to the nearest of nine
        // places: the middle and eight round the edge, 45° apart
        if response.double_clicked()
            && picks
            && let Some(p) = response.interact_pointer_pos()
            && (p - centre).length() <= ((disc_radius + ring_inner) / 2.0).max(disc_radius)
        {
            let d = p - centre;
            *hsv = self.model.disc_snap(*hsv, [d.x / disc_radius, d.y / disc_radius]);
        }
        if !response.is_pointer_button_down_on() {
            self.on_ring = None;
        }
        // the ring, drawn once for its size
        let side = (rect.width() * ppp).round() as usize;
        let model = self.model;
        if self.ring.as_ref().is_none_or(|(at, m, _)| *at != side || *m != model) {
            let image = ring_image(side, ppp * k, model);
            self.ring = Some((side, model, ctx.load_texture("hue ring", image, TextureOptions::LINEAR)));
        }
        // the disc is drawn for its hue (HSY′'s, all hues, for its linear luma), and as large as it
        // is grown to once it settles there (scaled meanwhile)
        let hue_key = model.disc_key(*hsv);
        let grown = self.disc_pinch.is_some_and(|p| p.fingers.is_none() && p.target > 1.0);
        let drawn = if grown { DISC_RADIUS * k * menrva_core::disc_zoom() } else { DISC_RADIUS * k };
        let disc_side = (drawn * 2.0 * ppp).round() as usize;
        if self.disc.as_ref().is_none_or(|(h, at, m, _)| *h != hue_key || *at != disc_side || *m != model) {
            let image = picture_image(&model.disc_picture(*hsv, disc_side as u32));
            self.disc =
                Some((hue_key, disc_side, model, ctx.load_texture("colour disc", image, TextureOptions::LINEAR)));
        }
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        let painter = ui.painter();
        if let Some((_, _, t)) = &self.ring {
            painter.image(t.id(), Rect::from_center_size(centre, rect.size() * whole), uv, Color32::WHITE);
        }
        if let Some((_, _, _, t)) = &self.disc {
            painter.image(
                t.id(),
                Rect::from_center_size(centre, vec2(disc_radius * 2.0, disc_radius * 2.0)),
                uv,
                Color32::WHITE,
            );
        }
        // the ring's knob sits on the middle of the ring, where the hue is, fading and shrinking as
        // the disc covers the ring
        let turn = model.ring_turn(hsv[0]) * std::f32::consts::TAU;
        let mid = (ring_inner + ring_outer) / 2.0;
        let ring_knob = menrva_core::disc_ring_knob(zoom);
        if ring_knob > 0.0 {
            let at = centre + vec2(turn.cos() * mid, -turn.sin() * mid);
            knob_faded(ui, at, 26.2 * k * whole * ring_knob, srgb(model.pure(hsv[0])), ring_knob);
        }
        let [x, y] = model.disc_point(*hsv);
        knob(ui, centre + vec2(x, y) * disc_radius, 10.75 * whole, srgb(model.to_rgb(*hsv)));
        *hsv != before
    }

    /// Classic's saturation/brightness square in `square` (rounded 10), saturation across and
    /// brightness up; returns whether it changed `hsv`.
    pub fn square(&mut self, ui: &Ui, hsv: &mut [f32; 3], square: Rect) -> bool {
        let model = self.model;
        // a plugin's: its picker, or a triangle, in its place
        if (self.triangle || self.picker.is_some()) && model == ColourModel::Hsb {
            return self.triangle(ui, hsv, square);
        }
        let ctx = ui.ctx().clone();
        let ppp = ctx.pixels_per_point();
        let before = *hsv;
        let response = ui.interact(square, ui.scope_id().with("classic square"), Sense::click_and_drag());
        if let Some(p) = response.interact_pointer_pos() {
            hsv[1] = ((p.x - square.left()) / square.width()).clamp(0.0, 1.0);
            hsv[2] = 1.0 - ((p.y - square.top()) / square.height()).clamp(0.0, 1.0);
        }
        let hue_key = (hsv[0] * 10_000.0).round() as u32;
        let side = (square.width() * ppp).round() as usize;
        if self.square.as_ref().is_none_or(|(h, at, m, _)| *h != hue_key || *at != side || *m != model) {
            let image = if model == ColourModel::Hsb {
                square_image(hsv[0], side)
            } else {
                model_square_image(model, hsv[0], side)
            };
            let texture = ctx.load_texture("classic square", image, TextureOptions::LINEAR);
            self.square = Some((hue_key, side, model, texture));
        }
        if let Some((_, _, _, t)) = &self.square {
            let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            let shape = egui::epaint::RectShape::filled(square, 10, Color32::WHITE).with_texture(t.id(), uv);
            ui.painter().add(egui::Shape::Rect(shape));
        }
        // the knob may hang over the square's edge
        let at = pos2(square.left() + hsv[1] * square.width(), square.top() + (1.0 - hsv[2]) * square.height());
        knob(ui, at, 10.75, srgb(model.to_rgb(*hsv)));
        *hsv != before
    }

    /// Whether a picker plugin's Classic has the hue at `hue` on a ring of its own (HSB).
    fn ringed(&self, hue: f32) -> bool {
        self.model == ColourModel::Hsb
            && self.picker.as_ref().is_some_and(|(plugins, _)| plugins.picker_hue_point(hue).is_some())
    }

    /// A plugin's picker in Classic's square `area`, as big as fits: a picker plugin's picture,
    /// touches and knob, or else a triangle (saturation and brightness between the pure hue at the
    /// right, white at the top left and black at the bottom left); returns whether it changed `hsv`.
    /// A picker plugin's may pick the hue too, on a ring of its own: a drag that starts where it says
    /// a hue moves the hue, and the hue's knob sits where it says.
    fn triangle(&mut self, ui: &Ui, hsv: &mut [f32; 3], area: Rect) -> bool {
        let side = area.width().min(area.height());
        let rect = Rect::from_center_size(area.center(), vec2(side, side));
        let ctx = ui.ctx().clone();
        let before = *hsv;
        let picker = self.picker.clone();
        let pick = |x: f32, y: f32| match &picker {
            Some((plugins, _)) => plugins.picker_pick(x, y),
            None => Some(menrva_core::triangle_sv(x, y)),
        };
        let hue_at = |x: f32, y: f32| picker.as_ref().and_then(|(plugins, _)| plugins.picker_hue(x, y));
        let response = ui.interact(rect, ui.scope_id().with("classic triangle"), Sense::click_and_drag());
        if let Some(p) = response.interact_pointer_pos() {
            let (x, y) = ((p.x - rect.left()) / side, (p.y - rect.top()) / side);
            // on the picker's ring, the hue for the whole drag; else saturation and brightness
            if *self.on_ring.get_or_insert_with(|| hue_at(x, y).is_some()) {
                if let Some(h) = hue_at(x, y) {
                    hsv[0] = h;
                }
            } else if let Some([s, v]) = pick(x.clamp(0.0, 1.0), y.clamp(0.0, 1.0)).as_deref() {
                hsv[1] = *s;
                hsv[2] = *v;
            }
        }
        if !response.is_pointer_button_down_on() {
            self.on_ring = None;
        }
        let hue_key = (hsv[0] * 10_000.0).round() as u32;
        let px = (side * ctx.pixels_per_point()).round() as usize;
        // a picker plugin's drawn again whenever the plugins changed (its controls among them)
        let plugin = picker.as_ref().map(|(plugins, _)| plugins.generation());
        let stale =
            |(h, at, by, _): &(u32, usize, Option<u64>, TextureHandle)| *h != hue_key || *at != px || *by != plugin;
        if self.triangle_picture.as_ref().is_none_or(stale) {
            let rgba = match &picker {
                Some((_, session)) => session.picker_picture(hsv[0], px as u32),
                None => Some(menrva_core::triangle_picture(hsv[0], px as u32)),
            };
            // (a picture that couldn't be drawn shows none; its plugin goes off)
            self.triangle_picture = rgba.filter(|rgba| rgba.len() == px * px * 4).map(|rgba| {
                let image = egui::ColorImage::from_rgba_premultiplied([px, px], &rgba);
                (hue_key, px, plugin, ctx.load_texture("classic triangle", image, TextureOptions::LINEAR))
            });
        }
        if let Some((_, _, _, t)) = &self.triangle_picture {
            ui.painter().image(t.id(), rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
        if let Some([x, y]) = picker.as_ref().and_then(|(plugins, _)| plugins.picker_hue_point(hsv[0])).as_deref() {
            let pure = ColourModel::Hsb.to_rgb([hsv[0], 1.0, 1.0]);
            knob(ui, pos2(rect.left() + x * side, rect.top() + y * side), 10.75, srgb(pure));
        }
        let at = match &picker {
            Some((plugins, _)) => plugins.picker_point(hsv[1], hsv[2]),
            None => Some(menrva_core::triangle_point(hsv[1], hsv[2])),
        };
        if let Some([x, y]) = at.as_deref() {
            knob(ui, pos2(rect.left() + x * side, rect.top() + y * side), 10.75, srgb(ColourModel::Hsb.to_rgb(*hsv)));
        }
        *hsv != before
    }

    /// Harmony's wheel in `wheel` (hue round it, saturation out, in Display P3) with a knob for
    /// the colour and one for each of `kind`'s companions, for a canvas whose colours are in P3
    /// (`p3`) or sRGB; returns whether it changed `hsv`.
    pub fn harmony(&mut self, ui: &Ui, hsv: &mut [f32; 3], wheel: Rect, kind: HarmonyKind, p3: bool) -> bool {
        let ctx = ui.ctx().clone();
        let ppp = ctx.pixels_per_point();
        let rgb = to_hex(hsv_to_rgb(*hsv));
        let [h, sat, v] = self.harmony_hsv(rgb, p3);
        let before = *hsv;
        let response = ui.interact(wheel, ui.scope_id().with("harmony wheel"), Sense::click_and_drag());
        if let Some(p) = response.interact_pointer_pos() {
            let u = ((p.x - wheel.left()) / wheel.width()).clamp(0.0, 1.0) * 2.0 - 1.0;
            let w = ((p.y - wheel.top()) / wheel.height()).clamp(0.0, 1.0) * 2.0 - 1.0;
            let turn = ((-w).atan2(u) / std::f32::consts::TAU + 1.0) % 1.0;
            self.harmony_set(hsv, [turn, u.hypot(w).min(1.0), v], p3);
        }
        // the brightness and the space in one key
        let v_key = (v * 10_000.0).round() as u32 * 2 + u32::from(p3);
        let side = (wheel.width() * ppp).round() as usize;
        if self.wheel.as_ref().is_none_or(|(k, at, _)| *k != v_key || *at != side) {
            let image = egui::ColorImage::from_rgba_premultiplied([side, side], &harmony_wheel(v, side as u32, p3));
            self.wheel = Some((v_key, side, ctx.load_texture("harmony wheel", image, TextureOptions::LINEAR)));
        }
        if let Some((_, _, t)) = &self.wheel {
            ui.painter().image(t.id(), wheel, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
        let r = wheel.width() / 2.0;
        let at = |turn: f32| {
            wheel.center()
                + vec2((turn * std::f32::consts::TAU).cos() * sat * r, -(turn * std::f32::consts::TAU).sin() * sat * r)
        };
        for t in kind.turns() {
            let hue = ((h + t / 360.0) % 1.0 + 1.0) % 1.0;
            knob(ui, at(hue), 10.75, srgb(of_hex(p3_hsv_to_rgb(hue, sat, v, p3))));
        }
        knob(ui, at(h), 14.5, srgb(of_hex(rgb)));
        *hsv != before
    }

    /// Harmony's brightness slider (the colour's value in Display P3, the canvas's colours in P3
    /// or not as `p3` says); returns whether it changed `hsv`.
    pub fn harmony_brightness(&mut self, ui: &Ui, rect: Rect, hsv: &mut [f32; 3], p3: bool) -> bool {
        let [h, sat, v] = self.harmony_hsv(to_hex(hsv_to_rgb(*hsv)), p3);
        let Some(b) = slider_row(ui, rect, "harmony brightness", v, &[Color32::BLACK, Color32::WHITE]) else {
            return false;
        };
        let before = *hsv;
        self.harmony_set(hsv, [h, sat, b], p3);
        *hsv != before
    }

    /// Harmony's hue, saturation and brightness for colour `rgb`: as dragged to while it is that
    /// colour, else worked out from it.
    fn harmony_hsv(&self, rgb: u32, p3: bool) -> [f32; 3] {
        match self.harmony_held {
            Some((held, held_p3, p3_hsv)) if held == rgb && held_p3 == p3 => p3_hsv,
            _ => p3_hsv_of(rgb, p3),
        }
    }

    /// `hsv` set to the colour of Harmony's `p3_hsv`, which is kept with it.
    fn harmony_set(&mut self, hsv: &mut [f32; 3], p3_hsv: [f32; 3], p3: bool) {
        let [h, s, v] = p3_hsv;
        take_rgb(hsv, p3_hsv_to_rgb(h, s, v, p3));
        self.harmony_held = Some((to_hex(hsv_to_rgb(*hsv)), p3, p3_hsv));
    }
}

impl Colours {
    /// Classic: the saturation/brightness square (344, rounded 10), then sliders for the hue,
    /// saturation and brightness, all in the colour model (its third channel for the brightness).
    /// Short, the square is `side` tall (still 344 wide).
    fn classic(&mut self, ui: &Ui, session: &CanvasSession, body: Rect, top: f32, side: f32) {
        let square = Rect::from_min_size(pos2(body.left() + 16.0, top), vec2(SQUARE, side));
        let mut changed = self.model_square(ui, square);
        // plugins' menus, from a button in the square's lower left corner
        if self.model() == ColourModel::Hsb && !self.classic_choices.is_empty() {
            self.classic_menu_button(ui, square);
        } else {
            self.classic_button = Rect::NOTHING;
        }
        let row = |i: f32| {
            Rect::from_min_size(
                pos2(body.left() + 20.0, square.bottom() + SLIDER_ROW * i),
                vec2(body.width() - 40.0, SLIDER_ROW),
            )
        };
        // a picker plugin's with the hue on a ring of its own takes the hue slider's place
        let from = usize::from(self.hue_ringed());
        let sliders = [(0, "classic hue"), (1, "classic saturation"), (2, "classic brightness")];
        for (i, (channel, id)) in sliders.into_iter().skip(from).enumerate() {
            changed |= self.model_slider(ui, row(i as f32), id, channel);
        }
        if changed {
            self.send(session);
        }
    }

    /// The button for plugins' menus at Classic's corner, in the lower left corner of `square`: three
    /// dots on a dark disc, its touch 36 across; a tap opens them.
    fn classic_menu_button(&mut self, ui: &Ui, square: Rect) {
        let button = Rect::from_min_size(pos2(square.left(), square.bottom() - 36.0), vec2(36.0, 36.0));
        ui.painter().circle_filled(button.center(), 13.0, Color32::from_black_alpha(115));
        for i in -1..=1 {
            ui.painter().circle_filled(button.center() + vec2(i as f32 * 5.5, 0.0), 1.6, Color32::WHITE);
        }
        self.classic_button = button;
        if ui.interact(button, ui.scope_id().with("classic plugin menu"), Sense::click()).clicked() {
            self.classic_menu.open();
        }
    }

    /// Plugins' menus at Classic's corner: their choices' icons in a row above the button, those
    /// that stand now lit; one picked closes it.
    fn classic_menu(&mut self, ctx: &egui::Context, look: &mut Look, backdrops: &mut Vec<f32>) {
        let button = self.classic_button;
        if button == Rect::NOTHING {
            self.classic_menu.close();
            return;
        }
        let size = vec2(12.0 + 48.0 * self.classic_choices.len() as f32, 56.0);
        let rect = Rect::from_min_size(pos2(button.left(), button.top() - 6.0 - size.y), size);
        let glass = crate::menu::Glass {
            fill: crate::menu::OVER_PANEL,
            edge: Some(SHORT_MENU_EDGE),
            frost: false,
            corner: SHORT_MENU_CORNER,
            shadow: false,
        };
        let choices = &self.classic_choices;
        let mut chosen = None;
        self.classic_menu.show(ctx, "classic plugin menu", rect, button.center_top(), glass, backdrops, |ui| {
            for (i, choice) in choices.iter().enumerate() {
                let cell =
                    Rect::from_min_size(pos2(rect.left() + 6.0 + 48.0 * i as f32, rect.top() + 6.0), vec2(48.0, 44.0));
                let accent = argb(pc::ACCENT);
                if choice.chosen {
                    ui.painter().rect_filled(cell, 11, accent.gamma_multiply(0.18));
                }
                let ink = if choice.chosen { accent } else { argb(crate::menu::INK) };
                look.path_icon(ui, &choice.icon, Rect::from_center_size(cell.center(), vec2(26.0, 26.0)), ink);
                let tapped = ui.interact(cell, ui.scope_id().with(("classic choice", i)), Sense::click());
                if tapped.on_hover_text(&choice.label).clicked() {
                    chosen = Some(choice.key.clone());
                }
            }
        });
        if let Some(key) = chosen {
            self.classic_chosen = Some(key);
            self.classic_menu.close();
        }
    }

    /// Harmony's kind under the title; a tap lists the kinds.
    fn harmony_kind_button(&mut self, ui: &Ui, body: Rect) {
        let at = pos2(body.left() + 20.0, body.top() + 50.0 + 14.0);
        let shown =
            text(ui.painter(), at, Align2::LEFT_CENTER, self.harmony.label(), 17.0, Weight::Regular, argb(PANEL_TITLE));
        let button = Rect::from_min_max(pos2(shown.left(), body.top() + 50.0), pos2(shown.right(), body.top() + 78.0));
        if ui.interact(button, ui.scope_id().with("harmony kind"), Sense::click()).clicked() {
            self.harmony_menu.open();
        }
        let left = (body.right() - 116.).max(button.right() + 4.);
        let width = (body.right() - 20. - left).max(0.);
        let compact = width < 44.;
        let alternative = if compact {
            Rect::from_min_size(pos2(body.left() + 4., body.top() + 81.), vec2(26., 28.))
        } else {
            Rect::from_min_size(pos2(left, body.top() + 51.), vec2(width, 26.))
        };
        self.pickers.reference_lab.toggle(ui, alternative, compact);
    }

    /// Harmony's kinds: a menu left of the panel, its top level with the wheel; the kind shown
    /// ticked.
    fn harmony_menu(&mut self, ctx: &egui::Context, look: &mut Look, panel: Rect, backdrops: &mut Vec<f32>) {
        let body = panel::body_in(ctx, panel);
        let rect = Rect::from_min_size(
            pos2(body.left() + 20.0 - 204.0, body.top() + 50.0 + 36.0),
            vec2(195.0, 9.0 * 2.0 + 38.0 * HarmonyKind::ALL.len() as f32),
        );
        self.harmony_menu_in(ctx, look, rect, backdrops);
    }

    /// Harmony's kinds as a menu at `rect`, the kind shown ticked.
    fn harmony_menu_in(&mut self, ctx: &egui::Context, look: &mut Look, rect: Rect, backdrops: &mut Vec<f32>) {
        let names = HarmonyKind::ALL.map(|kind| kind.label());
        let current = HarmonyKind::ALL.iter().position(|kind| *kind == self.harmony).unwrap_or(names.len());
        let (from, how) = (rect.right_top(), crate::menu::Names::USUAL);
        let picked = self.harmony_menu.pick(ctx, look, backdrops, "harmony kinds", rect, from, &names, current, how);
        let chosen = picked.and_then(|i| HarmonyKind::ALL.get(i).copied());
        if let Some(kind) = chosen {
            self.harmony = kind;
            self.harmony_menu.close();
        }
    }

    /// Harmony: a 298 wheel (hue round it, saturation out, in Display P3) with a knob for the
    /// colour and one for each of its companions, then a brightness slider.
    fn harmony(&mut self, ui: &mut Ui, session: &CanvasSession, body: Rect, top: f32, shape: Shape) {
        let r = shape.harmony_radius;
        let wheel = Rect::from_min_size(
            pos2(body.left() + PANEL_WIDTH / 2.0 - r, top + shape.harmony_top),
            vec2(r * 2.0, r * 2.0),
        );
        let p3 = colours_in_p3(session.profile());
        let row = Rect::from_min_size(
            pos2(body.left() + 20.0, wheel.bottom() + shape.harmony_gap),
            vec2(body.width() - 40.0, SLIDER_ROW),
        );
        if self.pickers.reference_lab.open {
            let current = to_hex(self.rgb());
            let second = to_hex(self.secondary);
            let b = session.background();
            let backing = Some((to_hex([b.r, b.g, b.b]), b.visible));
            let area = Rect::from_min_max(pos2(body.left() + 36., top + 2.), pos2(body.right() - 12., row.bottom()));
            self.pickers.reference_lab.show(ui, area, current, self.harmony, backing, Some(second));
            return;
        }
        let mut changed = self.pickers.harmony(ui, &mut self.hsv, wheel, self.harmony, p3);
        changed |= self.pickers.harmony_brightness(ui, row, &mut self.hsv, p3);
        if changed {
            self.send(session);
        }
    }

    /// Value: the hue, saturation and brightness, then the red, green and blue, each a number
    /// slider; then the hex code, a tap on which opens the keypad. Returns the hex row.
    fn value(&mut self, ui: &Ui, session: &CanvasSession, body: Rect, top: f32, shape: Shape) -> Rect {
        let left = body.left() + 8.0;
        let width = body.width() - 16.0;
        let rgb = to_hex(self.rgb());
        let [r, g, b] = [rgb >> 16 & 0xFF, rgb >> 8 & 0xFF, rgb & 0xFF];
        let (group_height, gap) = (shape.value_group, shape.value_gap);
        // the first group in the colour model (HSB's as it was; another's gradients worked out)
        let model = self.model();
        let coords = self.model_coords();
        let letters = model.letters();
        let tracks = classic_tracks(model, coords);
        // OKLab's sliders are its own lightness, a and b (a and b ±OKLAB_AB across them)
        let lab = oklab_of(self.rgb());
        let lab_tracks = oklab_tracks(lab);
        let lab_track = |i: usize| -> Option<(f32, Vec<Color32>)> {
            lab_tracks.get(i).map(|t| (t.place, t.colours.iter().map(|&c| srgb(of_hex(c))).collect()))
        };
        for (k, group_top) in [top, top + group_height + 6.0].into_iter().enumerate() {
            let group = Rect::from_min_size(pos2(left, group_top), vec2(width, group_height));
            ui.painter().rect_filled(group, 10, argb(VALUE_GROUP));
            for i in 0..3 {
                let y = group_top + shape.value_top + (44.0 + gap) * i as f32;
                let row = Rect::from_min_size(pos2(left, y), vec2(width, 44.0));
                let (letter, value, colours, shown): (&str, f32, Vec<Color32>, String) = match (k, i) {
                    (0, 0) if model == ColourModel::Oklab => {
                        let (place, colours) = lab_track(0).unwrap_or_default();
                        ("L", place, colours, format!("{}", (lab[0] * 100.0).round() as i32))
                    }
                    (0, j) if model == ColourModel::Oklab => {
                        let v = lab.get(j).copied().unwrap_or(0.0);
                        let letter = if j == 1 { "a" } else { "b" };
                        let (place, colours) = lab_track(j).unwrap_or_default();
                        (letter, place, colours, format!("{v:+.2}"))
                    }
                    (0, j) => {
                        let (place, colours) = tracks.get(j).cloned().unwrap_or_default();
                        let shown = match j {
                            0 => format!("{}\u{b0}", (coords[0] * 360.0).round() as i32),
                            _ => format!("{}%", (coords.get(j).copied().unwrap_or(0.0) * 100.0).round() as i32),
                        };
                        (letters.get(j).copied().unwrap_or(""), place, colours, shown)
                    }
                    (_, 0) => ("R", r as f32 / 255.0, vec![rgb_of(0, g, b), rgb_of(255, g, b)], r.to_string()),
                    (_, 1) => ("G", g as f32 / 255.0, vec![rgb_of(r, 0, b), rgb_of(r, 255, b)], g.to_string()),
                    _ => ("B", b as f32 / 255.0, vec![rgb_of(r, g, 0), rgb_of(r, g, 255)], b.to_string()),
                };
                let ink = argb(PANEL_TITLE);
                text(
                    ui.painter(),
                    pos2(row.left() + 13.0, row.center().y),
                    Align2::LEFT_CENTER,
                    letter,
                    15.0,
                    Weight::Regular,
                    ink,
                );
                text(
                    ui.painter(),
                    pos2(row.left() + 304.0 + 22.5, row.center().y),
                    Align2::CENTER_CENTER,
                    &shown,
                    15.0,
                    Weight::Regular,
                    ink,
                );
                let track =
                    Rect::from_center_size(pos2(row.left() + 32.0 + 132.0, row.center().y), vec2(264.0, SLIDER_ROW));
                // a plugin's steps: a degree of hue, a percent, a level of red, green or blue
                let unit = match (k, i) {
                    (0, 0) if model != ColourModel::Oklab => SliderStep::Hue(coords[0]),
                    (0, _) => SliderStep::Linear(0.01),
                    _ => SliderStep::Linear(1.0 / 255.0),
                };
                let Some(to) =
                    slider_row_stepped(ui, track, ("value", k, i), value, &colours, self.steps.then_some(unit))
                else {
                    continue;
                };
                let byte = (to * 255.0).round() as u32;
                match (k, i) {
                    (0, _) if model == ColourModel::Oklab => {
                        let [h, s, v] = rgb_to_hsv(oklab_to_rgb(oklab_slid(lab, i, to)));
                        self.hsv = [if s > 0.0 { h } else { self.hsv[0] }, s, v];
                    }
                    (0, _) => self.set_model_coords(model.slid(coords, i, to)),
                    (_, 0) => self.set_rgb(session, byte << 16 | g << 8 | b),
                    (_, 1) => self.set_rgb(session, r << 16 | byte << 8 | b),
                    _ => self.set_rgb(session, r << 16 | g << 8 | byte),
                }
                if k == 0 {
                    self.send(session);
                }
            }
        }
        // the hex code
        let row = Rect::from_min_size(pos2(left, top + group_height * 2.0 + 6.0 + 6.0), vec2(width, 44.0));
        hex_row(ui, row, rgb, &mut self.hex, HEX_ROW, HEX_FIELD);
        row
    }
}

/// The hex code's row, filled `fill`: "Hexadecimal", and the code in a field filled `field_fill`, a
/// tap on which opens the keypad (`typed`: the digits typed on it since; none while it is shut).
pub(crate) fn hex_row(
    ui: &Ui,
    row: Rect,
    rgb: u32,
    typed: &mut Option<String>,
    fill: impl Shade,
    field_fill: impl Shade,
) {
    ui.painter().rect_filled(row, 10, argb(fill));
    let ink = argb(PANEL_TITLE);
    text(
        ui.painter(),
        pos2(row.left() + 13.0, row.center().y),
        Align2::LEFT_CENTER,
        tr("Hexadecimal"),
        16.0,
        Weight::Regular,
        ink,
    );
    let field = Rect::from_min_size(pos2(row.right() - 8.0 - 84.5, row.center().y - 14.0), vec2(84.5, 28.0));
    ui.painter().rect_filled(field, 7, argb(field_fill));
    if typed.is_some() {
        ui.painter().rect_stroke(field, 7, egui::Stroke::new(1.0, argb(pc::ACCENT)), egui::StrokeKind::Inside);
    }
    let code = typed.clone().filter(|t| !t.is_empty()).unwrap_or_else(|| format!("{rgb:06X}"));
    text(ui.painter(), field.center(), Align2::CENTER_CENTER, &format!("#{code}"), 14.0, Weight::Regular, ink);
    if ui.interact(field, ui.scope_id().with("hex field"), Sense::click()).clicked() {
        *typed = Some(String::new());
    }
}

/// The hex keypad, left of the panel, its middle level with the hex `row`: D E F, A B C, 7 8 9,
/// 4 5 6, 1 2 3, then a wide 0 and backspace, while `typed` holds the digits typed on it. Six
/// digits typed give the colour, returned (a seventh starts a new code); a tap off it closes it.
/// The keyboard's digits type on it too.
pub(crate) fn hex_pad(ctx: &egui::Context, look: &mut Look, typed: &mut Option<String>, row: Rect) -> Option<u32> {
    typed.as_ref()?;
    let screen = ctx.content_rect();
    let x = (row.left() - 12.0 - HEX_PAD.0).max(screen.left());
    let y = (row.center().y - HEX_PAD.1 / 2.0).clamp(screen.top(), (screen.bottom() - HEX_PAD.1).max(screen.top()));
    let pad = Rect::from_min_size(pos2(x, y), vec2(HEX_PAD.0, HEX_PAD.1));
    let mut key: Option<char> = None;
    let mut back = false;
    let mut close = false;
    egui::Area::new(egui::Id::unique("hex pad")).fixed_pos(screen.min).order(egui::Order::Tooltip).show(ctx, |ui| {
        // allocated, so the canvas under it takes no touch
        if ui.allocate_rect(screen, Sense::click_and_drag()).clicked() {
            close = true;
        }
        ui.interact(pad, ui.scope_id().with("pad"), Sense::click_and_drag());
        ui.painter().rect_filled(pad, 30, argb(HEX_PAD_FILL));
        ui.painter().rect_stroke(pad, 30, egui::Stroke::new(1.0, argb(HEX_PAD_EDGE)), egui::StrokeKind::Inside);
        let inner = pad.shrink(10.0);
        let rows = ["DEF", "ABC", "789", "456", "123"];
        for (j, keys) in rows.iter().enumerate() {
            for (i, c) in keys.chars().enumerate() {
                let rect = Rect::from_min_size(inner.min + vec2(81.0 * i as f32, 54.0 * j as f32), vec2(77.0, 50.0));
                if hex_key(ui, rect, ("hex key", c)) {
                    key = Some(c);
                }
                let ink = argb(HEX_KEY_INK);
                text(ui.painter(), rect.center(), Align2::CENTER_CENTER, &c.to_string(), 21.0, Weight::Regular, ink);
            }
        }
        let last = inner.top() + 54.0 * 5.0;
        let zero = Rect::from_min_size(pos2(inner.left(), last), vec2(158.0, 50.0));
        if hex_key(ui, zero, ("hex key", '0')) {
            key = Some('0');
        }
        text(ui.painter(), zero.center(), Align2::CENTER_CENTER, "0", 21.0, Weight::Regular, argb(HEX_KEY_INK));
        let backspace = Rect::from_min_size(pos2(inner.left() + 162.0, last), vec2(77.0, 50.0));
        back = hex_key(ui, backspace, "hex back");
        look.icon(ui, &icons::BACKSPACE, backspace.center(), 24.0, argb(HEX_BACK_INK));
    });
    ctx.input(|i| {
        for e in &i.events {
            match e {
                egui::Event::Text(t) => {
                    key = t.chars().find(char::is_ascii_hexdigit).map(|c| c.to_ascii_uppercase()).or(key)
                }
                egui::Event::Key { key: egui::Key::Backspace, pressed: true, .. } => back = true,
                egui::Event::Key { key: egui::Key::Enter, pressed: true, .. } => close = true,
                _ => {}
            }
        }
    });
    close |= crate::ui::escape(ctx);
    if close {
        *typed = None;
        return None;
    }
    let code = typed.as_mut()?;
    if back {
        code.pop();
    }
    let c = key?;
    if code.len() >= 6 {
        code.clear();
    }
    code.push(c);
    if code.len() == 6 { u32::from_str_radix(code, 16).ok() } else { None }
}

impl Colours {
    /// The hex keypad or discrete atlas receives keys, not canvas shortcuts.
    pub fn takes_keys(&self) -> bool {
        self.palette_note.is_some()
            || self.renaming_palette.is_some()
            || self.mode == Mode::Munsell
            || self.mode == Mode::Harmony && self.pickers.reference_lab.open
            || self.mode == Mode::Value && self.hex.is_some()
    }

    /// A menu of the panel's is up: a press elsewhere only closes it.
    pub fn modal(&self) -> bool {
        self.palette_note.is_some()
            || self.palette_menu.is_open()
            || self.new_palette_menu.is_open()
            || self.swatch_menu.is_open()
            || self.short_menu.is_open()
            || self.harmony_menu.is_open()
            || self.model_menu.is_open()
            || self.classic_menu.is_open()
            // The atlas itself is a page, not a modal child-menu. Outside
            // clicks and Escape close the normal color panel as before.
            || self.mode == Mode::Value && self.hex.is_some()
    }

    /// Palettes: the Compact/Cards switch, then every palette as a card, the default ticked: its
    /// name (tapped, renamed in place), its menu, and its swatches as a grid or as named tiles.
    fn palettes_view(
        &mut self,
        ui: &mut Ui,
        look: &mut Look,
        session: &CanvasSession,
        body: Rect,
        top: f32,
        list_height: f32,
    ) {
        let switch = Rect::from_min_size(pos2(body.left() + 8.5, top), vec2(body.width() - 17.0, 36.0));
        ui.painter().rect_filled(switch, 9, argb(SET_CELL));
        let inner = switch.shrink(2.0);
        let half = inner.width() / 2.0;
        for (k, (icon, label)) in
            [(&icons::CARD_COMPACT, "Compact"), (&icons::CARD_STACK, "Cards")].into_iter().enumerate()
        {
            let cards = k == 1;
            let on = self.palette_cards == cards;
            let cell =
                Rect::from_min_size(pos2(inner.left() + half * k as f32, inner.top()), vec2(half, inner.height()));
            if on {
                ui.painter().rect_filled(cell, 7, argb(pc::ACCENT));
            }
            let ink = if on { Color32::WHITE } else { argb(PANEL_TITLE) };
            let weight = if on { Weight::SemiBold } else { Weight::Regular };
            let words = crate::look::layout_no_wrap(ui.painter(), label.into(), weight.font(15.0), ink).size().x;
            let left = cell.center().x - (21.0 + 6.0 + words) / 2.0;
            look.icon(ui, icon, pos2(left + 10.5, cell.center().y), 21.0, ink);
            text(ui.painter(), pos2(left + 27.0, cell.center().y), Align2::LEFT_CENTER, label, 15.0, weight, ink);
            if ui.interact(cell, ui.scope_id().with(("palette view", k)), Sense::click()).clicked() {
                self.palette_cards = cards;
            }
        }
        let list = Rect::from_min_size(pos2(body.left(), switch.bottom() + 8.0), vec2(body.width(), list_height));
        let palettes = self.palettes.list();
        let default = self.palettes.default_palette();
        let pad = if self.palette_cards { 8.0 } else { 8.5 };
        ui.scope_builder(UiBuilder::new().max_rect(list), |ui| {
            ScrollArea::vertical()
                .id_salt("palettes")
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                    for (i, p) in palettes.iter().enumerate() {
                        let filled = palette_card_filled(&p.colors, self.palette_cards);
                        let body_height = if self.palette_cards {
                            filled.len().div_ceil(3) as f32 * PALETTE_TILE
                        } else {
                            36.0 * 3.0
                        };
                        let (outer, _) = ui.allocate_exact_size(vec2(list.width(), 44.0 + body_height), Sense::hover());
                        let card = outer.shrink2(vec2(pad, 0.0));
                        self.palette_card(ui, look, session, i as u32, p, &filled, card, i as u32 == default);
                        ui.add_space(8.0);
                    }
                });
        });
    }

    /// One palette's card at `card`.
    #[allow(clippy::too_many_arguments)]
    fn palette_card(
        &mut self,
        ui: &mut Ui,
        look: &mut Look,
        session: &CanvasSession,
        i: u32,
        p: &menrva_core::PaletteInfo,
        filled: &[(usize, u32)],
        card: Rect,
        default: bool,
    ) {
        self.palette_card_with_name_job(ui, look, session, i, p, filled, card, default, palette_tile_name_job);
    }

    #[allow(clippy::too_many_arguments)]
    fn palette_card_with_name_job(
        &mut self,
        ui: &mut Ui,
        look: &mut Look,
        session: &CanvasSession,
        i: u32,
        p: &menrva_core::PaletteInfo,
        filled: &[(usize, u32)],
        card: Rect,
        default: bool,
        name_job: impl Fn(String, Color32) -> egui::text::LayoutJob,
    ) {
        let painter = ui.painter_at(card);
        painter.rect_filled(card, 12, argb(SET_CELL));
        let ink = argb(PANEL_TITLE);
        let mid = card.top() + 22.0;
        if default {
            let disc = pos2(card.left() + 11.5 + 10.0, mid);
            painter.circle_filled(disc, 10.0, argb(pc::ACCENT));
            look.icon(ui, &icons::TICK, disc, 14.0, Color32::WHITE);
        }
        let name_left = card.left() + if default { 11.5 + 20.0 + 4.0 } else { 12.0 };
        let more = Rect::from_min_size(pos2(card.right() - 8.5 - 30.0, card.top()), vec2(30.0, 44.0));
        self.palette_name_field(ui, &painter, i, p, pos2(name_left, mid), more, 14.0, ink);
        look.icon(ui, &icons::MORE, more.center(), 20.0, ink);
        if ui.interact(more, ui.scope_id().with(("palette more", i)), Sense::click()).clicked() {
            self.palette_menu_for = Some((i, more));
            self.palette_menu.open();
        }
        let below = Rect::from_min_max(pos2(card.left(), card.top() + 44.0), card.max);
        if self.palette_cards {
            // named tiles, three across; dark lettering on bright colours
            for (k, &(slot, rgb)) in filled.iter().enumerate() {
                let tile = Rect::from_min_size(
                    below.min + vec2(PALETTE_TILE * (k % 3) as f32, PALETTE_TILE * (k / 3) as f32),
                    vec2(PALETTE_TILE, PALETTE_TILE),
                );
                let bottom_corners = k / 3 == (filled.len() - 1) / 3;
                let corner = |on: bool| if on { 12 } else { 0 };
                let corners = egui::CornerRadius {
                    nw: 0,
                    ne: 0,
                    sw: corner(bottom_corners && k % 3 == 0),
                    se: corner(bottom_corners && (k % 3 == 2 || k + 1 == filled.len())),
                };
                painter.rect_filled(tile, corners, srgb(of_hex(rgb)));
                let bright = rgb_to_hsv(of_hex(rgb))[2] >= 0.85;
                let lettering = if bright { Color32::BLACK } else { Color32::WHITE };
                let job = name_job(menrva_core::colour_name(rgb), lettering);
                let galley = crate::look::layout_job(&painter, job);
                // its baseline 11.5 above the bottom, as measured
                crate::look::draw_layout(
                    &painter,
                    pos2(tile.left() + 8.0, tile.bottom() - 8.0 - galley.size().y),
                    galley,
                    lettering,
                );
                self.swatch_touch(ui, session, tile, i, &p.name, slot, Some(rgb));
            }
        } else {
            compact_palette_grid(ui, below, &p.colors, |cell, slot, rgb| {
                self.swatch_touch(ui, session, cell, i, &p.name, slot, rgb);
            });
        }
    }

    /// A palette's swatch at `rect`: tapped, its colour is painted with (an empty one keeps the
    /// current colour); held, its menu opens.
    #[allow(clippy::too_many_arguments)]
    fn swatch_touch(
        &mut self,
        ui: &Ui,
        session: &CanvasSession,
        rect: Rect,
        palette: u32,
        name: &str,
        slot: usize,
        rgb: Option<u32>,
    ) {
        let response =
            ui.interact(rect, palette_swatch_id(ui, "palette list", palette, name, slot, rgb), Sense::click());
        palette_swatch_access(ui, &response, name, slot, rgb, true);
        let held = self.swatch_press.is_some_and(|(p, s, _, done)| p == palette && s == slot && done);
        if response.is_pointer_button_down_on() && rgb.is_some() {
            let (p, s, since, done) =
                self.swatch_press.get_or_insert((palette, slot, std::time::Instant::now(), false));
            if (*p, *s) == (palette, slot) && !*done {
                let t = since.elapsed();
                if t >= SWATCH_HOLD {
                    *done = true;
                    self.hold_swatch(palette, slot as u32, rect);
                } else {
                    ui.ctx().request_repaint_after(SWATCH_HOLD - t);
                }
            }
        }
        if response.clicked() && !held {
            match rgb {
                Some(c) => self.set_rgb(session, c),
                None => self.fill_palette_slot(ui, &response, "palette list", palette, name, slot),
            }
        }
        if !response.is_pointer_button_down_on()
            && self.swatch_press.is_some_and(|(p, s, _, _)| p == palette && s == slot)
        {
            self.swatch_press = None;
        }
    }

    /// A keyboard user who fills an empty cell keeps focus on that same
    /// admitted cell, not an old empty-widget ID or a different palette.
    fn fill_palette_slot(
        &mut self,
        ui: &Ui,
        response: &egui::Response,
        view: &'static str,
        palette: u32,
        name: &str,
        slot: usize,
    ) {
        let rgb = to_hex(self.rgb());
        self.palettes.set_swatch(palette, slot as u32, Some(rgb));
        if response.has_focus()
            && self
                .palettes
                .list()
                .get(palette as usize)
                .is_some_and(|p| p.name == name && p.colors.get(slot) == Some(&Some(rgb)))
        {
            ui.memory_mut(|m| m.request_focus(palette_swatch_id(ui, view, palette, name, slot, Some(rgb))));
        }
    }

    fn begin_palette_rename(&mut self, i: u32) {
        if let Some(p) = self.palettes.list().get(i as usize) {
            self.renaming_palette = Some((i, p.name.clone(), false, p.name.clone()));
        }
    }

    /// Shared actual inline name field for both docked and floating cards.
    fn palette_name_field(
        &mut self,
        ui: &mut Ui,
        painter: &egui::Painter,
        i: u32,
        p: &menrva_core::PaletteInfo,
        at: Pos2,
        more: Rect,
        size: f32,
        ink: Color32,
    ) {
        if let Some((_, typed, focused, initial)) = self.renaming_palette.as_mut().filter(|(r, _, _, _)| *r == i) {
            let field = Rect::from_min_max(pos2(at.x, at.y - 10.0), pos2(more.left() - 4.0, at.y + 10.0));
            let mut output = egui::TextEdit::singleline(typed)
                .font(Weight::Regular.font(size))
                .text_color(ink)
                .frame(egui::Frame::NONE)
                .margin(vec2(0.0, 0.0))
                .desired_width(field.width())
                .show(&mut ui.new_child(UiBuilder::new().max_rect(field)));
            if !*focused {
                output.response.request_focus();
                let all = egui::text::CCursorRange::two(
                    egui::text::CCursor::new(0),
                    egui::text::CCursor::new(typed.chars().count()),
                );
                output.state.cursor.set_char_range(Some(all));
                output.state.store(ui.ctx(), output.response.id);
                *focused = true;
            } else if output.response.lost_focus() {
                let name = typed.clone();
                let edited = name.trim() != initial.trim();
                self.renaming_palette = None;
                if edited {
                    self.palettes.rename(i, name);
                }
            }
        } else {
            let shown = text(painter, at, Align2::LEFT_CENTER, &p.name, size, Weight::SemiBold, ink);
            // a tap on the name renames it in place
            if ui.interact(shown, ui.scope_id().with(("palette name", i)), Sense::click()).clicked() {
                self.begin_palette_rename(i);
            }
        }
    }

    /// A palette's menu, left of its button: Set as active (unless it is), Rename, Duplicate, Share;
    /// Delete (unless it is the only one).
    fn palette_menu(&mut self, ctx: &egui::Context, look: &mut Look, backdrops: &mut Vec<f32>) {
        if self.palette_note.is_some() {
            self.palette_note_dialog(ctx);
            return;
        }
        let Some((i, button)) = self.palette_menu_for else { return };
        let ink = crate::menu::INK;
        let mut entries = Vec::new();
        if self.palettes.default_palette() != i {
            entries.push(crate::menu::Entry::Item(
                &icons::MENU_CHECK_CIRCLE,
                menrva_core::message!("Set as active"),
                ink,
            ));
        }
        entries.push(crate::menu::Entry::Item(&icons::MENU_RENAME, menrva_core::message!("Rename"), ink));
        entries.push(crate::menu::Entry::Item(&icons::MENU_DUPLICATE, menrva_core::message!("Duplicate"), ink));
        entries.push(crate::menu::Entry::Item(&icons::MENU_RENAME, menrva_core::message!("Palette notes"), ink));
        entries.push(crate::menu::Entry::Item(&icons::MENU_SHARE, menrva_core::message!("Share"), ink));
        if self.palettes.list().len() > 1 {
            entries.push(crate::menu::DIVIDER);
            entries.push(crate::menu::Entry::Item(
                &icons::MENU_TRASH,
                menrva_core::message!("Delete"),
                crate::menu::DANGER,
            ));
        }
        let size = vec2(crate::menu::LIBRARY_WIDTH, crate::menu::entries_height(&entries));
        let rect = Rect::from_min_size(pos2(button.left() - 5.0 - size.x, button.top() + 25.0), size);
        let mut tapped = None;
        self.palette_menu.show(
            ctx,
            "palette menu",
            rect,
            rect.right_top(),
            crate::menu::OVER_A_PANEL,
            backdrops,
            |ui| {
                tapped = crate::menu::entries(ui, look, rect, &entries);
            },
        );
        let Some(crate::menu::Entry::Item(_, label, _)) = tapped.and_then(|t| entries.get(t)) else { return };
        self.palette_menu.close();
        match *label {
            "Set as active" => self.palettes.choose_default(i),
            "Rename" => {
                self.begin_palette_rename(i);
                ctx.request_repaint();
            }
            "Duplicate" => self.palettes.duplicate(i),
            "Palette notes" => {
                self.begin_palette_note(i);
                ctx.request_repaint();
            }
            "Share" => {
                let name = self.palettes.list().get(i as usize).map(|p| p.name.clone()).unwrap_or_default();
                if let Some(bytes) = self.palettes.swatches_file(i) {
                    crate::files::save_file(&bytes, &name, "swatches", tr("Palette"));
                }
            }
            "Delete" => self.palettes.delete(i),
            _ => {}
        }
    }

    fn begin_palette_note(&mut self, index: u32) {
        if let Some(draft) = self.palettes.note_draft(index) {
            let text = draft.note().to_owned();
            self.palette_note = Some(PaletteNoteEditor { draft, text, failed: false });
        }
    }
    fn save_palette_note(&mut self) {
        let Some(editor) = self.palette_note.as_mut() else { return };
        if self.palettes.commit_note(&editor.draft, &editor.text) {
            self.palette_note = None;
        } else {
            editor.failed = true; // Keep the user's unsaved text visible and copyable.
        }
    }
    fn palette_note_dialog(&mut self, ctx: &egui::Context) {
        let Some(editor) = self.palette_note.as_mut() else { return };
        let response = egui::Modal::new(egui::Id::unique("palette notes")).show(ctx, |ui| {
            ui.set_min_width(260.0);
            ui.set_max_width(420.0);
            ui.heading(tr("Palette notes"));
            ui.label(editor.draft.name());
            ui.label(tr("Local notes are not included in shared swatches."));
            ui.add(
                egui::TextEdit::multiline(&mut editor.text)
                    .desired_width(320.0)
                    .desired_rows(5)
                    .char_limit(Palettes::NOTE_CHARS_MAX),
            );
            if editor.failed {
                ui.label(tr("The palette changed, or the notes are invalid. Copy your text if needed and reopen."));
            }
            ui.horizontal(|ui| {
                let cancel = ui.button(tr("Cancel")).clicked();
                let save = ui.button(tr("Save")).clicked();
                (cancel, save)
            })
            .inner
        });
        let (cancel, save) = response.inner;
        if save {
            self.save_palette_note();
        } else if cancel || response.should_close() {
            self.palette_note = None; // Escape or outside click never writes.
        }
    }

    /// The swatch at `rect` was held: its menu opens.
    fn hold_swatch(&mut self, palette: u32, slot: u32, rect: Rect) {
        self.swatch_menu_for = Some((palette, slot, rect));
        self.swatch_menu.open();
    }

    /// A held swatch's menu, over it and kept to the window: the colour in use put there in its
    /// place, or the swatch cleared.
    fn swatch_menu(&mut self, ctx: &egui::Context, look: &mut Look, backdrops: &mut Vec<f32>) {
        let Some((palette, slot, swatch)) = self.swatch_menu_for else { return };
        let entries = [
            crate::menu::Entry::Item(
                &icons::MENU_CHECK_CIRCLE,
                menrva_core::message!("Set to current color"),
                crate::menu::INK,
            ),
            crate::menu::Entry::Item(&icons::MENU_TRASH, menrva_core::message!("Clear"), crate::menu::DANGER),
        ];
        let size = vec2(crate::menu::LIBRARY_WIDTH, crate::menu::entries_height(&entries));
        let window = panel::to_window(ctx).inverse().mul_rect(ctx.content_rect());
        let left = (swatch.center().x - size.x / 2.0).min(window.right() - size.x).max(window.left());
        let rect = Rect::from_min_size(pos2(left, (swatch.top() - size.y).max(window.top())), size);
        let mut tapped = None;
        self.swatch_menu.show(
            ctx,
            "swatch menu", // i18n: literal
            rect,
            pos2(swatch.center().x, rect.bottom()),
            crate::menu::OVER_A_PANEL,
            backdrops,
            |ui| {
                tapped = crate::menu::entries(ui, look, rect, &entries);
            },
        );
        let Some(i) = tapped else { return };
        self.swatch_menu.close();
        self.palettes.set_swatch(palette, slot, (i == 0).then(|| to_hex(self.rgb())));
    }

    /// The palettes' plus menu, hanging below it, their right edges in line: a new palette, one from
    /// a file (a palette's, or a picture's colours) or a picture, and the example palettes back.
    /// (Taking a photo for one is the tablet's.)
    fn new_palette_menu(&mut self, ctx: &egui::Context, look: &mut Look, backdrops: &mut Vec<f32>) {
        let ink = crate::menu::INK;
        let entries = [
            crate::menu::Entry::Item(&MENU_GRID, menrva_core::message!("Create new palette"), ink),
            crate::menu::Entry::Item(&icons::MENU_FOLDER, menrva_core::message!("New from file"), ink),
            crate::menu::Entry::Item(&icons::MENU_PHOTO, menrva_core::message!("New from photos"), ink),
            crate::menu::Entry::Item(&icons::MENU_PHOTO, menrva_core::message!("Perceptual image palette"), ink),
            crate::menu::DIVIDER,
            crate::menu::Entry::Item(&icons::MENU_RESTORE, menrva_core::message!("Restore example palettes"), ink),
        ];
        let plus = self.new_palette_button;
        let size = vec2(crate::menu::LIBRARY_WIDTH, crate::menu::entries_height(&entries));
        let rect = Rect::from_min_size(pos2(plus.left() - size.x, plus.bottom()), size);
        let mut tapped = None;
        self.new_palette_menu.show(
            ctx,
            "new palette menu",
            rect,
            rect.right_top(),
            crate::menu::OVER_A_PANEL,
            backdrops,
            |ui| {
                tapped = crate::menu::entries(ui, look, rect, &entries);
            },
        );
        let Some(i) = tapped else { return };
        self.new_palette_menu.close();
        match i {
            0 => self.palettes.add(),
            1 => {
                let Some((bytes, name)) = crate::files::pick_file(tr("New palette from a file")) else { return };
                if !self.palettes.import_file(bytes.clone(), Some(name)) {
                    self.palette_from_picture(&bytes);
                }
            }
            2 => {
                let Some((bytes, _)) = crate::files::pick_file(tr("New palette from a picture")) else { return };
                self.palette_from_picture(&bytes);
            }
            3 => {
                let Some((bytes, _)) = crate::files::pick_file(tr("Perceptual image palette")) else { return };
                self.palette_from_picture_perceptual(&bytes);
            }
            _ => self.palettes.restore_examples(),
        }
    }

    fn palette_from_picture_perceptual(&mut self, bytes: &[u8]) {
        let pixels = match crate::files::picture_pixels_bounded(bytes) {
            Ok(pixels) => pixels,
            Err(reason) => {
                crate::files::say(&reason);
                return;
            }
        };
        if !self.palettes.add_from_pixels_perceptual(&pixels) {
            crate::files::say(tr("No visible colors were found."));
        }
    }

    /// A palette of a picture's main colours (a PNG's), light to dark, added at the end.
    fn palette_from_picture(&mut self, bytes: &[u8]) {
        let Some(pixels) = crate::files::picture_pixels(bytes) else {
            crate::files::say(tr("This picture can't be read."));
            return;
        };
        if !self.palettes.add_from_pixels(pixels) {
            crate::files::say(tr("This picture can't be read."));
        }
    }
}

/// A key of the hex keypad at `rect`, lighter while held; true when tapped.
fn hex_key(ui: &Ui, rect: Rect, id: impl std::hash::Hash + std::fmt::Debug) -> bool {
    let response = ui.interact(rect, ui.scope_id().with(id), Sense::click());
    let fill = if response.is_pointer_button_down_on() { HEX_KEY_HELD } else { HEX_KEY_FILL };
    ui.painter().rect_filled(rect, 21, argb(fill));
    response.clicked()
}

/// A slider row (36 tall): a 4 tall track through `colours` and a pill showing the colour under
/// it; a press anywhere on the row moves the pill there. Returns the value set, while held.
pub(crate) fn slider_row(
    ui: &Ui,
    rect: Rect,
    id: impl std::hash::Hash + std::fmt::Debug,
    value: f32,
    colours: &[Color32],
) -> Option<f32> {
    slider_row_stepped(ui, rect, id, value, colours, None)
}

/// How far in from either end of a slider a click steps it, while a plugin has them step.
const STEP_END: f32 = 18.0;

enum SliderStep {
    Hue(f32),
    Linear(f32),
}

impl SliderStep {
    fn position(self, value: f32, side: f32) -> f32 {
        match self {
            // A degree is a hue interval. The displayed track is not linear in hue.
            Self::Hue(h) => hue_position(HueControl::Slider, (h + side / 360.0).clamp(0.0, 1.0)),
            Self::Linear(unit) => (value + side * unit).clamp(0.0, 1.0),
        }
    }
}

/// [`slider_row`], stepping by one channel unit at a click within [`STEP_END`] of either
/// end, while a plugin has the sliders step: a drag from anywhere, or a click between, goes where it
/// is.
fn slider_row_stepped(
    ui: &Ui,
    rect: Rect,
    id: impl std::hash::Hash + std::fmt::Debug,
    value: f32,
    colours: &[Color32],
    step: Option<SliderStep>,
) -> Option<f32> {
    let response = ui.interact(rect, ui.scope_id().with(id), Sense::click_and_drag());
    let y = rect.center().y;
    let track = Rect::from_min_max(pos2(rect.left(), y - 2.0), pos2(rect.right(), y + 2.0));
    gradient(ui.painter(), track, colours);
    let pill = vec2(16.0, 10.0);
    let x = crate::panel::within(
        rect.left() + value * rect.width(),
        rect.left() + pill.x / 2.0,
        rect.right() - pill.x / 2.0,
    );
    ui.painter().rect_filled(Rect::from_center_size(pos2(x, y), pill), pill.y / 2.0, colour_along(colours, value));
    let p = response.interact_pointer_pos()?;
    if let Some(unit) = step {
        let from = ui.input(|i| i.pointer.press_origin()).unwrap_or(p);
        let side = if from.x < rect.left() + STEP_END {
            -1.0
        } else if from.x > rect.right() - STEP_END {
            1.0
        } else {
            0.0
        };
        if side != 0.0 && !response.dragged() {
            // pressed at an end: a step as it is let go, nothing until then
            return response.clicked().then(|| unit.position(value, side));
        }
    }
    Some(((p.x - rect.left()) / rect.width()).clamp(0.0, 1.0))
}

/// A horizontal gradient through evenly spaced `colours` across `rect` (its ends rounded), mixed as
/// the colours are written, not as light.
fn gradient(painter: &egui::Painter, rect: Rect, colours: &[Color32]) {
    let (Some(&first), Some(&last)) = (colours.first(), colours.last()) else { return };
    let r = rect.height() / 2.0;
    painter.circle_filled(pos2(rect.left() + r, rect.center().y), r, first);
    painter.circle_filled(pos2(rect.right() - r, rect.center().y), r, last);
    let inner = rect.shrink2(vec2(r, 0.0));
    let steps = 64;
    let mut mesh = egui::Mesh::default();
    for k in 0..=steps {
        let t = k as f32 / steps as f32;
        let x = inner.left() + inner.width() * t;
        let c = colour_along(colours, t);
        mesh.colored_vertex(pos2(x, rect.top()), c);
        mesh.colored_vertex(pos2(x, rect.bottom()), c);
        if k > 0 {
            let i = (k * 2) as u32;
            mesh.add_triangle(i - 2, i - 1, i);
            mesh.add_triangle(i - 1, i, i + 1);
        }
    }
    painter.add(egui::Shape::mesh(mesh));
}

/// The colour `t` (0..1) along evenly spaced `colours`, mixed as they are written.
fn colour_along(colours: &[Color32], t: f32) -> Color32 {
    let n = colours.len();
    if n == 0 {
        return Color32::TRANSPARENT;
    }
    let p = t.clamp(0.0, 1.0) * (n - 1) as f32;
    let i = (p as usize).min(n.saturating_sub(2));
    let (Some(a), Some(b)) = (colours.get(i), colours.get((i + 1).min(n - 1))) else { return Color32::TRANSPARENT };
    let f = p - i as f32;
    let mix = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * f).round() as u8;
    Color32::from_rgb(mix(a.r(), b.r()), mix(a.g(), b.g()), mix(a.b(), b.b()))
}

pub(crate) fn rgb_of(r: u32, g: u32, b: u32) -> Color32 {
    Color32::from_rgb(r as u8, g as u8, b as u8)
}

/// Classic's square for `hue`, `side` pixels: white to the pure hue across, darkening to black
/// down, mixed as written.
fn square_image(hue: f32, side: usize) -> egui::ColorImage {
    let pure = srgb(hsv_to_rgb([hue, 1.0, 1.0]));
    let mut pixels = vec![Color32::BLACK; side * side];
    let step = (side.max(2) - 1) as f32;
    for (k, px) in pixels.iter_mut().enumerate() {
        let (x, y) = ((k % side) as f32 / step, (k / side) as f32 / step);
        let across = colour_along(&[Color32::WHITE, pure], x);
        let dark = 1.0 - y;
        let shade = |c: u8| (f32::from(c) * dark).round() as u8;
        *px = Color32::from_rgb(shade(across.r()), shade(across.g()), shade(across.b()));
    }
    egui::ColorImage::new([side, side], pixels)
}

/// A picker's picture from the core (premultiplied RGBA, square) as an image.
fn picture_image(rgba: &[u8]) -> egui::ColorImage {
    let side = ((rgba.len() / 4) as f64).sqrt() as usize;
    egui::ColorImage::from_rgba_premultiplied([side, side], rgba.get(..side * side * 4).unwrap_or_default())
}

/// Classic's square for a model other than HSB (the core's: small, as a hue drag redraws it every
/// frame), saturation across and the model's third channel up.
fn model_square_image(model: ColourModel, hue: f32, side: usize) -> egui::ColorImage {
    picture_image(&model.square_picture(hue, side as u32))
}

/// Classic's three sliders in `model` at `coords` (the core's): where each stands, and the colours
/// along it.
fn classic_tracks(model: ColourModel, coords: [f32; 3]) -> [(f32, Vec<Color32>); 3] {
    model.tracks(coords).map(|t| (t.place, t.colours.into_iter().map(|c| srgb(of_hex(c))).collect()))
}

/// A concrete swatch owner, including its current slot content. A focus
/// for an old palette/index or changed swatch cannot select a new value.
/// The Compact/Cards presentations share the same slot identity.
fn palette_swatch_id(ui: &Ui, view: &'static str, palette: u32, name: &str, slot: usize, rgb: Option<u32>) -> egui::Id {
    ui.scope_id().with(("palette swatch", view, palette, name, slot, rgb))
}

fn palette_swatch_label(name: &str, slot: usize, rgb: Option<u32>) -> String {
    match rgb {
        Some(rgb) => menrva_core::trf(
            "Palette {0}, slot {1}: #{2}",
            &[("0", &name), ("1", &(slot + 1)), ("2", &format!("{:06X}", rgb & 0xFF_FFFF))],
        ),
        None => {
            menrva_core::trf("Palette {0}, slot {1}: Empty; place current color", &[("0", &name), ("1", &(slot + 1))])
        }
    }
}

/// Only named Cards need the sparse, indexed projection. Compact draws
/// all thirty original slots, including empty ones, from the same snapshot.
fn palette_card_filled(colors: &[Option<u32>], cards: bool) -> Vec<(usize, u32)> {
    if !cards {
        return Vec::new();
    }
    let filled: Vec<_> = colors.iter().enumerate().filter_map(|(slot, c)| c.map(|c| (slot, c))).collect();
    #[cfg(test)]
    PALETTE_CARD_WORK.with(|work| {
        let [slots, entries, rows] = work.get();
        work.set([slots + colors.len(), entries + filled.len(), rows]);
    });
    filled
}

/// The ordinary Palette list's Compact card (distinct from the Compact
/// Colour picker). Borrow complete ten-slot rows, preserving the previous
/// whole-row omission for any malformed short snapshot. Paint all cells in
/// a row before registering their same ordered touch actions.
fn compact_palette_grid(ui: &Ui, below: Rect, colors: &[Option<u32>], mut visit: impl FnMut(Rect, usize, Option<u32>)) {
    for (row, part) in colors.as_chunks::<10>().0.iter().take(3).enumerate() {
        let line = Rect::from_min_size(pos2(below.left(), below.top() + 36.0 * row as f32), vec2(below.width(), 36.0));
        let corners = match row {
            0 => [8.0, 8.0, 0.0, 0.0],
            2 => [0.0, 0.0, 12.0, 12.0],
            _ => [0.0; 4],
        };
        #[cfg(test)]
        PALETTE_CARD_WORK.with(|work| {
            let [slots, entries, rows] = work.get();
            work.set([slots, entries, rows + 1]);
        });
        for (c, (cell, rgb)) in paint_fixed_row::<10>(ui, line, part, EMPTY_SLOT, corners, true).into_iter().enumerate()
        {
            visit(cell, row * 10 + c, rgb);
        }
    }
}

/// Move the already-localized, owned tile name into the exact one-section
/// layout. Appending it to an empty job copied its text buffer again.
fn palette_tile_name_job(name: String, lettering: Color32) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::single_section(
        name,
        egui::TextFormat {
            font_id: Weight::Regular.font(15.0),
            color: lettering,
            line_height: Some(17.0),
            ..Default::default()
        },
    );
    job.wrap.max_width = PALETTE_TILE - 16.0;
    job
}

/// The real swatch is the accessible button, not a second hit target.
/// Two contrasting in-cell lines remain distinguishable on black, white,
/// gray and saturated swatches; focus alone never chooses a color.
fn palette_swatch_access(ui: &Ui, response: &egui::Response, name: &str, slot: usize, rgb: Option<u32>, scroll: bool) {
    let label = || palette_swatch_label(name, slot, rgb);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, response.enabled(), label()));
    if scroll && response.gained_focus() {
        ui.scroll_to_rect(response.rect, None);
    }
    if response.has_focus() && ui.is_rect_visible(response.rect) {
        let rect = response.rect;
        ui.painter().rect_stroke(rect, 3, egui::Stroke::new(3.0, Color32::BLACK), egui::StrokeKind::Inside);
        ui.painter().rect_stroke(rect.shrink(1.0), 2, egui::Stroke::new(1.5, Color32::WHITE), egui::StrokeKind::Inside);
    }
    if response.hovered() {
        response.clone().on_hover_text(label());
    }
}

/// A row of equal swatches in `rect` (its corners rounded as given); returns the one tapped, with
/// its place.
fn swatch_row(
    ui: &Ui,
    rect: Rect,
    cells: &[Option<u32>],
    empty: impl Shade,
    [tl, tr, br, bl]: [f32; 4],
    id: impl std::hash::Hash + std::fmt::Debug,
) -> Option<(Option<u32>, usize)> {
    let mut tapped = None;
    for (i, (cell, c)) in paint_row(ui, rect, cells, empty, [tl, tr, br, bl]).into_iter().enumerate() {
        if ui.interact(cell, ui.scope_id().with((&id, i)), Sense::click()).clicked() {
            tapped = Some((c, i));
        }
    }
    tapped
}

/// Draws a row of equal swatches in `rect` (its corners rounded as given); returns each one's
/// place and colour.
pub(crate) fn paint_row(
    ui: &Ui,
    rect: Rect,
    cells: &[Option<u32>],
    empty: impl Shade,
    [tl, tr, br, bl]: [f32; 4],
) -> Vec<(Rect, Option<u32>)> {
    let n = cells.len().max(1);
    let w = rect.width() / n as f32;
    let mut placed = Vec::with_capacity(cells.len());
    for (i, c) in cells.iter().enumerate() {
        let cell = swatch_cell(rect, w, i);
        paint_swatch_cell(ui, cell, i == 0, i + 1 == n, *c, empty, [tl, tr, br, bl]);
        placed.push((cell, *c));
    }
    placed
}

fn swatch_cell(rect: Rect, width: f32, i: usize) -> Rect {
    Rect::from_min_size(pos2(rect.left() + width * i as f32, rect.top()), vec2(width, rect.height()))
}

fn paint_swatch_cell(
    ui: &Ui,
    cell: Rect,
    first: bool,
    last: bool,
    rgb: Option<u32>,
    empty: impl Shade,
    [tl, tr, br, bl]: [f32; 4],
) {
    let corners = egui::CornerRadius {
        nw: if first { tl as u8 } else { 0 },
        sw: if first { bl as u8 } else { 0 },
        ne: if last { tr as u8 } else { 0 },
        se: if last { br as u8 } else { 0 },
    };
    let fill = rgb.map_or(argb(empty), |rgb| srgb(of_hex(rgb)));
    // a hair over, so the cells meet without a seam
    ui.painter().rect_filled(cell.expand2(vec2(0.25, 0.0)), corners, fill);
}

/// Compact picker rows have exactly ten slots; no heap placement list.
/// Return identical hit rects even when the paint is already clipped, so
/// keyboard/accessibility focus and prior pointer ownership remain intact.
pub(crate) fn paint_fixed_row<const N: usize>(
    ui: &Ui,
    rect: Rect,
    cells: &[Option<u32>; N],
    empty: impl Shade,
    corners: [f32; 4],
    paint: bool,
) -> [(Rect, Option<u32>); N] {
    let n = N.max(1);
    let w = rect.width() / n as f32;
    let mut column = 0;
    cells.map(|rgb| {
        let cell = swatch_cell(rect, w, column);
        if paint {
            paint_swatch_cell(ui, cell, column == 0, column + 1 == n, rgb, empty, corners);
        }
        column += 1;
        (cell, rgb)
    })
}

/// A small hue-leaf silhouette: irregular chroma extent and value rows.
const MODE_MUNSELL: icons::Icon = icons::Icon {
    name: "mode-munsell",
    width: 40.0,
    height: 40.0,
    parts: &[icons::Part {
        d: "M8 10h6v6H8z M8 18h6v6H8z M16 18h6v6h-6z M24 18h6v6h-6z M8 26h6v6H8z M16 26h6v6h-6z",
        stroke: 0.0,
        fill: true,
        even_odd: false,
    }],
};
/// The modes, as their tabs list them.
pub(crate) const MODE_TABS: [(&icons::Icon, &str, Mode); 6] = [
    (&icons::MODE_DISC, "Disc", Mode::Disc),
    (&icons::MODE_CLASSIC, "Classic", Mode::Classic),
    (&icons::MODE_HARMONY, "Harmony", Mode::Harmony),
    (&icons::MODE_VALUE, "Value", Mode::Value),
    (&icons::MODE_PALETTES, "Palettes", Mode::Palettes),
    (&MODE_MUNSELL, "Munsell", Mode::Munsell),
];

/// The mode tabs: Disc, Classic, Harmony, Value and Palettes.
fn mode_tabs(ui: &Ui, look: &mut Look, rect: Rect, mode: Mode) -> Option<Mode> {
    let w = rect.width() / MODE_TABS.len() as f32;
    let mut chosen = None;
    for (i, (icon, label, m)) in MODE_TABS.into_iter().enumerate() {
        let selected = m == mode;
        let tab = Rect::from_min_size(pos2(rect.left() + w * i as f32, rect.top()), vec2(w, rect.height()));
        let response = ui.interact(tab, ui.scope_id().with(("mode tab", i)), Sense::click());
        response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, tr(label)));
        if response.clicked() {
            chosen = Some(m);
        }
        let x = rect.left() + w * (i as f32 + 0.5);
        // a 36 frame centred 27 down
        look.icon(
            ui,
            icon,
            pos2(x, rect.top() + 9.0 + 18.0),
            36.0,
            if selected { argb(pc::ACCENT) } else { argb(PANEL_TITLE) },
        );
        let ink = if selected { argb(pc::MENU_INK) } else { argb(PANEL_TITLE) };
        let at = pos2(x, rect.top() + 41.0);
        crate::look::text_in(ui.painter(), at, Align2::CENTER_TOP, tr(label), 13.0, Weight::Medium, ink, w - 4.0);
    }
    chosen
}

/// `hsv` set to `rgb` (0xRRGGBB); a grey keeps the hue it had.
pub(crate) fn take_rgb(hsv: &mut [f32; 3], rgb: u32) {
    let [h, s, v] = rgb_to_hsv(of_hex(rgb));
    *hsv = [if s > 0.0 { h } else { hsv[0] }, s, v];
}

/// `slot` set to `v`; whether that changed it.
pub(crate) fn set(slot: &mut f32, v: f32) -> bool {
    let changed = *slot != v;
    *slot = v;
    changed
}

/// The hue slider (its hues as the classic slider's); returns whether it changed `hsv`.
pub(crate) fn hue_slider(ui: &Ui, rect: Rect, id: &str, hsv: &mut [f32; 3]) -> bool {
    let hues: Vec<Color32> = SLIDER_HUES.iter().map(|h| srgb(hsv_to_rgb([h / 360.0, 1.0, 1.0]))).collect();
    slider_row(ui, rect, id, hue_position(HueControl::Slider, hsv[0]), &hues)
        .is_some_and(|v| set(&mut hsv[0], hue_at(HueControl::Slider, v)))
}

/// A colour knob: `fill` inside a thin white ring, over a soft shadow.
fn knob(ui: &Ui, at: Pos2, r: f32, fill: Color32) {
    knob_faded(ui, at, r, fill, 1.0);
}

/// [`knob`] at `alpha` (0..1).
fn knob_faded(ui: &Ui, at: Pos2, r: f32, fill: Color32, alpha: f32) {
    let shade = (0x59 as f32 * alpha).round() as u8;
    let shadow = egui::epaint::Shadow { offset: [0, 2], blur: 8, spread: 0, color: Color32::from_black_alpha(shade) };
    ui.painter().add(shadow.as_shape(Rect::from_center_size(at, vec2(r * 2.0, r * 2.0)), r));
    ui.painter().circle_filled(at, r, fill.gamma_multiply(alpha));
    ui.painter().circle_stroke(at, r - 0.6, egui::Stroke::new(1.2, Color32::WHITE.gamma_multiply(alpha)));
}

/// The hue ring, `side` pixels square (at `ppp` pixels a point), with soft edges, its hues as
/// `model` shows them at their purest.
fn ring_image(side: usize, ppp: f32, model: ColourModel) -> egui::ColorImage {
    let half = side as f32 / 2.0;
    let (inner, outer) = (RING_INNER * ppp, RING_OUTER * ppp);
    let mut pixels = vec![Color32::TRANSPARENT; side * side];
    for (k, px) in pixels.iter_mut().enumerate() {
        let (i, j) = ((k % side) as f32 + 0.5 - half, (k / side) as f32 + 0.5 - half);
        let r = i.hypot(j);
        let cover = ((r - inner + 0.5).clamp(0.0, 1.0) * (outer - r + 0.5).clamp(0.0, 1.0)).clamp(0.0, 1.0);
        if cover <= 0.0 {
            continue;
        }
        let turn = ((-j).atan2(i) / std::f32::consts::TAU + 1.0) % 1.0;
        *px = srgb(model.pure(model.ring_hue(turn))).gamma_multiply(cover);
    }
    egui::ColorImage::new([side, side], pixels)
}

/// A colour's sRGB values (0..1) as a colour to paint with.
pub fn srgb([r, g, b]: [f32; 3]) -> Color32 {
    let byte = |c: f32| (c.clamp(0.0, 1.0) * 255.0).round() as u8;
    Color32::from_rgb(byte(r), byte(g), byte(b))
}

pub fn to_hex(rgb: [f32; 3]) -> u32 {
    let c = srgb(rgb);
    u32::from(c.r()) << 16 | u32::from(c.g()) << 8 | u32::from(c.b())
}

pub fn of_hex(v: u32) -> [f32; 3] {
    [16, 8, 0].map(|shift| ((v >> shift) & 0xff) as f32 / 255.0)
}

/// Hue, saturation and brightness (0..1) as sRGB values.
pub fn hsv_to_rgb([h, s, v]: [f32; 3]) -> [f32; 3] {
    let h = h.rem_euclid(1.0) * 6.0;
    let c = v * s;
    let x = c * (1.0 - (h % 2.0 - 1.0).abs());
    let (r, g, b) = match h as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = v - c;
    [r + m, g + m, b + m]
}

/// sRGB values as hue, saturation and brightness (0..1).
pub fn rgb_to_hsv([r, g, b]: [f32; 3]) -> [f32; 3] {
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    let h = if d <= 0.0 {
        0.0
    } else if max == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    [h / 6.0, if max > 0.0 { d / max } else { 0.0 }, max]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_active_palette_projection_matches_former_header_rows_and_activation() {
        use egui::{Event, Key, Modifiers, RawInput};
        use menrva_engine::palette::{self, Palette};
        struct Scratch(std::path::PathBuf);
        impl Drop for Scratch {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let tick = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let scratch =
            Scratch(std::env::temp_dir().join(format!("menrva-active-projection-{}-{tick}", std::process::id())));
        std::fs::create_dir(&scratch.0).unwrap();
        let rows = (0..256)
            .map(|i| Palette::new(format!("Artist row {i}"), [Some(0x123456 + i), None, Some(0x8A2090)]))
            .collect::<Vec<_>>();
        let index = 233u32;
        let open = |file: &str| {
            let path = scratch.0.join(file);
            std::fs::write(&path, palette::write_store(&rows, index as usize)).unwrap();
            Colours { palettes: Palettes::open(path.to_string_lossy().into_owned()), ..Colours::default() }
        };
        let (mut old, mut current) = (open("former.json"), open("current.json"));
        let (old_session, new_session) = (CanvasSession::new(16, 16), CanvasSession::new(16, 16));
        let (mut old_drop, mut new_drop) = (ColourDrop::default(), ColourDrop::default());
        let (old_ctx, new_ctx) = (egui::Context::default(), egui::Context::default());
        // Both contexts compare actual output at the same installed font state.
        crate::look::install_fonts_now(&old_ctx);
        crate::look::install_fonts_now(&new_ctx);
        old.set_rgb(&old_session, 0xC1358A);
        current.set_rgb(&new_session, 0xC1358A);
        let panel = Rect::from_min_size(pos2(100., 100.), vec2(PANEL_WIDTH, 180.));
        let draw = |ctx: &egui::Context,
                    colours: &mut Colours,
                    session: &CanvasSession,
                    drop: &mut ColourDrop,
                    old: bool,
                    time: f64,
                    events: Vec<Event>| {
            let mut ids = Vec::new();
            let mut output = ctx.clone().run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200., 830.))),
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ui| {
                    egui::Area::new(egui::Id::unique("active palette projection witness")).fixed_pos(panel.min).show(
                        ui.ctx(),
                        |ui| {
                            let index = colours.palettes.default_palette();
                            let has = if old {
                                (index as usize) < colours.palettes.list().len()
                            } else {
                                (index as usize) < colours.palettes.palette_count()
                            };
                            assert!(has);
                            let title = if old {
                                colours
                                    .palettes
                                    .list()
                                    .into_iter()
                                    .nth(index as usize)
                                    .map(|p| p.name)
                                    .unwrap_or_default()
                            } else {
                                colours.palette_name()
                            };
                            text(
                                ui.painter(),
                                panel.min + vec2(21., 13.),
                                Align2::LEFT_TOP,
                                &title,
                                14.,
                                Weight::SemiBold,
                                argb(PANEL_TITLE),
                            );
                            let y = panel.top() + 44.;
                            if old {
                                let index = colours.palettes.default_palette();
                                let (name, colors) = colours
                                    .palettes
                                    .list()
                                    .into_iter()
                                    .nth(index as usize)
                                    .map(|p| (p.name, p.colors))
                                    .unwrap_or_default();
                                colours.paint_palette_rows(ui, session, drop, panel, panel, y, index, &name, &colors);
                            } else {
                                colours.palette_rows(ui, session, drop, panel, panel, y);
                            }
                            let index = colours.palettes.default_palette();
                            let p = colours.palettes.list()[index as usize].clone();
                            ids.clear();
                            for slot in 0..2 {
                                ids.push(palette_swatch_id(ui, "active palette", index, &p.name, slot, p.colors[slot]));
                            }
                        },
                    );
                },
            );
            // This fixture observes actual painter commands; it has no screen painter.
            // Take both real sets before another context or any assertion can panic.
            let uploads = std::mem::take(&mut output.textures_delta.set);
            let frees = std::mem::take(&mut output.textures_delta.free);
            assert!(output.textures_delta.is_empty());
            (output, uploads, frees, ids)
        };
        let key = |key, pressed| {
            vec![Event::Key { key, physical_key: Some(key), pressed, repeat: false, modifiers: Modifiers::NONE }]
        };
        let mut time = 0.;
        let mut observed_upload = false;
        let mut frame = |old: &mut Colours, current: &mut Colours, events: Vec<Event>| {
            time += 1. / 60.;
            let (a, uploads_a, frees_a, ids_a) =
                draw(&old_ctx, old, &old_session, &mut old_drop, true, time, events.clone());
            let (b, uploads_b, frees_b, ids_b) =
                draw(&new_ctx, current, &new_session, &mut new_drop, false, time, events);
            observed_upload |= !uploads_a.is_empty();
            assert!(uploads_a == uploads_b, "actual palette texture upload commands");
            assert_eq!(frees_a, frees_b, "actual palette texture free commands");
            assert_eq!(ids_a, ids_b);
            assert_eq!(a.shapes, b.shapes, "actual active palette title, cell geometry and swatch focus art");
            assert_eq!(old.rgb(), current.rgb());
            assert_eq!(old_session.color(), new_session.color());
            (a, b, ids_a)
        };
        for _ in 0..3 {
            frame(&mut old, &mut current, vec![]);
        }
        let (_, _, ids) = frame(&mut old, &mut current, vec![]);
        old_ctx.memory_mut(|m| m.request_focus(ids[0]));
        new_ctx.memory_mut(|m| m.request_focus(ids[0]));
        frame(&mut old, &mut current, vec![]);
        frame(&mut old, &mut current, key(Key::Enter, true));
        frame(&mut old, &mut current, key(Key::Enter, false));
        let rgb = rows[index as usize].colors[0].unwrap();
        assert_eq!(to_hex(current.rgb()), rgb);
        assert_eq!(current.palettes.list(), old.palettes.list());
        assert_eq!(current.palettes.list()[index as usize].colors, rows[index as usize].colors);

        // An actual empty slot retains its activation and focus handoff.
        old_ctx.memory_mut(|m| m.request_focus(ids[1]));
        new_ctx.memory_mut(|m| m.request_focus(ids[1]));
        frame(&mut old, &mut current, vec![]);
        frame(&mut old, &mut current, key(Key::Space, true));
        frame(&mut old, &mut current, key(Key::Space, false));
        let (_, _, ids) = frame(&mut old, &mut current, vec![]);
        assert_eq!(new_ctx.memory(|m| m.focused()), Some(ids[1]));
        assert_eq!(current.palettes.list(), old.palettes.list());
        assert_eq!(current.palettes.list()[index as usize].colors[1], Some(rgb));
        // A real default change shows its current title and colors, never an old cache.
        old.palettes.choose_default(4);
        current.palettes.choose_default(4);
        frame(&mut old, &mut current, vec![]);
        assert_eq!(current.palette_name(), rows[4].name);
        assert!(observed_upload, "the egui painter emitted real texture uploads");
    }

    #[test]
    fn native_palette_list_compact_grid_borrows_slots_and_preserves_former_draw_hits_and_actions() {
        use egui::{Event, Key, Modifiers, RawInput};
        use menrva_engine::palette::{self, Palette};
        // Literal former Compact card's slot copy and per-row placement
        // vectors, with identical pre-existing paint callback and hit order.
        // The former sparse projection is compared separately below.
        fn former_grid(ui: &Ui, below: Rect, colors: &[Option<u32>], mut visit: impl FnMut(Rect, usize, Option<u32>)) {
            let cells: Vec<Option<u32>> = colors.iter().take(30).copied().collect();
            for row in 0..3 {
                let line =
                    Rect::from_min_size(pos2(below.left(), below.top() + 36.0 * row as f32), vec2(below.width(), 36.0));
                let corners = match row {
                    0 => [8.0, 8.0, 0.0, 0.0],
                    2 => [0.0, 0.0, 12.0, 12.0],
                    _ => [0.0; 4],
                };
                let part = cells.get(row * 10..row * 10 + 10).unwrap_or(&[]);
                for (c, (cell, rgb)) in paint_row(ui, line, part, EMPTY_SLOT, corners).into_iter().enumerate() {
                    visit(cell, row * 10 + c, rgb);
                }
            }
        }

        let below = Rect::from_min_size(pos2(101.25, 144.75), vec2(359.5, 108.));
        let colors = (0..40).map(|i| (i % 3 != 1).then_some(0x123456 + 0x101 * i)).collect::<Vec<_>>();
        let (a_ctx, b_ctx) = (egui::Context::default(), egui::Context::default());
        crate::look::install_fonts_now(&a_ctx);
        crate::look::install_fonts_now(&b_ctx);
        let geometry = |ctx: &egui::Context, colors: &[Option<u32>], old: bool| {
            let mut slots = Vec::new();
            let mut output = ctx.clone().run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000., 800.))),
                    ..Default::default()
                },
                |ui| {
                    slots.clear();
                    let place = |rect, slot, color| slots.push((rect, slot, color));
                    if old {
                        former_grid(ui, below, colors, place);
                    } else {
                        compact_palette_grid(ui, below, colors, place);
                    }
                },
            );
            // This fixture compares painter commands without a screen painter.
            let uploads = std::mem::take(&mut output.textures_delta.set);
            let frees = std::mem::take(&mut output.textures_delta.free);
            assert!(output.textures_delta.is_empty());
            (output, uploads, frees, slots)
        };
        for n in [0, 1, 9, 10, 12, 19, 20, 29, 30, 31, 40, 30] {
            let colors = &colors[..n];
            let old_filled = colors.iter().enumerate().filter_map(|(slot, c)| c.map(|c| (slot, c))).collect::<Vec<_>>();
            let compact = palette_card_filled(colors, false);
            assert!(compact.is_empty() && compact.capacity() == 0);
            assert_eq!(palette_card_filled(colors, true), old_filled, "named projection retains every original slot");
            let (a, uploads_a, frees_a, slots_a) = geometry(&a_ctx, colors, true);
            let (b, uploads_b, frees_b, slots_b) = geometry(&b_ctx, colors, false);
            assert!(uploads_a == uploads_b, "actual grid texture upload commands");
            assert_eq!(frees_a, frees_b, "actual grid texture free commands");
            assert_eq!(slots_a, slots_b, "all actual hit rectangles, colors and original slots");
            assert_eq!(slots_a.len(), n.min(30) / 10 * 10);
            assert_eq!(a.shapes, b.shapes);
            let a_jobs = a_ctx.tessellate(a.shapes, a.pixels_per_point);
            let b_jobs = b_ctx.tessellate(b.shapes, b.pixels_per_point);
            assert_eq!(a_jobs.len(), b_jobs.len());
            for (a, b) in a_jobs.iter().zip(&b_jobs) {
                assert_eq!(a.clip_rect, b.clip_rect);
                let (egui::epaint::Primitive::Mesh(a), egui::epaint::Primitive::Mesh(b)) = (&a.primitive, &b.primitive)
                else {
                    panic!("ordinary palette grid uses meshes");
                };
                assert_eq!(a.texture_id, b.texture_id);
                assert_eq!(a.indices, b.indices);
                assert_eq!(a.vertices, b.vertices);
            }
        }

        // Actual Palette list work, not just a call to a new helper. Three
        // full slot records with sparse contents; count each real egui pass.
        struct Scratch(std::path::PathBuf);
        impl Drop for Scratch {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let tick = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let scratch =
            Scratch(std::env::temp_dir().join(format!("menrva-palette-list-grid-{}-{tick}", std::process::id())));
        std::fs::create_dir(&scratch.0).unwrap();
        let authored = (0..3).map(|i| Palette::new(format!("Grid {i}"), colors.iter().copied())).collect::<Vec<_>>();
        let original = palette::write_store(&authored, 0);
        let open = |file: &str| {
            let path = scratch.0.join(file);
            std::fs::write(&path, &original).unwrap();
            Colours { palettes: Palettes::open(path.to_string_lossy().into_owned()), ..Default::default() }
        };
        let (mut former, mut current) = (open("former.json"), open("current.json"));
        let (former_session, current_session) = (CanvasSession::new(16, 16), CanvasSession::new(16, 16));
        former.set_rgb(&former_session, 0xC1358A);
        current.set_rgb(&current_session, 0xC1358A);
        let ctx = egui::Context::default();
        crate::look::install_fonts_now(&ctx);
        let mut look = Look::default();
        let body = Rect::from_min_size(pos2(80., 80.), vec2(PANEL_WIDTH, 600.));
        let visible_filled = authored.iter().map(|p| p.colors.iter().flatten().count()).sum::<usize>();
        let mut list_texture_observations = Vec::new();
        for cards in [false, false, true, true, false] {
            current.palette_cards = cards;
            PALETTE_CARD_WORK.with(|work| work.set([0; 3]));
            let mut passes = 0;
            let mut output = ctx.clone().run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000., 900.))),
                    ..Default::default()
                },
                |ui| {
                    passes += 1;
                    current.palettes_view(ui, &mut look, &current_session, body, body.top(), 500.);
                },
            );
            list_texture_observations.push((
                std::mem::take(&mut output.textures_delta.set),
                std::mem::take(&mut output.textures_delta.free),
            ));
            assert!(output.textures_delta.is_empty());
            assert!(passes > 0);
            let expected = if cards { [90 * passes, visible_filled * passes, 0] } else { [0, 0, 9 * passes] };
            assert_eq!(PALETTE_CARD_WORK.with(std::cell::Cell::get), expected);
        }
        assert_eq!(list_texture_observations.len(), 5);
        assert!(list_texture_observations.iter().any(|(uploads, _)| !uploads.is_empty()));
        assert_eq!(std::fs::read_to_string(scratch.0.join("current.json")).unwrap(), original);

        // Old and current native grid with the exact swatch action/identity
        // owner, not synthetic colour selection. Compare keyboard activation,
        // empty-cell placement, focus handoff and persisted current slot.
        let (a_ctx, b_ctx) = (egui::Context::default(), egui::Context::default());
        crate::look::install_fonts_now(&a_ctx);
        crate::look::install_fonts_now(&b_ctx);
        let draw = |ctx: &egui::Context, c: &mut Colours, session: &CanvasSession, old: bool, time, events| {
            let mut placed = Vec::new();
            let mut output = ctx.clone().run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000., 800.))),
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ui| {
                    egui::Area::new(egui::Id::unique("palette compact list rows")).fixed_pos(below.min).show(
                        ui.ctx(),
                        |ui| {
                            let p = c.palettes.list()[0].clone();
                            placed.clear();
                            let place = |rect, slot, rgb| {
                                placed.push((palette_swatch_id(ui, "palette list", 0, &p.name, slot, rgb), rect));
                                c.swatch_touch(ui, session, rect, 0, &p.name, slot, rgb);
                            };
                            if old {
                                former_grid(ui, below, &p.colors, place);
                            } else {
                                compact_palette_grid(ui, below, &p.colors, place);
                            }
                        },
                    );
                },
            );
            // This fixture compares painter commands without a screen painter.
            let uploads = std::mem::take(&mut output.textures_delta.set);
            let frees = std::mem::take(&mut output.textures_delta.free);
            assert!(output.textures_delta.is_empty());
            (output, uploads, frees, placed)
        };
        let mut time = 0.;
        let mut pair = |former: &mut Colours, current: &mut Colours, events: Vec<Event>| {
            time += 1. / 60.;
            let (a, uploads_a, frees_a, ids_a) = draw(&a_ctx, former, &former_session, true, time, events.clone());
            let (b, uploads_b, frees_b, ids_b) = draw(&b_ctx, current, &current_session, false, time, events);
            assert!(uploads_a == uploads_b, "actual palette grid action texture upload commands");
            assert_eq!(frees_a, frees_b, "actual palette grid action texture free commands");
            assert_eq!(ids_a, ids_b);
            assert_eq!(a.shapes, b.shapes);
            assert_eq!(former.rgb(), current.rgb());
            assert_eq!(former_session.color(), current_session.color());
            assert_eq!(former.palettes.list(), current.palettes.list());
            (a, b, ids_a)
        };
        let key = |key, pressed| {
            vec![Event::Key { key, physical_key: Some(key), pressed, repeat: false, modifiers: Modifiers::NONE }]
        };
        for _ in 0..3 {
            pair(&mut former, &mut current, vec![]);
        }
        let (_, _, ids) = pair(&mut former, &mut current, vec![]);
        assert_eq!(ids.len(), 30);
        for &(id, rect) in &ids {
            assert_eq!(a_ctx.read_response(id).unwrap().rect, rect);
            assert_eq!(b_ctx.read_response(id).unwrap().rect, rect);
        }
        a_ctx.memory_mut(|m| m.request_focus(ids[0].0));
        b_ctx.memory_mut(|m| m.request_focus(ids[0].0));
        pair(&mut former, &mut current, vec![]);
        let (a, b, _) = pair(&mut former, &mut current, key(Key::Enter, true));
        let rgb = authored[0].colors[0].unwrap();
        let label = palette_swatch_label(&authored[0].name, 0, Some(rgb));
        for output in [a, b] {
            assert!(output.platform_output.events.iter().any(|event| matches!(event, egui::output::OutputEvent::Clicked(info) if info.label.as_deref()==Some(label.as_str()))));
        }
        assert_eq!(to_hex(current.rgb()), rgb);
        pair(&mut former, &mut current, key(Key::Enter, false));
        a_ctx.memory_mut(|m| m.request_focus(ids[1].0));
        b_ctx.memory_mut(|m| m.request_focus(ids[1].0));
        pair(&mut former, &mut current, vec![]);
        pair(&mut former, &mut current, key(Key::Space, true));
        pair(&mut former, &mut current, key(Key::Space, false));
        let (_, _, after) = pair(&mut former, &mut current, vec![]);
        assert_eq!(current.palettes.list()[0].colors[1], Some(rgb));
        assert_eq!(a_ctx.memory(|m| m.focused()), Some(after[1].0));
        assert_eq!(b_ctx.memory(|m| m.focused()), Some(after[1].0));
        assert_ne!(after[1].0, ids[1].0);
        assert_eq!(after[1].1, ids[1].1);
        assert_eq!(
            std::fs::read(scratch.0.join("former.json")).unwrap(),
            std::fs::read(scratch.0.join("current.json")).unwrap()
        );
    }

    #[test]
    fn native_palette_named_tile_moves_localized_name_and_matches_former_layout_activation() {
        use egui::{Event, Key, Modifiers, RawInput};
        use menrva_engine::palette::{self, Palette};

        fn former_name_job(name: String, lettering: Color32) -> egui::text::LayoutJob {
            let mut job = egui::text::LayoutJob::default();
            job.append(
                &name,
                0.0,
                egui::TextFormat {
                    font_id: Weight::Regular.font(15.0),
                    color: lettering,
                    line_height: Some(17.0),
                    ..Default::default()
                },
            );
            job.wrap.max_width = PALETTE_TILE - 16.0;
            if !name.is_empty() {
                assert_ne!(job.text.as_ptr(), name.as_ptr(), "literal former append copies the still-owned name");
            }
            job
        }

        let values = [
            0x000000, 0x777777, 0xFFFFFF, 0xFF3300, 0xA011BB, 0x123456, 0xFFFF01, 0xFA8072, 0xFFFFEE, 0x354341,
            0x88FF77, 0x2342CC, 0x00FFFF, 0xFF00FF, 0x712311, 0x80A050, 0x969696, 0x004455, 0xFF8877, 0xABCD12,
            0xAABBCC, 0x333333, 0x004000, 0x403000, 0x6E6D81, 0x204050, 0xC1358A, 0xF0C020, 0x840180, 0xE1D0C0,
        ];
        for name in values.into_iter().map(menrva_core::colour_name).chain([
            String::new(),
            "Étiquette à deux mots très longue".into(),
            "رمادي داكن".into(),
            "深い紫".into(),
        ]) {
            for (owned, ink) in [(name.clone(), Color32::BLACK), (name, Color32::WHITE)] {
                let former = former_name_job(owned.clone(), ink);
                let ptr = owned.as_ptr();
                let capacity = owned.capacity();
                let current = palette_tile_name_job(owned, ink);
                assert_eq!(current.text.as_ptr(), ptr);
                assert_eq!(current.text.capacity(), capacity);
                assert_eq!(current, former, "complete job equality, including byte range, wrapping and format");
                assert_eq!(current.wrap.max_width, 104.);
                assert_eq!(current.sections.len(), 1);
                assert_eq!(current.sections[0].leading_space, 0.);
                assert_eq!(current.sections[0].format.font_id, Weight::Regular.font(15.));
                assert_eq!(current.sections[0].format.line_height, Some(17.));
                assert_eq!(current.sections[0].format.color, ink);
            }
        }

        struct Scratch(std::path::PathBuf);
        impl Drop for Scratch {
            fn drop(&mut self) {
                let _ = std::fs::remove_file(&self.0);
            }
        }
        let tick = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let scratch =
            Scratch(std::env::temp_dir().join(format!("menrva-named-palette-{}-{tick}.json", std::process::id())));
        let authored = Palette::new("Named tile owner", values.map(Some));
        std::fs::write(&scratch.0, palette::write_store(&[authored], 0)).unwrap();
        let bytes = std::fs::read(&scratch.0).unwrap();
        let palettes = Palettes::open(scratch.0.to_string_lossy().into_owned());
        let p = palettes.list()[0].clone();
        let filled =
            p.colors.iter().enumerate().filter_map(|(slot, value)| value.map(|rgb| (slot, rgb))).collect::<Vec<_>>();
        assert_eq!(filled.len(), 30);
        let mut former = Colours { palettes: palettes.clone(), palette_cards: true, ..Default::default() };
        let mut current = Colours { palettes: palettes.clone(), palette_cards: true, ..Default::default() };
        let (former_session, current_session) = (CanvasSession::new(16, 16), CanvasSession::new(16, 16));
        former.set_rgb(&former_session, 0xC1358A);
        current.set_rgb(&current_session, 0xC1358A);
        let (former_ctx, current_ctx) = (egui::Context::default(), egui::Context::default());
        crate::look::install_fonts_now(&former_ctx);
        crate::look::install_fonts_now(&current_ctx);
        let (mut former_look, mut current_look) = (Look::default(), Look::default());
        let card = Rect::from_min_size(pos2(100., 80.), vec2(PALETTE_TILE * 3., 44. + PALETTE_TILE * 10.));
        let draw = |ctx: &egui::Context,
                    colours: &mut Colours,
                    session: &CanvasSession,
                    look: &mut Look,
                    old: bool,
                    time: f64,
                    events: Vec<Event>| {
            let mut ids = Vec::new();
            let mut output = ctx.clone().run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200., 1600.))),
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ui| {
                    egui::Area::new(egui::Id::unique("named palette tile witness")).fixed_pos(card.min).show(
                        ui.ctx(),
                        |ui| {
                            if old {
                                colours.palette_card_with_name_job(
                                    ui,
                                    look,
                                    session,
                                    0,
                                    &p,
                                    &filled,
                                    card,
                                    true,
                                    former_name_job,
                                );
                            } else {
                                colours.palette_card(ui, look, session, 0, &p, &filled, card, true);
                            }
                            ids.clear();
                            ids.extend(filled.iter().map(|&(slot, rgb)| {
                                palette_swatch_id(ui, "palette list", 0, &p.name, slot, Some(rgb))
                            }));
                        },
                    );
                },
            );
            // Compare the real painter commands without a screen painter.
            let uploads = std::mem::take(&mut output.textures_delta.set);
            let frees = std::mem::take(&mut output.textures_delta.free);
            assert!(output.textures_delta.is_empty());
            (output, uploads, frees, ids)
        };
        let mut time = 0.;
        let mut pair = |former: &mut Colours, current: &mut Colours, events: Vec<Event>| {
            time += 1. / 60.;
            let (a, uploads_a, frees_a, ids_a) =
                draw(&former_ctx, former, &former_session, &mut former_look, true, time, events.clone());
            let (b, uploads_b, frees_b, ids_b) =
                draw(&current_ctx, current, &current_session, &mut current_look, false, time, events);
            assert!(uploads_a == uploads_b, "actual named palette tile texture upload commands");
            assert_eq!(frees_a, frees_b, "actual named palette tile texture free commands");
            assert_eq!(ids_a, ids_b);
            assert_eq!(
                a.shapes, b.shapes,
                "actual palette card text baselines, glyph layouts, geometry, focus and icons"
            );
            assert_eq!(former.rgb(), current.rgb());
            assert_eq!(former_session.color(), current_session.color());
            (a, b, ids_a)
        };
        for _ in 0..3 {
            pair(&mut former, &mut current, vec![]);
        }
        let (a, b, ids) = pair(&mut former, &mut current, vec![]);
        assert_eq!(ids.len(), 30);
        for (k, &id) in ids.iter().enumerate() {
            let expected = Rect::from_min_size(
                card.min + vec2(PALETTE_TILE * (k % 3) as f32, 44. + PALETTE_TILE * (k / 3) as f32),
                vec2(PALETTE_TILE, PALETTE_TILE),
            );
            assert_eq!(former_ctx.read_response(id).unwrap().rect, expected);
            assert_eq!(current_ctx.read_response(id).unwrap().rect, expected);
        }
        let a_jobs = former_ctx.tessellate(a.shapes, a.pixels_per_point);
        let b_jobs = current_ctx.tessellate(b.shapes, b.pixels_per_point);
        assert!(!a_jobs.is_empty());
        assert_eq!(a_jobs.len(), b_jobs.len());
        for (a, b) in a_jobs.iter().zip(&b_jobs) {
            assert_eq!(a.clip_rect, b.clip_rect);
            let (egui::epaint::Primitive::Mesh(a), egui::epaint::Primitive::Mesh(b)) = (&a.primitive, &b.primitive)
            else {
                panic!("native palette card uses ordinary texture and glyph meshes");
            };
            assert_eq!(a.texture_id, b.texture_id);
            assert_eq!(a.indices, b.indices);
            assert_eq!(a.vertices, b.vertices);
        }
        let key = |key, pressed| {
            vec![Event::Key { key, physical_key: Some(key), pressed, repeat: false, modifiers: Modifiers::NONE }]
        };
        former_ctx.memory_mut(|m| m.request_focus(ids[0]));
        current_ctx.memory_mut(|m| m.request_focus(ids[0]));
        for (at, &rgb) in values.iter().take(3).enumerate() {
            if at > 0 {
                pair(&mut former, &mut current, key(Key::Tab, true));
                pair(&mut former, &mut current, key(Key::Tab, false));
            }
            pair(&mut former, &mut current, vec![]);
            assert_eq!(former_ctx.memory(|m| m.focused()), Some(ids[at]));
            assert_eq!(current_ctx.memory(|m| m.focused()), Some(ids[at]));
            let (a, b, _) = pair(&mut former, &mut current, key(Key::Enter, true));
            let label = palette_swatch_label(&p.name, at, Some(rgb));
            for output in [a, b] {
                assert!(output.platform_output.events.iter().any(|event| matches!(event, egui::output::OutputEvent::Clicked(info) if info.label.as_deref()==Some(label.as_str()))));
            }
            assert_eq!(to_hex(current.rgb()), rgb);
            assert_eq!(to_hex(current_session.color().try_into().unwrap()), rgb);
            pair(&mut former, &mut current, key(Key::Enter, false));
        }
        assert_eq!(palettes.list()[0], p);
        assert_eq!(std::fs::read(&scratch.0).unwrap(), bytes);
    }

    #[test]
    fn actual_palette_swatches_keyboard_focus_labels_and_activation_across_views() {
        use egui::{Event, Id, Key, Modifiers, RawInput, Shape, output::OutputEvent};
        fn ring(shape: &Shape, centre: Pos2, color: Color32) -> bool {
            match shape {
                Shape::Rect(r) => {
                    r.rect.center().distance(centre) < 0.1 && r.stroke.width > 0.0 && r.stroke.color == color
                }
                Shape::Vec(shapes) => shapes.iter().any(|s| ring(s, centre, color)),
                _ => false,
            }
        }
        #[allow(clippy::too_many_arguments)]
        fn frame(
            ctx: &egui::Context,
            c: &mut Colours,
            session: &CanvasSession,
            drop: &mut ColourDrop,
            look: &mut Look,
            mode: usize,
            palette: u32,
            panel: Rect,
            tick: &mut usize,
            settled: &std::cell::Cell<bool>,
            events: Vec<Event>,
        ) -> (egui::FullOutput, Vec<(Id, Rect)>) {
            let mut ids = Vec::new();
            settled.set(false);
            let mut output = ctx.clone().run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200., 830.))),
                    time: Some(*tick as f64 / 60.0),
                    events,
                    ..Default::default()
                },
                |ui| {
                    egui::Area::new(Id::unique("R85 actual palette focus")).fixed_pos(panel.min).show(ui.ctx(), |ui| {
                        settled.set(!ui.is_sizing_pass() && ui.is_visible() && ui.painter().opacity() == 1.0);
                        let p = c.palettes.list()[palette as usize].clone();
                        let filled: Vec<_> = p
                            .colors
                            .iter()
                            .enumerate()
                            .filter_map(|(slot, value)| value.map(|rgb| (slot, rgb)))
                            .collect();
                        if mode == 0 {
                            c.palette_rows(ui, session, drop, panel, panel, panel.top());
                        } else {
                            c.palette_cards = mode == 2;
                            c.palette_card(ui, look, session, palette, &p, &filled, panel, true);
                        }
                        ids.clear();
                        let view = if mode == 0 { "active palette" } else { "palette list" };
                        for slot in 0..if mode == 2 { 3 } else { 4 } {
                            let rgb = p.colors[slot];
                            let cell = if mode == 2 {
                                Rect::from_min_size(
                                    panel.min + vec2(PALETTE_TILE * slot as f32, 44.),
                                    vec2(PALETTE_TILE, PALETTE_TILE),
                                )
                            } else {
                                let (left, top, w) = if mode == 0 {
                                    (panel.left() + 8., panel.top(), (panel.width() - 16.) / 10.)
                                } else {
                                    (panel.left(), panel.top() + 44., panel.width() / 10.)
                                };
                                Rect::from_min_size(pos2(left + w * slot as f32, top), vec2(w, 36.))
                            };
                            ids.push((palette_swatch_id(ui, view, palette, &p.name, slot, rgb), cell));
                        }
                    });
                },
            );
            *tick += 1;
            output.textures_delta.clear();
            (output, ids)
        }
        let key = |key, pressed| {
            vec![Event::Key { key, physical_key: Some(key), pressed, repeat: false, modifiers: Modifiers::NONE }]
        };
        let name = "Ink swatch owner";
        for mode in 0..3 {
            let file = std::env::temp_dir().join(format!(
                "R85-palette-focus-{}-{}-{mode}.json",
                std::process::id(),
                std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos(),
            ));
            let palettes = Palettes::open(file.to_string_lossy().into_owned());
            let index = palettes.list().len() as u32;
            palettes.add();
            palettes.rename(index, name.to_owned());
            palettes.choose_default(index);
            let values = [0x000000, 0x777777, 0xFFFFFF];
            for (slot, c) in values.into_iter().enumerate() {
                palettes.set_swatch(index, slot as u32, Some(c));
            }
            let before = palettes.list();
            let mut c = Colours { palettes, ..Default::default() };
            let session = CanvasSession::new(16, 16);
            c.set_rgb(&session, 0xC1358A);
            let initial = to_hex(c.rgb());
            let ctx = egui::Context::default();
            crate::look::install_fonts(&ctx);
            let mut look = Look::default();
            let mut drop = ColourDrop::default();
            let panel = Rect::from_min_size(pos2(100., 100.), vec2(PANEL_WIDTH, 220.));
            let mut tick = 0;
            let settled = std::cell::Cell::new(false);
            let mut run = |c: &mut Colours, events| {
                frame(&ctx, c, &session, &mut drop, &mut look, mode, index, panel, &mut tick, &settled, events)
            };
            // Area's first sizing frame is invisible, and its normal fade-in
            // premultiplies the focus strokes. Observe the actual fully
            // visible palette before checking its exact steady-state inks.
            let warm_frames = (ctx.global_style().animation_time * 60.0).ceil() as usize + 4;
            let (_, ids) = (0..warm_frames)
                .find_map(|_| {
                    let output = run(&mut c, vec![]);
                    settled.get().then_some(output)
                })
                .expect("actual palette area reached full opacity before requesting focus");
            ctx.memory_mut(|m| m.request_focus(ids[0].0));
            for (slot, rgb) in values.into_iter().enumerate() {
                if slot > 0 {
                    // Real focus traversal through the actual next swatch.
                    run(&mut c, key(Key::Tab, true));
                    run(&mut c, key(Key::Tab, false));
                }
                let (out, ids) = run(&mut c, vec![]);
                assert_eq!(ctx.memory(|m| m.focused()), Some(ids[slot].0), "view {mode}, slot {slot}");
                assert_eq!(
                    to_hex(c.rgb()),
                    if slot == 0 { initial } else { values[slot - 1] },
                    "focusing alone does not choose color"
                );
                for ink in [Color32::BLACK, Color32::WHITE] {
                    assert!(
                        out.shapes.iter().any(|s| ring(&s.shape, ids[slot].1.center(), ink)),
                        "both visible focus strokes"
                    );
                }
                let (out, _) = run(&mut c, key(Key::Enter, true));
                let event = out
                    .platform_output
                    .events
                    .iter()
                    .find_map(|e| match e {
                        OutputEvent::Clicked(w)
                            if w.role == egui::Role::Button && w.label.as_ref().is_some_and(|l| l.contains(name)) =>
                        {
                            Some(w)
                        }
                        _ => None,
                    })
                    .expect("actual accessible swatch activation");
                let label = event.label.as_deref().unwrap();
                assert!(
                    label.contains(name)
                        && label.contains(&format!("#{rgb:06X}"))
                        && label.contains(&(slot + 1).to_string())
                );
                assert_eq!(to_hex(c.rgb()), rgb);
                assert_eq!(to_hex(session.color().try_into().unwrap()), rgb);
                run(&mut c, key(Key::Enter, false));
            }
            assert_eq!(c.palettes.list(), before, "focus and selection never edit the palette");
            if mode != 2 {
                c.set_rgb(&session, 0xC1358A);
                run(&mut c, key(Key::Tab, true));
                run(&mut c, key(Key::Tab, false));
                let (_, ids) = run(&mut c, vec![]);
                assert_eq!(ctx.memory(|m| m.focused()), Some(ids[3].0));
                assert!(c.palettes.list()[index as usize].colors[3].is_none());
                let (out, _) = run(&mut c, key(Key::Space, true));
                assert!(out.platform_output.events.iter().any(|e| match e {
                    OutputEvent::Clicked(w) =>
                        w.label.as_ref().is_some_and(|l| l == &palette_swatch_label(name, 3, None)),
                    _ => false,
                }));
                run(&mut c, key(Key::Space, false));
                assert_eq!(c.palettes.list()[index as usize].colors[3], Some(0xC1358A));
                assert_eq!(to_hex(c.rgb()), 0xC1358A);
                let (_, ids) = run(&mut c, vec![]);
                assert_eq!(ctx.memory(|m| m.focused()), Some(ids[3].0), "filled slot keeps its admitted focus");
            }
            let _ = std::fs::remove_file(file);
        }
        eprintln!("NATIVE PALETTE SWATCH ACCESSIBLE FOCUS LABEL AND ACTIVATION EXECUTED");
    }

    #[test]
    fn actual_munsell_palette_unchanged_inline_submit_preserves_generated_title() {
        use egui::{Event, Key, Modifiers, RawInput};
        use menrva_core::munsell::{Reference, lookup_notation};
        let file = std::env::temp_dir().join(format!(
            "munsell-palette-inline-{}-{}.json",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        let palettes = Palettes::open(file.to_string_lossy().into_owned());
        let anchor = lookup_notation("5R 5/2").unwrap();
        assert!(palettes.add_munsell_study(anchor, Reference::Hue).unwrap().added);
        let mut c = Colours { palettes, ..Colours::default() };
        let before = c.palettes.list();
        let raw = std::fs::read(&file).unwrap();
        let ctx = egui::Context::default();
        crate::look::install_fonts(&ctx);
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(800., 600.));
        let name_at = pos2(100., 150.);
        let more = Rect::from_min_size(pos2(600., 130.), vec2(30., 44.));
        c.begin_palette_rename(2);
        let enter = Event::Key {
            key: Key::Enter,
            physical_key: Some(Key::Enter),
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        // Real field focus/submit; an unchanged value is not an artist rename.
        for (frame, events) in [vec![], vec![], vec![enter], vec![]].into_iter().enumerate() {
            let mut output = ctx.clone().run_ui(
                RawInput { screen_rect: Some(screen), time: Some(frame as f64 / 60.), events, ..Default::default() },
                |ui| {
                    let painter = ui.painter().clone();
                    c.palette_name_field(ui, &painter, 2, &before[2], name_at, more, 15., Color32::WHITE);
                },
            );
            output.textures_delta.clear();
        }
        assert!(c.renaming_palette.is_none());
        assert_eq!(c.palettes.list(), before);
        assert_eq!(std::fs::read(&file).unwrap(), raw);
        assert!(!c.palettes.add_munsell_study(anchor, Reference::Hue).unwrap().added);
        let _ = std::fs::remove_file(file);
    }

    #[test]
    fn actual_palette_rename_menu_opens_shared_editor_and_preserves_swatches() {
        use egui::{Event, Key, Modifiers, PointerButton, RawInput};
        let file = std::env::temp_dir().join(format!(
            "palette-rename-menu-{}-{}.json",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        let palettes = Palettes::open(file.to_string_lossy().into_owned());
        let mut c = Colours { palettes, ..Colours::default() };
        c.palettes.choose_default(1);
        c.palettes.set_swatch(1, 29, Some(0x3267AB));
        let before = c.palettes.list();
        let ctx = egui::Context::default();
        crate::look::install_fonts(&ctx);
        let mut look = Look::default();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(800., 600.));
        let button = Rect::from_min_size(pos2(600., 100.), vec2(30., 44.));
        c.palette_menu_for = Some((1, button));
        c.palette_menu.open_whole();
        // Since index 1 is active, Rename is the first actual menu row.
        let row = pos2(
            button.left() - 5. - crate::menu::LIBRARY_WIDTH / 2.,
            button.top() + 25. + 7. + crate::menu::ITEM_HEIGHT / 2.,
        );
        let press = |pressed| Event::PointerButton {
            pos: row,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        for (frame, events) in
            [vec![], vec![Event::PointerMoved(row)], vec![press(true)], vec![press(false)]].into_iter().enumerate()
        {
            let mut output = ctx.clone().run_ui(
                RawInput { screen_rect: Some(screen), time: Some(frame as f64 / 60.), events, ..Default::default() },
                |ui| {
                    c.palette_menu(ui.ctx(), &mut look, &mut Vec::new());
                },
            );
            output.textures_delta.clear();
        }
        assert_eq!(
            c.renaming_palette.as_ref().map(|(i, n, _, _)| (*i, n.as_str())),
            Some((1, before[1].name.as_str()))
        );
        assert!(c.takes_keys());
        assert_eq!(c.palettes.list(), before, "menu does not rename until edit");
        let name_at = pos2(100., 150.);
        let more = Rect::from_min_size(pos2(500., 130.), vec2(30., 44.));
        let enter = Event::Key {
            key: Key::Enter,
            physical_key: Some(Key::Enter),
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        for (frame, events) in
            [vec![], vec![], vec![Event::Text("Skin tones".into())], vec![enter], vec![]].into_iter().enumerate()
        {
            let mut output = ctx.clone().run_ui(
                RawInput {
                    screen_rect: Some(screen),
                    time: Some(1. + frame as f64 / 60.),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let painter = ui.painter().clone();
                    c.palette_name_field(ui, &painter, 1, &before[1], name_at, more, 15., Color32::WHITE);
                },
            );
            output.textures_delta.clear();
        }
        let after = c.palettes.list();
        assert_eq!(after[1].name, "Skin tones");
        assert_eq!(after[1].colors, before[1].colors);
        assert_eq!(after[0], before[0]);
        assert_eq!(c.palettes.default_palette(), 1);
        assert!(c.renaming_palette.is_none());
        assert_eq!(Palettes::open(file.to_string_lossy().into_owned()).list(), after);
        let _ = std::fs::remove_file(&file);
    }

    #[test]
    fn desktop_perceptual_tagged_image_palette_stores_interpreted_srgb_and_legacy_alpha_cutoff() {
        use menrva_engine::{icc::icc, profile::Profile};
        let file = std::env::temp_dir().join(format!(
            "menrva-profiled-perceptual-palette-{}-{}.json",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        let palettes = Palettes::open(file.to_string_lossy().into_owned());
        let mut colours = Colours { palettes, ..Colours::default() };
        colours.palettes.choose_default(1);
        let before = colours.palettes.list();
        let original = colours.rgb();
        let mut bytes = Vec::new();
        let p3 = icc(Profile::DisplayP3);
        let mut info = png::Info::with_size(5, 1);
        info.color_type = png::ColorType::Rgba;
        info.bit_depth = png::BitDepth::Eight;
        info.icc_profile = Some(std::borrow::Cow::Borrowed(&p3));
        {
            let mut writer = png::Encoder::with_info(&mut bytes, info).unwrap().write_header().unwrap();
            writer
                .write_image_data(&[
                    128, 160, 80, 255, 255, 128, 0, 129, 0, 255, 0, 128, 0, 0, 255, 0, 64, 128, 192, 255,
                ])
                .unwrap();
        }
        colours.palette_from_picture_perceptual(&bytes);
        let list = colours.palettes.list();
        assert_eq!(&list[..before.len()], before.as_slice());
        assert_eq!(list.len(), before.len() + 1);
        let mut chosen = list.last().unwrap().colors.iter().flatten().copied().collect::<Vec<_>>();
        chosen.sort_unstable();
        assert_eq!(chosen, [0x2082C5, 0x77A143, 0xFF7700]);
        assert_eq!(colours.palettes.default_palette(), 1);
        assert_eq!(colours.rgb(), original);
        let reopen = Palettes::open(file.to_string_lossy().into_owned());
        assert_eq!(reopen.list(), list);
        assert_eq!(reopen.default_palette(), 1);
        let _ = std::fs::remove_file(file);
        eprintln!("NATIVE PERCEPTUAL TAGGED IMAGE PALETTE OWNER EXECUTED");
    }

    #[test]
    fn desktop_perceptual_image_png_and_native_palette_note_modal_owner() {
        use egui::{Event, Key, Modifiers, RawInput};
        let file = std::env::temp_dir().join(format!(
            "desktop-perceptual-palette-{}-{}.json",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        let palettes = Palettes::open(file.to_string_lossy().into_owned());
        let mut colours = Colours { palettes, ..Colours::default() };
        colours.palettes.choose_default(1);
        let mut rgba = Vec::new();
        for b in 0..31u8 {
            for _ in 0..10 {
                rgba.extend([0xCC, 0x20, b, 255]);
            }
        }
        rgba.extend([0, 0x10, 0xEE, 255]);
        rgba.extend([0, 0xFF, 0, 0]);
        let mut bytes = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut bytes, (rgba.len() / 4) as u32, 1);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().unwrap();
            writer.write_image_data(&rgba).unwrap();
        }
        // Actual desktop action owner: bounded PNG decoder and new core
        // path, not a mocked swatch result or changed default picker.
        colours.palette_from_picture_perceptual(&bytes);
        let list = colours.palettes.list();
        assert_eq!(list.len(), 3);
        assert_eq!(colours.palettes.default_palette(), 1);
        assert!(list[2].colors.contains(&Some(0x0010EE)));
        assert!(!list[2].colors.contains(&Some(0x00FF00)));

        colours.mode = Mode::Palettes;
        colours.begin_palette_note(2);
        assert!(colours.modal() && colours.takes_keys());
        colours.palette_note.as_mut().unwrap().text = "Unsaved draft".into();
        let ctx = egui::Context::default();
        crate::look::install_fonts(&ctx);
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(800., 600.));
        let mut output = ctx.clone().run_ui(RawInput { screen_rect: Some(rect), ..Default::default() }, |ui| {
            colours.palette_note_dialog(ui.ctx());
        });
        output.textures_delta.clear();
        let mut output = ctx.clone().run_ui(
            RawInput {
                screen_rect: Some(rect),
                events: vec![Event::Key {
                    key: Key::Escape,
                    physical_key: Some(Key::Escape),
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                }],
                ..Default::default()
            },
            |ui| {
                colours.palette_note_dialog(ui.ctx());
            },
        );
        output.textures_delta.clear();
        assert!(colours.palette_note.is_none());
        assert_eq!(colours.palettes.note_draft(2).unwrap().note(), "");
        colours.begin_palette_note(2);
        colours.palette_note.as_mut().unwrap().text = "Actual artist annotation".into();
        colours.save_palette_note();
        assert!(!colours.modal());
        assert_eq!(colours.palettes.note_draft(2).unwrap().note(), "Actual artist annotation");
        let reopen = Palettes::open(file.to_string_lossy().into_owned());
        assert_eq!(reopen.list(), list);
        assert_eq!(reopen.default_palette(), 1);
        assert_eq!(reopen.note_draft(2).unwrap().note(), "Actual artist annotation");
        let _ = std::fs::remove_file(file);
    }

    #[test]
    fn native_colour_disc_trackpad_zoom_stream_keeps_texture_and_press_owners() {
        use egui::{Event, Modifiers, PointerButton, RawInput};
        let ctx = egui::Context::default();
        let rect = Rect::from_min_size(pos2(100.0, 100.0), vec2(200.0, 200.0));
        let mut time = 0.0;
        // No screen painter runs here. Observe the actual texture commands for every frame.
        let texture_observations = std::cell::RefCell::new(Vec::new());
        let mut run = |pickers: &mut Pickers, hsv: &mut [f32; 3], events| {
            time += 1.0 / 60.0;
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(600.0, 600.0))),
                time: Some(time),
                events,
                ..Default::default()
            };
            let mut output = ctx.clone().run_ui(raw, |ui| {
                ui.allocate_rect(rect, egui::Sense::hover());
                pickers.disc(ui, hsv, rect);
            });
            let uploads = std::mem::take(&mut output.textures_delta.set);
            let frees = std::mem::take(&mut output.textures_delta.free);
            assert!(output.textures_delta.is_empty());
            let mut observations = texture_observations.borrow_mut();
            let frame = observations.len();
            observations.push((uploads, frees));
            frame
        };
        let mut picker = Pickers::default();
        let mut hsv = [0.65, 0.72, 0.86];
        let original = hsv;
        let initial = run(&mut picker, &mut hsv, vec![]);
        let ring = picker.ring.as_ref().unwrap().2.id();
        let disc = picker.disc.as_ref().unwrap().3.id();
        {
            let observations = texture_observations.borrow();
            let (uploads, _) = observations.get(initial).unwrap();
            assert!(uploads.contains_key(&ring) && uploads.contains_key(&disc));
        }
        run(&mut picker, &mut hsv, vec![Event::PointerMoved(pos2(5.0, 5.0)), Event::Zoom(1.5)]);
        assert!(picker.disc_pinch.is_none());
        run(&mut picker, &mut hsv, vec![Event::PointerMoved(rect.center()), Event::Zoom(1.0)]);
        let start = picker.disc_pinch.unwrap();
        assert!(!start.touch && start.fingers == Some(1.0));
        let factors = [1.3f32, 1.4, 1.2];
        let product = factors.iter().product::<f32>();
        let out = run(
            &mut picker,
            &mut hsv,
            vec![Event::Zoom(factors[0]), Event::Rotate(0.3), Event::Zoom(factors[1]), Event::Zoom(factors[2])],
        );
        assert_eq!(hsv, original);
        let now = picker.disc_pinch.unwrap();
        assert_eq!(now.fingers.unwrap().to_bits(), (start.fingers.unwrap() * product).to_bits());
        assert_eq!(now.shown.to_bits(), menrva_core::disc_pinch_scale(product).to_bits());
        assert_eq!(picker.ring.as_ref().unwrap().2.id(), ring);
        assert_eq!(picker.disc.as_ref().unwrap().3.id(), disc);
        {
            let observations = texture_observations.borrow();
            let (uploads, frees) = observations.get(out).unwrap();
            assert!(!uploads.contains_key(&disc) && !uploads.contains_key(&ring));
            assert!(!frees.contains(&disc) && !frees.contains(&ring));
        }
        picker.disc_pinch.as_mut().unwrap().last = Instant::now() + Duration::from_secs(5);
        run(&mut picker, &mut hsv, vec![]);
        assert_eq!(picker.disc_pinch.unwrap().fingers.unwrap().to_bits(), product.to_bits());
        picker.disc_pinch.as_mut().unwrap().last = Instant::now() - PINCH_QUIET;
        run(&mut picker, &mut hsv, vec![]);
        let settled = picker.disc_pinch.expect("grown disc's actual spring");
        assert!(settled.fingers.is_none());
        assert_eq!(settled.target.to_bits(), menrva_core::disc_pinch_settle(product).to_bits());
        assert_eq!(hsv, original);

        // A real press on the ordinary disc first picks a colour, then a trackpad pinch
        // restores precisely the pre-press colour and doesn't keep picking underneath it.
        let mut picker = Pickers::default();
        let mut hsv = original;
        let at = rect.center() + vec2(15.0, 10.0);
        run(&mut picker, &mut hsv, vec![Event::PointerMoved(at)]);
        let button = |pressed| Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        run(&mut picker, &mut hsv, vec![button(true)]);
        assert_eq!(picker.disc_press, Some((original, false)));
        assert_ne!(hsv, original);
        run(&mut picker, &mut hsv, vec![Event::Zoom(1.2), Event::Zoom(1.1)]);
        assert_eq!(hsv, original);
        assert_eq!(picker.disc_press, Some((original, true)));
        assert_eq!(
            picker.disc_pinch.unwrap().fingers.unwrap().to_bits(),
            [1.2f32, 1.1].iter().product::<f32>().to_bits()
        );
        run(&mut picker, &mut hsv, vec![button(false)]);
        assert_eq!(hsv, original);
        assert_eq!(texture_observations.borrow().len(), 10, "every actual frame observed");
    }

    /// Let go, the pinched disc springs to where it settles in about a third of a second, at any
    /// frame rate, overshooting a little (half damped) and coming to rest exactly there.
    #[test]
    fn the_pinched_disc_springs_to_where_it_settles() {
        let zoom = menrva_core::disc_zoom();
        for dt in [1.0 / 120.0, 1.0 / 60.0, 1.0 / 30.0, 0.1] {
            let mut p =
                DiscPinch { shown: 1.4, fingers: None, target: zoom, speed: 0.0, touch: true, last: Instant::now() };
            let (mut t, mut most) = (0.0f32, p.shown);
            while !p.settle(dt) {
                t += dt;
                most = most.max(p.shown);
                assert!(t < 1.5, "still moving after {t} s at {dt}");
            }
            assert_eq!(p.shown, zoom);
            // at rest within 1.2 s, its swing past it under 30% of the way (a sixth for half damping)
            assert!(t > 0.15 && t < 1.2, "settled after {t} s at {dt}");
            assert!(most > zoom && most < zoom + (zoom - 1.4) * 0.3, "most {most} at {dt}");
        }
    }

    #[test]
    fn harmony_keeps_its_hue_and_saturation_through_black() {
        let mut pickers = Pickers::default();
        let mut hsv = [0.6, 0.8, 0.9];
        let [h, s, _] = pickers.harmony_hsv(to_hex(hsv_to_rgb(hsv)), false);
        // its brightness down to black and up again
        pickers.harmony_set(&mut hsv, [h, s, 0.0], false);
        assert_eq!(to_hex(hsv_to_rgb(hsv)), 0);
        assert_eq!(pickers.harmony_hsv(0, false), [h, s, 0.0]);
        pickers.harmony_set(&mut hsv, [h, s, 0.9], false);
        let [h2, s2, _] = p3_hsv_of(to_hex(hsv_to_rgb(hsv)), false);
        assert!((h2 - h).abs() < 0.01 && (s2 - s).abs() < 0.02, "{h2} {s2} (was {h} {s})");
        // a colour set elsewhere is worked out afresh
        assert_eq!(pickers.harmony_hsv(0xFF0000, false), p3_hsv_of(0xFF0000, false));
    }

    #[test]
    fn classic_end_taps_step_model_channels_and_keep_drag_mapping() {
        use egui::{Event, Modifiers, PointerButton, RawInput};
        let rect = Rect::from_min_size(pos2(40., 40.), vec2(200., 36.));
        let start = [0.92, 0.5, 0.75];
        let tap = |steps: bool, channel, x, drag: Option<f32>| {
            let mut c = Colours { hsv: start, steps, ..Colours::default() };
            c.set_model(ColourModel::Hsb);
            let ctx = egui::Context::default();
            let mut run = |events| {
                let input = RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400., 200.))),
                    events,
                    ..Default::default()
                };
                let mut output = ctx.clone().run_ui(input, |ui| {
                    ui.allocate_rect(rect, Sense::hover());
                    c.model_slider(ui, rect, "classic test", channel);
                });
                output.textures_delta.clear();
                c.hsv
            };
            let at = |x| pos2(rect.left() + x, rect.center().y);
            let button = |x, pressed| Event::PointerButton {
                pos: at(x),
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            run(vec![Event::PointerMoved(at(x))]);
            let down = run(vec![button(x, true)]);
            if let Some(to) = drag {
                run(vec![Event::PointerMoved(at(to))]);
            }
            let up = run(vec![button(drag.unwrap_or(x), false)]);
            (down, up)
        };
        assert_eq!(tap(true, 1, 4., None), (start, [0.92, 0.49, 0.75]));
        assert_eq!(tap(true, 2, 196., None), (start, [0.92, 0.5, 0.76]));
        let (down, [h, s, v]) = tap(true, 0, 196., None);
        assert_eq!((down, s, v), (start, 0.5, 0.75));
        assert!(((h - start[0]) * 360.0 - 1.0).abs() < 0.001);
        assert_eq!(tap(false, 1, 4., None).1, [0.92, 0.02, 0.75]);
        assert_eq!(tap(true, 1, 4., Some(120.)).1, [0.92, 0.6, 0.75]);
        assert_eq!(tap(true, 0, 100., None).1, [hue_at(HueControl::Slider, 0.5), 0.5, 0.75]);
    }

    #[test]
    fn classic_sliders_show_hsb_axis_colours_and_follow_another_model() {
        let [hue, saturation, brightness] = classic_tracks(ColourModel::Hsb, [0.3, 0.4, 0.5]);
        assert_eq!(hue.0, hue_position(HueControl::Slider, 0.3));
        let slider: Vec<Color32> = SLIDER_HUES.iter().map(|h| srgb(hsv_to_rgb([h / 360.0, 1.0, 1.0]))).collect();
        assert_eq!(hue.1, slider);
        assert_eq!(saturation, (0.4, vec![srgb(hsv_to_rgb([0.3, 0.0, 0.5])), srgb(hsv_to_rgb([0.3, 1.0, 0.5]))]));
        assert_eq!(brightness, (0.5, vec![Color32::BLACK, srgb(hsv_to_rgb([0.3, 0.4, 1.0]))]));
        // the same colour stands elsewhere in OKLab, its hue evenly along the slider
        let coords = ColourModel::Oklab.of_rgb([0.8, 0.2, 0.1], 0.0);
        let [hue, saturation, lightness] = classic_tracks(ColourModel::Oklab, coords);
        assert_eq!((hue.0, saturation.0, lightness.0), (coords[0], coords[1], coords[2]));
        assert_eq!(lightness.1.first(), Some(&Color32::BLACK));
        assert_eq!(lightness.1.last(), Some(&Color32::WHITE));
        assert_ne!(coords, rgb_to_hsv([0.8, 0.2, 0.1]));
    }

    #[test]
    fn classic_s_square_shows_the_model() {
        let image = |model| model_square_image(model, 0.0, 16);
        for model in [ColourModel::Hls, ColourModel::Hsy, ColourModel::Oklab] {
            let square = image(model);
            let at = |x: usize, y: usize| square.pixels.get(y * 16 + x).copied();
            assert_eq!(at(0, 0), Some(Color32::WHITE), "{model:?}");
            assert_eq!(at(15, 15), Some(Color32::BLACK), "{model:?}");
        }
        // its picture stays small however big the square is drawn
        let most = menrva_core::MODEL_SQUARE as usize;
        assert_eq!(model_square_image(ColourModel::Oklab, 0.2, 4000).size, [most, most]);
        // HLS's middle row is the pure hue at the right, where HSB's top row has it
        let hls = image(ColourModel::Hls);
        let pure = hls.pixels.get(7 * 16 + 15).copied().unwrap_or_default();
        assert!(pure.r() > 220 && pure.g() < 40 && pure.b() < 40, "{pure:?}");
    }

    #[test]
    fn a_gradient_is_mixed_as_written_and_hues_go_round_their_stops() {
        assert_eq!(colour_along(&[Color32::BLACK, Color32::WHITE], 0.5), Color32::from_gray(128));
        assert_eq!(colour_along(&[Color32::BLACK, Color32::WHITE], 1.0), Color32::WHITE);
        for hue in [0.1, 0.35, 0.8] {
            let back = hue_at(HueControl::Slider, hue_position(HueControl::Slider, hue));
            assert!((back - hue).abs() < 1e-3, "{hue} came back {back}");
        }
    }

    #[test]
    fn the_second_colour_swapped_in_is_kept_for_the_next_start() {
        let session = CanvasSession::new(64, 64);
        let mut colours = Colours::default();
        assert_eq!(colours.secondary, [1.0, 1.0, 1.0], "white at first");
        colours.set_rgb(&session, 0xFF0000);
        colours.swap(&session);
        assert_eq!(colours.secondary, [1.0, 0.0, 0.0]);
        // told with the others each frame
        colours.keep();
        assert_eq!(colours.kept.second(), vec![1.0, 0.0, 0.0]);
        colours.swap(&session);
        colours.keep();
        assert_eq!(colours.kept.second(), vec![1.0, 1.0, 1.0]);
    }

    #[test]
    fn the_colour_button_s_hold_trades_the_colour_with_the_one_before_the_last_chosen() {
        let session = CanvasSession::new(64, 64);
        let mut colours = Colours::default();
        colours.set_rgb(&session, 0xFF0000);
        // nothing chosen or painted yet: nothing to go back to
        assert!(!colours.previous(&session));
        // the eyedropper picks green over red: held, red; held again, green
        colours.picked(&session, 0x00FF00);
        assert!(colours.previous(&session));
        assert_eq!(to_hex(colours.rgb()), 0xFF0000);
        assert!(colours.previous(&session));
        assert_eq!(to_hex(colours.rgb()), 0x00FF00);
        // the panel opened on green, closed on blue: held, green, not what it passed
        colours.panel_shown(true);
        colours.set_rgb(&session, 0x123456);
        colours.set_rgb(&session, 0x0000FF);
        colours.panel_shown(true);
        colours.panel_shown(false);
        assert!(colours.previous(&session));
        assert_eq!(to_hex(colours.rgb()), 0x00FF00);
        assert_eq!(menrva_core::COLOUR_HOLD_MS, 300);
    }

    #[test]
    fn picking_the_background_the_panel_says_so_and_leaves_the_brush_s_colour() {
        use egui::{Event, Modifiers, PointerButton, RawInput};
        let (ctx, mut look, mut drop) = (egui::Context::default(), Look::default(), ColourDrop::default());
        crate::look::install_fonts(&ctx);
        let session = CanvasSession::new(64, 64);
        let mut colours = Colours { mode: Mode::Disc, ..Colours::default() };
        colours.send(&session);
        let brush = session.color();
        colours.background = true;
        // a colour taken while it picks the background goes to no brush
        colours.set_rgb(&session, 0x3366CC);
        assert_eq!(session.color(), brush);
        assert_eq!(to_hex(colours.rgb()), 0x3366CC);
        // its tick, 12 in from the right, level with the title, closes it
        let button = Rect::from_min_size(pos2(1000.0, 10.0), vec2(40.0, 40.0));
        let (mut tick, mut history) = (Pos2::ZERO, true);
        let press = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        for step in 0..6 {
            let events = match step {
                2 => vec![Event::PointerMoved(tick)],
                3 => vec![press(tick, true)],
                4 => vec![press(tick, false)],
                _ => Vec::new(),
            };
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 1100.0))),
                time: Some(f64::from(step) / 60.0),
                events,
                ..RawInput::default()
            };
            let mut output = ctx.clone().run_ui(raw, |ui| {
                let shown =
                    colours.show(ui.ctx(), &mut look, &session, &mut drop, button, &mut history, &mut Vec::new());
                let body = panel::body(shown);
                tick = pos2(body.right() - 12.0 - 22.0, body.top() + 19.0 + 22.0);
            });
            output.textures_delta.clear();
        }
        assert!(colours.background_done);
        assert_eq!(session.color(), brush);
        // picking done, the brush's colour goes to the brush again
        colours.background = false;
        colours.set_rgb(&session, 0xCC3366);
        assert_ne!(session.color(), brush);
    }

    /// A palette's swatch held under the pickers keeps its colour and opens its menu, which puts the
    /// colour in use in its place or clears it (the hold cleared it at once, with no way back).
    #[test]
    fn a_held_swatch_opens_its_menu_and_only_that_changes_it() {
        use egui::{Event, Modifiers, PointerButton, RawInput};
        let session = CanvasSession::new(64, 64);
        let panel = Rect::from_min_size(pos2(400.0, 400.0), vec2(PANEL_WIDTH, 200.0));
        // the first swatch, and the menu's two rows over it
        let swatch = pos2(panel.left() + 8.0 + 18.0, panel.top() + 18.0);
        let row = |i: f32| pos2(swatch.x, panel.top() - 7.0 - 40.0 * (1.5 - i));
        for (choice, left) in [(None, Some(0x3366CC)), (Some(row(0.0)), Some(0xFF0000)), (Some(row(1.0)), None)] {
            let (ctx, mut look, mut drop) = (egui::Context::default(), Look::default(), ColourDrop::default());
            crate::look::install_fonts(&ctx);
            let file = std::env::temp_dir().join(format!("held-swatch-{}.json", std::process::id()));
            let _ = std::fs::remove_file(&file);
            // (never the palettes kept on this computer)
            let palettes = Palettes::open(file.to_string_lossy().into_owned());
            let mut colours = Colours { palettes, ..Colours::default() };
            colours.palettes.set_swatch(0, 0, Some(0x3366CC));
            colours.palettes.choose_default(0);
            colours.set_rgb(&session, 0xFF0000);
            let press = |pos, pressed| Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            // held for a second, let go, then the choice tapped
            for step in 0..100 {
                let events = match (step, choice) {
                    (2, _) => vec![Event::PointerMoved(swatch), press(swatch, true)],
                    (62, _) => vec![press(swatch, false)],
                    (80, Some(at)) => vec![Event::PointerMoved(at)],
                    (82, Some(at)) => vec![press(at, true)],
                    (84, Some(at)) => vec![press(at, false)],
                    _ => Vec::new(),
                };
                let raw = RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 1100.0))),
                    time: Some(f64::from(step) / 60.0),
                    events,
                    ..RawInput::default()
                };
                let mut output = ctx.clone().run_ui(raw, |ui| {
                    egui::Area::new(egui::Id::unique("palette under test")).fixed_pos(panel.min).show(ui.ctx(), |ui| {
                        colours.palette_rows(ui, &session, &mut drop, panel, panel, panel.top());
                    });
                    colours.swatch_menu(ui.ctx(), &mut look, &mut Vec::new());
                });
                output.textures_delta.clear();
                if step == 70 {
                    assert!(colours.modal(), "its menu is up");
                    // (it opens by the clock, not the frames)
                    std::thread::sleep(Duration::from_millis(600));
                }
            }
            assert_eq!(colours.palettes.list()[0].colors[0], left, "{choice:?}");
            assert_eq!(to_hex(colours.rgb()), 0xFF0000, "the hold is no tap");
            let _ = std::fs::remove_file(&file);
        }
    }
}
