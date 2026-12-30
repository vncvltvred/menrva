//! The brush library, as the Android app's (ui/BrushLibrary.kt): sets on the left, the shown set's
//! brushes with a sample stroke on the right. Tapping a set shows it, the shown one for its menu
//! (rename, duplicate, share, delete); tapping a brush chooses it; sliding one left shows Share,
//! Duplicate and Delete; holding one shows its menu (Rename, Duplicate, Share, Delete; in the Recent
//! set Find, Pin or Unpin, Share, Clear), and moving straight on from there drags it to another
//! place or set (the core says how long the hold is, and how soon the move must come). The plus
//! makes a brush or a set, or brings brushes in from a file. Two fingers pinched in on a library go
//! to every library's card, and pinched out on a card open it.

use menrva_core::tr;

use std::collections::HashMap;
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use egui::text::{CCursor, CCursorRange, LayoutJob, TextFormat, TextWrapping};
use egui::{Align2, Color32, Pos2, Rect, Sense, TextureHandle, TextureOptions, Ui, UiBuilder, Vec2, pos2, vec2};
use menrva_core::{
    BRUSH_HOLD_SLOP, BRUSH_MENU_HOLD, BrushDrop, BrushDropOver, BrushFileReading, BrushHoldMove, BrushInfo, BrushPlace,
    BrushPlaceChange, BrushPreviewSource, BrushSetInfo, CanvasSession, LibraryScroll, ReadBrushes, RecentBrush,
    brush_hold_move, read_brushes_from,
};

use crate::alert::{Alert, Answer};
use crate::icons;
use crate::look::{Look, Shade, Themed, Weight, argb, pc, text};
use crate::menu::{self, Entry, Menu};
use crate::panel::{self, PANEL_GLYPH, PANEL_TITLE};
use crate::scroll::ScrollArea;

mod libraries;

const LIBRARY_WIDTH: f32 = 440.0;
const SETS_WIDTH: f32 = 168.0;
const HEADER_HEIGHT: f32 = 52.0;
/// The search field with the space above and below it (out of sight until the lists are scrolled
/// up past their top), its fill and hint, and a found brush's tile.
const SEARCH_BLOCK: f32 = 60.0;
const SEARCH_FILL: u32 = 0x1F767680;
const SEARCH_HINT: u32 = 0x4DEBEBF5;
const RESULT_FILL: u32 = 0x14FFFFFF;
const RESULT_HEIGHT: f32 = 81.0;
/// The clear button's cross, cut through to the panel.
const CLEAR_CROSS: Themed = Themed(0xFF1E1E1E, 0xFFF2F2F2);
const SET_HEIGHT: f32 = 50.0;
const BRUSH_HEIGHT: f32 = 80.0;
const BRUSH_GAP: f32 = 8.0;
/// The library ends this far above the window's bottom edge.
const BOTTOM_MARGIN: f32 = 25.0;
const SET_COLUMN: Themed = Themed(0x00000000, 0xFFE6E6E6);
const SET_CELL: Themed = Themed(0x2E5B5B5B, 0xFFD7D7D7);
const BRUSH_COLUMN: Themed = Themed(0x26000000, 0xFFE0E0E0);
const NAME_PILL: u32 = 0x80000000;
/// The sample stroke's picture: half its own canvas, the cell showing it across its width.
const PREVIEW: (u32, u32) = (530, 162);
/// Sample strokes drawn on a thread of their own at a time, so those still in sight go next.
const PREVIEWS_AT_A_TIME: usize = 4;
/// How often the interface looks for sample strokes drawn while a thread is at them.
const PREVIEW_LOOK: Duration = Duration::from_millis(16);
/// How many sample strokes' pictures are kept on the GPU at most (each [`PREVIEW`] big, 343 KB:
/// 22 MB in all): past it, those out of sight go, the longest unseen first (to come back drawn
/// already, from the strokes the session keeps). Every brush's, as the library is browsed, came
/// to 205 MB for the 598 it ships with.
const PREVIEWS_KEPT: usize = 64;
/// Menus stay below the top bar; the set's menu sits this far left of it.
const MENU_TOP: f32 = 57.0;
const SET_MENU_GAP: f32 = 6.0;
/// The Recent set's menu, of one item, is this much taller than its item and margins (65 in all).
const RECENT_MENU_EXTRA: f32 = 11.0;
/// The set's menu: frosted glass over the canvas, edged.
const SET_MENU_GLASS: menu::Glass =
    menu::Glass { fill: menu::GLASS, edge: Some(menu::EDGE), frost: true, corner: menu::LIBRARY_CORNER, shadow: false };
/// A brush slid left shows three buttons filling its place, this far apart.
const SWIPE_GAP: f32 = 5.5;
const SWIPE_FILL: u32 = 0xFF3F3F3F;
const SWIPE_INK: u32 = 0xFFC5C5C5;
const SWIPE_DELETE: u32 = 0xFFFF3A46;
/// A brush slid right is picked, this fill over its row; it follows the pointer this far.
const PICKED_BRUSH: u32 = 0xFF2C5281;
const PICK_REACH: f32 = 72.0;
/// The set icons to choose from: five across, each cell this big, in a panel this big (edged,
/// nearly solid over the library), 11 left of the set, kept 25 above the window's bottom.
const PICKER_COLUMNS: usize = 5;
const PICKED_SET_ICONS: usize = 42;
const PICKER: (f32, f32) = (250.0, 325.0);
const PICKER_CELL: f32 = 48.0;
const PICKER_INSET: f32 = 11.0;
const PICKER_MARGIN: f32 = 25.0;
const PICKER_GLASS: menu::Glass = menu::Glass {
    fill: Themed(0xFA303335, 0xFA303335),
    edge: Some(menu::EDGE),
    frost: false,
    corner: 26.0,
    shadow: false,
};
/// A press moved this far (points) has gone somewhere; held still this long, a set lifts to be
/// dragged (a brush's menu shows sooner: [`brush_hold`]).
pub(crate) const SLOP: f32 = 8.0;
pub(crate) const HOLD: Duration = Duration::from_millis(400);

/// How long a brush is held still before its menu shows (the core's, as measured).
fn brush_hold() -> Duration {
    Duration::try_from_secs_f64(BRUSH_MENU_HOLD).unwrap_or(HOLD)
}
/// A dragged brush held this long over another set opens it, to be let go among its brushes
/// (measured on the original: 1.76 s).
const SPRING_LOAD: Duration = Duration::from_millis(1800);
/// A press slides its brush once this far sideways (points), going this many times further
/// sideways than up or down: a hand scrolling swings in an arc, and a slide opens onto Delete, so
/// anything less plainly sideways is left to the list.
const SLIDE_SLOP: f32 = 14.0;
const SLIDE_LEAN: f32 = 2.0;
/// Two fingers pinched on a library and let go at this much of their spread at the start (or
/// less) go to every library's card; pinched out on a card past this much, that library opens. A
/// trackpad's pinch is let go once it has been still this long.
const PINCH_TO_LIBRARIES: f32 = 0.66;
const PINCH_TO_LIBRARY: f32 = 2.0;
const PINCH_QUIET: Duration = Duration::from_millis(200);

/// A brush's sample stroke, whether it runs under the name (which then sits on a dark pill), and
/// the frame it was last in sight in.
#[derive(Clone)]
struct Preview {
    texture: TextureHandle,
    shaded: bool,
    seen: u64,
}

/// A worker's stable brush and source, its actual picture (none if drawing failed),
/// and whether it runs under the name. The channel also belongs to one canvas.
type DrawnPreview = (u64, BrushPreviewSource, Option<(egui::ColorImage, bool)>);
type PreviewRequest = ((u32, u32), u64, BrushPreviewSource);

/// A brush file to read: where it is, its name, and whether it is taken out once read (one kept
/// while no canvas was open).
pub struct BrushFileIn {
    pub path: std::path::PathBuf,
    pub name: String,
    pub taken: bool,
}

/// What a plugin's brush engine said of a brush file it had: a title when something went wrong (to
/// be told with an OK), and its text ("120 brushes imported.").
pub type ImportNotice = (Option<String>, String);

/// A batch of brush files read: their brushes (none if Cancel stopped it), and what plugins' brush
/// engines said of them.
type Imported = (Option<Vec<ReadBrushes>>, Vec<ImportNotice>);

/// What reading a batch of brush files came to: whether any brushes came in, whether to say so, and
/// what plugins' brush engines said of them.
pub struct Added {
    pub any: bool,
    pub tell: bool,
    pub notices: Vec<ImportNotice>,
}

/// A file's size as the import card shows it: "199 MB", "4.2 MB", "380 KB".
pub fn file_size(bytes: u64) -> String {
    let mb = bytes as f64 / f64::from(1 << 20);
    if mb >= 10.0 {
        format!("{mb:.0} MB")
    } else if mb >= 1.0 {
        format!("{mb:.1} MB")
    } else {
        format!("{} KB", (bytes as f64 / 1024.0).round().max(1.0))
    }
}

/// What a press on a brush turned out to be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Way {
    Undecided,
    /// Sideways: the brush slides.
    Swipe,
    /// Held still: the brush's menu shows.
    Held,
    /// Held and moved on: the brush is dragged to another place or set.
    Drag,
    /// Up or down first: the list has it, and scrolls.
    Scroll,
}

/// The brushes dragged with brush `held`: those `picked` (all of its set) and it, in their order,
/// when it is one of them (the current brush, `selected`, counts as picked); else it alone.
fn dragged_together(held: (u32, u32), picked: &[(u32, u32)], selected: bool) -> Vec<(u32, u32)> {
    if picked.is_empty() || !(selected || picked.contains(&held)) {
        return vec![held];
    }
    let mut going: Vec<(u32, u32)> = picked.iter().copied().filter(|p| p.0 == held.0).collect();
    if !going.contains(&held) {
        going.push(held);
    }
    going.sort_unstable();
    going
}

/// What brushes dragged in the library are over at `at`, for the core to say where they land
/// ([`menrva_core::brush_drop_place`]): a set's row of `sets` (by place); else, in `list` (the
/// shown set's place, how many brushes it holds and where its list shows; none for the Recent
/// set), the brush of `brushes` (by place) nearest up or down, on its upper or lower half, or with
/// none there the list itself; else nothing.
fn drop_over(
    at: Pos2,
    sets: &[(usize, Rect)],
    list: Option<(u32, u32, Rect)>,
    brushes: &[((u32, u32), Rect)],
) -> Option<BrushDropOver> {
    if let Some(&(set, _)) = sets.iter().find(|(_, r)| r.contains(at)) {
        return Some(BrushDropOver::OnSet { set: u32::try_from(set).ok()? });
    }
    let (shown, count, area) = list?;
    if !area.contains(at) {
        return None;
    }
    // how far up or down from a row (none on it)
    let off = |r: &Rect| (r.top() - at.y).max(at.y - r.bottom()).max(0.0);
    let nearest = brushes.iter().filter(|((set, _), _)| *set == shown).min_by(|a, b| off(&a.1).total_cmp(&off(&b.1)));
    Some(match nearest {
        Some(&((_, index), r)) => BrushDropOver::OnBrush { set: shown, index, lower: at.y > r.center().y },
        None => BrushDropOver::InList { set: shown, count },
    })
}

/// The rows from this frame's already owned snapshots. Borrow them directly:
/// even rows outside the visible clip need their positions, but no separate
/// heap list of borrowed brush/pin pairs is needed just to walk them once.
fn listed_brushes<'a>(
    library: &'a [BrushSetInfo],
    recents: &'a [RecentBrush],
    shown: usize,
    recent: bool,
) -> impl Iterator<Item = (&'a BrushInfo, Option<bool>)> + 'a {
    let recents = if recent { recents } else { &[] };
    let set = if recent { None } else { library.get(shown) };
    recents
        .iter()
        .filter_map(move |r| {
            let b = library.get(r.set as usize)?.brushes.get(r.index as usize)?;
            Some((b, Some(r.pinned)))
        })
        .chain(set.into_iter().flat_map(|set| set.brushes.iter().map(|b| (b, None))))
}

/// The exact previous row materialization for the same-artifact native tests.
#[cfg(test)]
fn former_listed_brushes<'a>(
    library: &'a [BrushSetInfo],
    recents: &'a [RecentBrush],
    shown: usize,
    recent: bool,
) -> Vec<(&'a BrushInfo, Option<bool>)> {
    if recent {
        recents
            .iter()
            .filter_map(|r| {
                let b = library.get(r.set as usize)?.brushes.get(r.index as usize)?;
                Some((b, Some(r.pinned)))
            })
            .collect()
    } else {
        library.get(shown).map(|set| set.brushes.iter().map(|b| (b, None)).collect()).unwrap_or_default()
    }
}

/// The number of the brush at `key` of `library`, as the core knows it by whatever joins or goes
/// (0, no brush's, if there is none there).
fn number_at(library: &[BrushSetInfo], (set, index): (u32, u32)) -> u64 {
    library.get(set as usize).and_then(|s| s.brushes.get(index as usize)).map_or(0, |b| b.id)
}

/// What a press on a brush that has moved `d` (points) from where it went down is, once it can be
/// told: plainly sideways it slides the brush; else, gone up or down, the list has it.
fn way_moved(d: Vec2) -> Option<Way> {
    let (across, along) = (d.x.abs(), d.y.abs());
    if across >= SLIDE_SLOP && across >= along * SLIDE_LEAN {
        Some(Way::Swipe)
    } else if along >= SLOP && across < along * SLIDE_LEAN {
        Some(Way::Scroll)
    } else {
        None
    }
}

/// A press on a brush, followed until let go: which (set and place), where and when it went down,
/// what it became, how far the brush was slid, where on it the press took hold, how far the
/// pointer has moved since the last frame, and how far the list was scrolled.
#[derive(Clone, Copy)]
struct Press {
    list: f32,
    key: (u32, u32),
    id: u64,
    origin: Pos2,
    since: Instant,
    way: Way,
    start: f32,
    grab: Vec2,
    last: Pos2,
}

/// A press on a set, followed until let go: which, where and when it went down, where on it the
/// press took hold, where the pointer is now, whether it was held still long enough to lift the set,
/// and whether it moved first (then it is the list's, to scroll).
#[derive(Clone, Copy)]
struct SetPress {
    set: usize,
    id: u64,
    origin: Pos2,
    since: Instant,
    grab: Vec2,
    last: Pos2,
    lifted: bool,
    spent: bool,
}

/// Two fingers pinching on the library: how far (their spread now, a part of what it was), where
/// (in the panel), when they last moved, and whether on a touch screen (else a trackpad).
#[derive(Clone, Copy)]
struct Pinch {
    zoom: f32,
    at: Pos2,
    last: Instant,
    touch: bool,
}

/// What Delete asks about.
#[derive(Clone)]
enum Deleting {
    Set(u64),
    Brush(u64),
    Picked(Vec<u64>),
    Library(u64),
    /// A changed brush that came with the app, back to how it came (asked as a reset, not a delete).
    Reset(u64),
}

#[cfg(test)]
#[derive(Default)]
struct SlideWidthWork {
    inspected: usize,
    map_payload: usize,
    repaints: usize,
}

#[cfg(test)]
#[derive(Clone, Copy, Debug, Default)]
struct SetRowWork {
    allocated: usize,
    icons: usize,
    names: usize,
    editors: usize,
}

/// The ordinary label is drawn with the bundled Inter-SemiBold at 14 points, at most two
/// rows. These printable ranges (and the generated ellipsis) are covered by that face and
/// do not require system shaping or combining-mark placement. Names outside them retain
/// the former text path: the renderer could use a fallback with a different ink extent.
fn bounded_set_label(name: &str) -> bool {
    name.chars().all(|c| {
        matches!(c,
            ' '..='~' | '\u{00a0}'..='\u{00ac}' | '\u{00ae}'..='\u{0148}' | '\u{014a}'..='\u{017f}'
            | '\u{0391}'..='\u{03a1}' | '\u{03a3}'..='\u{03a9}' | '\u{03b1}'..='\u{03c9}'
            | '\u{0410}'..='\u{044f}' | '\u{2010}'..='\u{2015}' | '\u{2018}'..='\u{201f}'
            | '\u{2020}'..='\u{2022}' | '\u{2026}' | '\u{2032}'..='\u{2034}'
        )
    })
}

/// Whether a set row's box/icon, then its name, can contribute visible ink. The extra
/// row-height halo preserves ordinary glyph overhang and antialiasing at a partial clip;
/// the edit is always run even offscreen, since focus and its eventual commit belong to it.
fn set_row_paint(ui: &Ui, outer: Rect, name: &str, renaming: bool) -> (bool, bool) {
    if renaming {
        return (true, true);
    }
    if !ui.is_visible() {
        return (false, false);
    }
    let ppp = ui.ctx().pixels_per_point();
    let inverse = ui.ctx().layer_transform_from_global(ui.layer_id()).map_or(1.0, |t| t.scaling);
    if !ppp.is_finite() || ppp <= 0.0 || !inverse.is_finite() || inverse <= 0.0 {
        return (true, true);
    }
    // A pixel in local points, including a scaled floating panel. The fill's antialias
    // and the icon are kept near the clip even when the row itself is just outside.
    let pixel = inverse.max(1.0) / ppp;
    let box_visible = ui.is_rect_visible(outer.expand(2.0 * pixel));
    let name_visible =
        box_visible || ui.is_rect_visible(outer.expand(SET_HEIGHT + 4.0 * pixel)) || !bounded_set_label(name);
    (box_visible, name_visible)
}

#[derive(Default)]
pub struct Library {
    /// Floating in a window of its own: what its strips had done to them this frame.
    pub chrome: panel::FloatingChrome,
    /// Hanging from its button, whether a plugin lets it float (its grabber then shows), and while
    /// the grabber is dragged, where the press began and where the pointer is (the window's points).
    pub floats: bool,
    pub undock: Option<(egui::Pos2, egui::Pos2)>,
    /// The set shown, once one is tapped (else the current brush's).
    shown_set: Option<usize>,
    /// The Recent set is shown instead (the brushes last painted with, and those pinned there);
    /// its menu (Clear), and a brush found by Search or Recent to scroll to by its stable number.
    recent: bool,
    recent_menu: Menu,
    found: Option<u64>,
    previews: HashMap<(u32, u32), Option<Preview>>,
    /// Each result, including a refused image, belongs to this exact brush and source.
    preview_owners: HashMap<(u32, u32), (u64, BrushPreviewSource)>,
    /// Keep textures used earlier in the same native frame until that frame is over.
    preview_retired: Vec<Preview>,
    preview_frame: Option<u64>,
    /// A weak token keeps the canvas allocation distinct without keeping its artwork alive.
    preview_session: Weak<CanvasSession>,
    /// The frames shown so far, by which the sample strokes are seen.
    frames: u64,
    /// The brushes in sight without a sample stroke yet, and those being drawn on a thread of
    /// their own (the GPU takes a while over each: the list isn't held up for it).
    wanted: Vec<PreviewRequest>,
    drawing: Option<std::sync::mpsc::Receiver<DrawnPreview>>,
    plus_menu: Menu,
    /// The shown set's menu, and which set it is for.
    set_menu: Menu,
    set_menu_for: Option<u64>,
    /// The set's icons to choose from (Customize icon), and whether it has been scrolled to the
    /// set's own.
    icon_picker: Menu,
    picker_scrolled: bool,
    /// A set renamed in place: which, the name as typed, and whether it has been focused.
    renaming_set: Option<(u64, String, bool)>,
    /// A brush's menu (a brush held), and for which brush (in the Recent set, whether it is
    /// pinned there); a brush renamed in place from it: which, the name as typed, and whether it
    /// has been focused.
    brush_menu: Menu,
    brush_menu_for: Option<(u64, Option<bool>)>,
    renaming_brush: Option<(u64, String, bool)>,
    deleting: Alert,
    delete_what: Option<Deleting>,
    /// Every library's card shows rather than the one in use; the title's menu; the plus's menu
    /// over the cards; a card's menu and for which; a library renamed in place (its place, the
    /// name as typed, and whether it has been focused); where the cards were last drawn.
    showing_libraries: bool,
    title_menu: Menu,
    libraries_plus: Menu,
    card_menu: Menu,
    card_menu_for: Option<u64>,
    renaming_library: Option<(u64, String, bool)>,
    card_rects: Vec<(usize, Rect)>,
    /// The cards' brush strokes, drawn small, by library, set and place (none: it can't be).
    card_previews: HashMap<(u32, u32, u32), Option<TextureHandle>>,
    /// Strokes forgotten in the middle of a frame that may still draw them: let go at the next.
    card_retired: Vec<TextureHandle>,
    /// The cards' strokes still to draw, and those being drawn on a thread of their own (another
    /// library's brushes are read from its file, which can be large).
    card_wanted: Vec<(u32, u32, u32)>,
    card_drawing: Option<std::sync::mpsc::Receiver<libraries::CardStroke>>,
    press: Option<Press>,
    set_press: Option<SetPress>,
    pinch: Option<Pinch>,
    /// How far each brush is slid (points, left negative), and the brush slid open.
    slid: HashMap<(u32, u32), f32>,
    swiped: Option<(u32, u32)>,
    #[cfg(test)]
    former_slide_widths: bool,
    #[cfg(test)]
    slide_width_work: SlideWidthWork,
    /// The brushes of the shown set picked by sliding them right.
    picked: Vec<(u32, u32)>,
    /// Words for the app to show over the canvas (Combine refused), taken by it.
    pub notice: Option<String>,
    /// The brushes a dragged one takes with it (it among them, those picked in its set), in their
    /// order, and the dragged cell's size (its row may go as another set opens); the set it is
    /// over, and since when (held there a moment, it opens).
    dragged_with: Vec<(u32, u32)>,
    /// The numbers of the brushes being dragged, in their set's order.
    dragging: Vec<u64>,
    dragged_size: Vec2,
    spring: Option<(usize, Instant)>,
    /// How far the brushes list is scrolled.
    list_at: f32,
    /// Where the lists stood as the frame that last showed them ended (kept as the library closes,
    /// see [`CanvasSession::library_closed`]), and where they start as it opens, once the lists
    /// show: as they stood (some), or with the shown set and the brush in use scrolled into sight
    /// (none).
    lists_spot: Option<LibraryScroll>,
    opening: Option<Option<LibraryScroll>>,
    /// A dragged brush reaching past the top or bottom of the list scrolls it: which way (-1 up,
    /// 1 down), since when (the interface's time, seconds) and how far it has gone since (points).
    edge_scroll: Option<(i32, f64, f64)>,
    /// Where the sets and the shown set's brushes were last drawn, for a dragged brush to land; and
    /// the shown set's list (its place, how many brushes it holds, where it shows), not the Recent
    /// set's.
    set_rects: Vec<(usize, Rect)>,
    brush_rects: Vec<((u32, u32), Rect)>,
    brush_list: Option<(u32, u32, Rect)>,
    #[cfg(test)]
    former_list_rows: bool,
    #[cfg(test)]
    list_row_snapshot_bytes: usize,
    #[cfg(test)]
    former_set_rows: bool,
    #[cfg(test)]
    set_row_work: SetRowWork,
    /// Where the search's results were last drawn, by brush number (none while it isn't in use).
    result_rects: Vec<(u64, Rect)>,
    /// The brush shown highlighted last frame: the one in use, where it is listed.
    highlighted: Option<(u32, u32)>,
    /// The library changed: the app keeps it; its sample strokes are drawn again next frame (not
    /// dropped in the middle of one that shows them).
    pub changed: bool,
    stale: bool,
    /// The studio asked for: on the brush now chosen, or on one just made (Cancel throws it away).
    pub studio: Option<Option<u64>>,
    /// Brush files read on threads of their own (another app's big ones take a while): each
    /// batch's brushes come back (a file that held none left out; none at all if Cancel stopped
    /// it) with what plugins' brush engines said of them, and whether to say that they came in.
    importing: Vec<(std::sync::mpsc::Receiver<Imported>, bool)>,
    /// A brush file picked from a "+" menu, to be read (with the import card, which the app
    /// shows), and whether to say that its brushes came in.
    picked_file: Option<(std::path::PathBuf, String, bool)>,
    /// The search: what is typed, whether its field has the keys, whether it has come down into
    /// sight, and whether the sets and the brushes were at their tops last frame.
    query: String,
    searching: bool,
    search_down: bool,
    lists_top: (bool, bool),
    /// What the sample strokes are tinted with as a plugin colours them (each brush's, then the
    /// brush in use's), as this frame began; none, as the interface draws them.
    tints: [Option<Color32>; 2],
    /// Whether it was shown this frame and the last (see [`Library::after_frame`]).
    shown_now: bool,
    shown_last: bool,
}

/// A colour (0xRRGGBB) to draw.
pub(crate) fn opaque(rgb: u32) -> Color32 {
    let [_, r, g, b] = rgb.to_be_bytes();
    Color32::from_rgb(r, g, b)
}

impl Library {
    /// The tint of a sample stroke on a row (`selected`: the brush in use's, on the accent), as a
    /// plugin colours it, or as the interface draws it: white, black on the light interface's
    /// rows.
    pub(crate) fn tint(&self, selected: bool) -> Color32 {
        let [each, in_use] = self.tints;
        match if selected { in_use } else { each } {
            Some(tint) => tint,
            None if crate::look::light() && !selected => Color32::BLACK,
            None => Color32::WHITE,
        }
    }

    /// The tool changed: the library shows its brush's set again.
    pub fn tool_changed(&mut self) {
        self.shown_set = None;
    }

    /// The library opens: on the current brush's set (or the Recent set, if that was shown), not
    /// on one tapped last time that the brush didn't come from; its lists as they stood when it
    /// closed on that set, else with the set and the brush in use scrolled into sight.
    pub fn opens(&mut self, session: &CanvasSession) {
        if !self.recent {
            self.shown_set = None;
        }
        let shown = if self.recent { -1 } else { i32::try_from(session.current_brush().set).unwrap_or(i32::MAX) };
        self.opening = Some(session.library_opens(shown));
    }

    /// A frame ends: the library shown last frame and not in this one has closed (hanging from its
    /// button or floating alike), and the core lets go of the canvas its sample strokes are drawn
    /// on. Its strokes stay, so it opens again at once.
    pub fn after_frame(&mut self, session: &CanvasSession) {
        let shown = std::mem::take(&mut self.shown_now);
        if self.shown_last && !shown && std::ptr::eq(self.preview_session.as_ptr(), session) {
            if let Some(spot) = self.lists_spot {
                session.library_closed(spot);
            }
            session.let_go_of_previews();
        }
        self.shown_last = shown;
    }

    /// Leaving the artwork detaches pending row and card work even if the next artwork
    /// never opens the library. Textures already used in this frame are retired, not freed early.
    pub(crate) fn close_preview_owner(&mut self, session: &CanvasSession) {
        if std::ptr::eq(self.preview_session.as_ptr(), session) {
            if (self.shown_now || self.shown_last)
                && let Some(spot) = self.lists_spot
            {
                session.library_closed(spot);
            }
            self.shown_now = false;
            self.shown_last = false;
            self.invalidate_previews();
            self.forget_cards();
            self.preview_session = Weak::new();
        }
    }

    /// A menu or question of the library's is up: a press elsewhere only closes it.
    pub fn modal(&self) -> bool {
        self.plus_menu.is_open()
            || self.set_menu.is_open()
            || self.recent_menu.is_open()
            || self.icon_picker.is_open()
            || self.brush_menu.is_open()
            || self.deleting.is_open()
            || self.title_menu.is_open()
            || self.libraries_plus.is_open()
            || self.card_menu.is_open()
    }

    /// Brush files read where they are on a thread of their own (a brush, set or library file a
    /// brush at a time, never held whole), `card` showing how far it has come (its Cancel stops
    /// it) unless an export has it; their brushes added to the library once read (`added`).
    /// `tell`: say that they came in (else only that they held none).
    pub fn add_brushes(
        &mut self,
        session: &CanvasSession,
        files: Vec<BrushFileIn>,
        tell: bool,
        card: &mut crate::export_card::ExportCard,
    ) {
        if files.is_empty() {
            return;
        }
        let (done, importing) = std::sync::mpsc::channel();
        // plugins' brush engines make theirs of the files there too, with what an import may take;
        // the card says so while they do, with the file's name and size, its pie how much of the
        // file they have read
        let engines = session.brush_engines();
        let reading = BrushFileReading::new();
        let on = Arc::new(std::sync::Mutex::new(String::new()));
        let (shown, named) = (Arc::clone(&reading), Arc::clone(&on));
        let progress = move || match shown.engine_size() {
            0 => shown.progress(),
            _ => shown.engine_progress(),
        };
        let shown = Arc::clone(&reading);
        let detail: crate::export_card::Detail = Box::new(move || {
            let size = shown.engine_size();
            let name = named.lock().map(|n| n.clone()).unwrap_or_default();
            (size > 0).then(|| ("Importing brushes", format!("{name} · {}", file_size(size))))
        });
        let exporting = (!card.busy()).then(|| card.start_importing(progress, detail));
        std::thread::spawn(move || {
            let (read, notices): (Vec<ReadBrushes>, Vec<ImportNotice>) = std::thread::scope(|scope| {
                let (files, reading) = (&files, &reading);
                let worker = scope.spawn(move || {
                    let (mut read, mut notices) = (Vec::new(), Vec::new());
                    for file in files {
                        if let Ok(mut name) = on.lock() {
                            name.clone_from(&file.name);
                        }
                        if let Some(brushes) = read_brushes_from(&file.path, Some(file.name.clone()), reading) {
                            read.push(engines.make_following(brushes, reading));
                        }
                        // what came of it, or why none came (a picture without codes read)
                        notices.extend(reading.notice().map(|text| (reading.notice_title(), text)));
                        if file.taken && !reading.cancelled() {
                            let _ = std::fs::remove_file(&file.path);
                        }
                    }
                    (read, notices)
                });
                // Cancel on the card stops the reading at its next brush
                while !worker.is_finished() {
                    if exporting.as_ref().is_some_and(crate::export_card::Exporting::cancelled) {
                        reading.cancel();
                    }
                    std::thread::sleep(std::time::Duration::from_millis(30));
                }
                worker.join().unwrap_or_default()
            });
            let cancelled = reading.cancelled();
            if let Some(exporting) = &exporting {
                exporting.ended(!cancelled && !read.is_empty());
            }
            let notices = if cancelled { vec![(None, menrva_core::IMPORT_CANCELLED.to_owned())] } else { notices };
            let _ = done.send(((!cancelled).then_some(read), notices));
        });
        self.importing.push((importing, tell));
    }

    /// A brush file picked from a "+" menu, waiting to be read, and whether to say that its
    /// brushes came in.
    pub fn take_picked_file(&mut self) -> Option<(std::path::PathBuf, String, bool)> {
        self.picked_file.take()
    }

    /// Brushes read meanwhile added to the library, each batch's set shown: whether any came in,
    /// and whether to say so. Not while the library holds brushes or sets by their places (a
    /// menu, a question, a set being renamed, a brush or a set pressed, the studio asked for or
    /// open: `studio_open`), which brushes added at the top would move; they wait for that to end.
    pub fn added(&mut self, session: &CanvasSession, studio_open: bool) -> Vec<Added> {
        let holding = self.modal()
            || self.renaming_set.is_some()
            || self.renaming_brush.is_some()
            || self.press.is_some()
            || self.set_press.is_some()
            || self.studio.is_some();
        if studio_open || holding {
            return Vec::new();
        }
        let mut came = Vec::new();
        let mut stopped = Vec::new();
        self.importing.retain(|(r, tell)| match r.try_recv() {
            Ok((Some(read), notices)) => {
                came.push((read, *tell, notices));
                false
            }
            // stopped with Cancel: nothing to add, only that
            Ok((None, notices)) => {
                stopped.push(Added { any: false, tell: false, notices });
                false
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => true,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => false,
        });
        let added =
            came.into_iter().map(|(read, tell, notices)| Added { any: self.add_read(session, read), tell, notices });
        added.chain(stopped).collect()
    }

    /// Brushes read from files added one after another, each into the set the library shows (or
    /// the current brush's) when it is one of ours from before, that set then shown. Whether any
    /// were.
    fn add_read(&mut self, session: &CanvasSession, read: Vec<ReadBrushes>) -> bool {
        let mut any = false;
        for brushes in read {
            let shown = self.shown_set.filter(|_| !self.recent).unwrap_or(session.current_brush().set as usize);
            let shown = session.brush_library().get(shown).map_or(0, |set| set.id);
            if let Some(set) = session.add_read_brushes(brushes, shown) {
                self.shown_set = Some(set as usize);
                self.recent = false;
                any = true;
            }
        }
        if any {
            self.library_changed();
        }
        any
    }

    /// Brush files are still being read, or their brushes wait to be added.
    pub fn importing(&self) -> bool {
        !self.importing.is_empty()
    }

    /// Waits for brush files still being read and adds their brushes (the artwork is closing:
    /// they are kept with the rest).
    pub fn finish_importing(&mut self, session: &CanvasSession) {
        for (importing, _) in std::mem::take(&mut self.importing) {
            if let Ok((Some(read), _)) = importing.recv() {
                self.add_read(session, read);
            }
        }
    }

    /// A brush dragged until it reaches past the top or the bottom of the shown `list` scrolls it
    /// that way, slowly at first and faster the longer it is held there (the core's rule): where
    /// the list is held then, if it is.
    fn edge_scroll(&mut self, ctx: &egui::Context, list: Rect) -> Option<f32> {
        let size = self.dragged_size;
        let Some(p) = self.press.as_mut().filter(|p| p.way == Way::Drag) else {
            self.edge_scroll = None;
            return None;
        };
        let row = Rect::from_min_size(p.last - p.grab, size);
        let way = menrva_core::drag_edge_way(row.top(), row.bottom(), list.top(), list.bottom());
        if way == 0 {
            self.edge_scroll = None;
            return None;
        }
        let now = ctx.input(|i| i.time);
        let (since, gone) = match self.edge_scroll {
            Some((w, since, gone)) if w == way => (since, gone),
            _ => (now, 0.0),
        };
        let scrolled = menrva_core::drag_edge_scrolled(now - since);
        p.list = (p.list + way as f32 * (scrolled - gone) as f32).max(0.0);
        self.edge_scroll = Some((way, since, scrolled));
        ctx.request_repaint();
        Some(p.list)
    }

    /// Where the brushes dragged by `p` land let go at `at` (none: nowhere; see [`drop_over`]).
    fn drop_place(&self, p: Press, at: Pos2) -> Option<BrushDrop> {
        let over = drop_over(at, &self.set_rects, self.brush_list, &self.brush_rects)?;
        menrva_core::brush_drop_place(p.key.0, self.dragged_indices(p), over)
    }

    /// The places in their set of the brushes `p` drags (it, and those going with it).
    fn dragged_indices(&self, p: Press) -> Vec<u32> {
        if self.dragged_with.is_empty() {
            vec![p.key.1]
        } else {
            self.dragged_with.iter().filter(|k| k.0 == p.key.0).map(|k| k.1).collect()
        }
    }

    /// Whether the brushes dragged by `p` would be copied where the pointer is now (onto another
    /// set, or among the brushes of another set it opened), as the green plus on them says.
    fn drop_copies(&self, p: Press) -> bool {
        self.drop_place(p, p.last).is_some_and(|d| d.copies)
    }

    /// The library changed: its sample strokes are drawn again (they go by place), and it is kept.
    pub fn library_changed(&mut self) {
        self.stale = true;
        // The old receiver no longer has publication rights, even if the next consumer
        // is a plugin panel without a visible Brush Library.
        self.drawing = None;
        self.wanted.clear();
        self.forget_cards();
        self.slid.clear();
        self.swiped = None;
        self.picked.clear();
        self.brush_menu.close();
        self.changed = true;
    }

    /// The library changed by brushes dropped in it, which moved its brushes' places as `changes`
    /// say (the core's): as [`Self::library_changed`], but each sample stroke drawn goes with its
    /// brush (a copy takes its original's) rather than every row going blank while all are drawn
    /// again.
    fn library_changed_keeping(&mut self, changes: &[BrushPlaceChange], session: &CanvasSession) {
        let mut moved = HashMap::new();
        let mut owners = HashMap::new();
        if std::ptr::eq(self.preview_session.as_ptr(), session) {
            for c in changes {
                let was = (c.was.set, c.was.index);
                let now = (c.now.set, c.now.index);
                let Some(p) = self.previews.get(&was).and_then(Option::as_ref) else { continue };
                let Some((_, old_source)) = self.preview_owners.get(&was) else { continue };
                let Some((info, source)) = session.brush_preview_owner_at(now.0, now.1) else { continue };
                // A core-issued move or copy may share the texture only for the same look,
                // actual row name, thumbnail and plugin source.
                if info.id == 0 || &source != old_source {
                    continue;
                }
                moved.insert(now, Some(p.clone()));
                owners.insert(now, (info.id, source));
            }
        }
        self.library_changed();
        self.stale = false;
        self.invalidate_previews();
        self.previews = moved;
        self.preview_owners = owners;
    }

    /// Shows the library hanging from `button`; returns where it is (points).
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        look: &mut Look,
        session: &Arc<CanvasSession>,
        hang: panel::Hang,
        backdrops: &mut Vec<f32>,
    ) -> Rect {
        let screen = panel::screen(ctx);
        let top = screen.top() + pc::BAR_HEIGHT;
        let (rect, arrow_x, area) = match hang {
            panel::Hang::Button(button) => {
                let (left, arrow_x) = panel::place(ctx, LIBRARY_WIDTH, button.center().x);
                let rect = Rect::from_min_size(
                    pos2(left, top),
                    vec2(LIBRARY_WIDTH, (screen.bottom() - BOTTOM_MARGIN - top).max(200.0)),
                );
                let rect = panel::hung_rect(ctx, rect, f32::INFINITY, BOTTOM_MARGIN);
                (rect, arrow_x, panel::area(ctx, egui::Id::unique("brush library"), rect))
            }
            panel::Hang::Floating(window) => (
                panel::floating_rect(window),
                0.0,
                panel::floating_area(ctx, egui::Id::unique("floating brush library"), window),
            ),
        };
        self.shown_now = true;
        self.prepare_preview_owner(ctx, session);
        // the sample strokes out of sight past those kept (before any is drawn this frame)
        self.keep_previews_seen(PREVIEWS_KEPT);
        self.frames += 1;
        // tinted as the plugins say by the colour now, the strokes themselves drawn once
        self.tints = [false, true].map(|chosen| session.brush_preview_colour(chosen).map(opaque));
        self.wanted.clear();
        #[cfg(test)]
        {
            self.list_row_snapshot_bytes = 0;
            self.set_row_work = SetRowWork::default();
        }
        let library = session.brush_library();
        self.keep_preview_owners(&library);
        // The chosen brush may have moved since Search or Find selected it, or it may be gone.
        // Resolve its number against this frame's actual library before opening a set.
        let found = self
            .found
            .and_then(|id| library.iter().flat_map(|set| &set.brushes).find(|b| b.id == id).map(|b| (b.set, b.index)));
        if self.found.is_some() {
            self.shown_set = found.map(|f| f.0 as usize);
            if found.is_none() {
                self.found = None;
            }
        }
        self.result_rects.clear();
        let libraries = session.brush_libraries();
        let place = libraries.iter().position(|l| l.current).unwrap_or(0);
        // every library's card, or the one in use with no sets yet, in place of the lists
        let cards = self.showing_libraries || library.is_empty();
        let current = session.current_brush();
        // with the Recent set shown, the current brush's set takes new brushes
        let shown = self
            .shown_set
            .filter(|_| !self.recent)
            .unwrap_or(current.set as usize)
            .min(library.len().saturating_sub(1));
        let recent = self.recent;
        let recents = if recent { session.recent_brushes() } else { Vec::new() };
        self.picked.retain(|p| !recent && p.0 as usize == shown);
        self.settle_slides(ctx);
        // the set a dragged brush or set is over
        let dragging = self.press.filter(|p| p.way == Way::Drag);
        let lifted = self.set_press.filter(|p| p.lifted);
        let taken = self.press.is_some_and(|p| matches!(p.way, Way::Swipe | Way::Held | Way::Drag));
        // a press on a brush holds the list where it was (stopping it if it was running on) until
        // it has gone up or down
        let held_at = self.press.filter(|p| p.way != Way::Scroll).map(|p| p.list);
        let over_set = dragging
            .map(|p| p.last)
            .or(lifted.map(|p| p.last))
            .and_then(|at| self.set_rects.iter().find(|(_, r)| r.contains(at)).map(|(i, _)| *i))
            .filter(|i| lifted.is_none_or(|p| p.set != *i));
        // a dragged brush held over another set a moment opens it, as a tap on it would: the
        // brush last chosen in it (its first, if none) becomes the one in use
        match (dragging, over_set) {
            (Some(_), Some(i)) if i != shown || recent => match self.spring {
                Some((j, since)) if j == i => {
                    if since.elapsed() >= SPRING_LOAD {
                        self.spring = None;
                        self.shown_set = Some(i);
                        self.recent = false;
                        if let Some(b) = library.get(i).and_then(|set| session.brush_set_choice_by_id(set.id)) {
                            session.select_brush_by_id(b.id);
                            self.changed = true;
                        }
                    } else {
                        ctx.request_repaint_after(SPRING_LOAD.saturating_sub(since.elapsed()));
                    }
                }
                _ => {
                    self.spring = Some((i, Instant::now()));
                    ctx.request_repaint_after(SPRING_LOAD);
                }
            },
            _ => self.spring = None,
        }
        let mut set_rects = Vec::new();
        let mut brush_rects = Vec::new();
        let mut brush_list = None;
        let mut highlighted = None;
        let mut plus = Rect::NOTHING;
        let mut lists = Rect::NOTHING;
        let mut set_tapped = None;
        // a brush tapped among the search's results
        let mut found_tapped = None;
        let mut recent_row = None;
        let mut recent_tapped = false;
        let mut brush_tapped = None;
        let mut swipe_chose = None;
        let mut title_row = Rect::NOTHING;
        area.show(ctx, |ui| {
            // nothing under the panel takes a touch
            match hang {
                panel::Hang::Button(_) => {
                    ui.allocate_rect(rect, Sense::click());
                    panel::frame(ui, look, "library frame", rect, arrow_x, backdrops);
                    let body = panel::body_in(ui.ctx(), rect);
                    self.undock = if self.floats { panel::undock_grabber(ui, body) } else { None };
                }
                panel::Hang::Floating(window) => {
                    ui.allocate_rect(window, Sense::click());
                    panel::floating_panel_frame(ui, look, "floating library frame", window, backdrops);
                    self.chrome = panel::floating_chrome(ui, window);
                }
            }
            let body = panel::body_in(ui.ctx(), rect);
            // the library in use's name (typed over while it is renamed), or every library's
            let name = libraries.get(place).map_or("Brush library", |l| l.name.as_str());
            let renaming = !self.showing_libraries
                && self.renaming_library.as_ref().is_some_and(|r| libraries.get(place).is_some_and(|l| l.id == r.0));
            let heading = match (self.showing_libraries, renaming) {
                (true, _) => tr("Brush libraries"),
                (false, true) => "",
                (false, false) => name,
            };
            let (tapped, at) = panel::header_title(ui, look, body, heading, 20.0, true, self.title_menu.is_open());
            title_row = at;
            if tapped {
                self.title_menu.open();
            }
            if renaming {
                let field = Rect::from_min_size(pos2(body.left() + 20.0, body.top() + 17.0), vec2(300.0, 30.0));
                self.rename_field(ui, session, libraries.get(place).map_or(0, |l| l.id), field, 24.0);
            }
            // the plus: new brushes and sets, and importing; over the cards, a new library
            plus = Rect::from_min_size(pos2(body.right() - 12.0 - 41.0, body.top() + 12.0), vec2(41.0, 40.0));
            if self.picked.is_empty() || self.showing_libraries {
                look.icon(ui, &icons::PLUS_MEDIUM, plus.center(), 41.0, argb(PANEL_GLYPH));
                if ui.interact(plus, ui.scope_id().with("plus"), Sense::click()).clicked() {
                    if self.showing_libraries {
                        self.libraries_plus.open();
                    } else {
                        self.plus_menu.open();
                    }
                }
            } else {
                self.picked_actions(ui, session, plus);
            }

            lists = Rect::from_min_max(pos2(body.left(), body.top() + HEADER_HEIGHT), body.max);
            if cards {
                self.libraries_body(ui, look, session, &libraries, lists, shown);
                return;
            }
            // the search: out of sight at first, it comes down as a list is scrolled up past
            // its top, and goes as they scroll down again (unless it is in use)
            let in_use = self.searching || !self.query.is_empty();
            // (by the wheel, or a finger or the mouse pulling a list)
            let pulled = self.press.is_some_and(|p| p.way == Way::Scroll) || self.set_press.is_some_and(|p| p.spent);
            let pull = panel::in_panel_by(ctx, ui.input(|i| i.pointer.delta())).y;
            let wheel = ui.input(|i| i.smooth_scroll_delta.y) + if pulled { pull } else { 0.0 };
            let hover = ui.input(|i| i.pointer.hover_pos()).map(|p| panel::in_panel(ctx, p));
            if !in_use && let Some(p) = hover.filter(|p| lists.contains(*p)) {
                let at_top = if p.x < lists.left() + SETS_WIDTH { self.lists_top.0 } else { self.lists_top.1 };
                if wheel > 0.0 && at_top {
                    self.search_down = true;
                } else if wheel < 0.0 {
                    self.search_down = false;
                }
            }
            let shown_down = in_use || self.search_down;
            let down =
                ui.ctx().animate_bool_with_time(egui::Id::unique("library search"), shown_down, 0.2) * SEARCH_BLOCK;
            if down > 0.0 {
                let block = Rect::from_min_size(
                    pos2(lists.left(), lists.top() + down - SEARCH_BLOCK),
                    vec2(lists.width(), SEARCH_BLOCK),
                );
                self.search_field(ui, block, lists);
            }
            lists.min.y += down;
            if in_use {
                if let Some(id) = self.search_results(ui, session, &library, current.id, lists) {
                    found_tapped = Some(id);
                }
            } else {
                let sets = Rect::from_min_size(lists.min, vec2(SETS_WIDTH, lists.height()));
                let brushes = Rect::from_min_max(pos2(lists.left() + SETS_WIDTH, lists.top()), lists.max);
                if !recent && let (Ok(set), Some(held)) = (u32::try_from(shown), library.get(shown)) {
                    brush_list = Some((set, u32::try_from(held.brushes.len()).unwrap_or(u32::MAX), brushes));
                }
                if SET_COLUMN.value() >> 24 != 0 {
                    ui.painter().rect_filled(sets, 0, argb(SET_COLUMN));
                }
                let corner = panel::POPOVER_CORNER;
                panel::rounded(ui, look, "library brushes", brushes, [0.0, 0.0, corner, 0.0], argb(BRUSH_COLUMN));

                // as it opens: the lists as they stood, or the shown set and the brush in use brought
                // into sight as little as it takes
                let (restore, reveal) = match self.opening.take() {
                    Some(Some(spot)) => (Some(spot), false),
                    Some(None) => (None, true),
                    None => (None, false),
                };
                let sets_out = ui.scope_builder(UiBuilder::new().max_rect(sets), |ui| {
                    let list = ScrollArea::vertical();
                    let list = match restore {
                        Some(spot) => list.vertical_scroll_offset(spot.sets_offset),
                        None => list,
                    };
                    list.id_salt("library sets")
                        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                        // a lifted set is dragged, not the list
                        .scroll_source(if lifted.is_some() {
                            egui::scroll_area::ScrollSource::NONE
                        } else {
                            egui::scroll_area::ScrollSource::default()
                        })
                        .show(ui, |ui| {
                            ui.add_space(12.0);
                            // the brushes last painted with, and those pinned there, above the sets
                            let (response, at) = self.recent_row(ui, look, recent);
                            if reveal && recent {
                                ui.scroll_to_rect(at, None);
                            }
                            recent_row = Some(at);
                            recent_tapped = response.clicked();
                            ui.add_space(12.0);
                            for (i, set) in library.iter().enumerate() {
                                let fill = if over_set == Some(i) { Some(argb(pc::ACCENT)) } else { None };
                                // a lifted set is faint where it was
                                let faint = lifted.is_some_and(|p| p.set == i);
                                let (response, at) = ui
                                    .scope(|ui| {
                                        if faint {
                                            ui.multiply_opacity(0.3);
                                        }
                                        self.set_row(ui, look, session, set, i == shown && !recent, fill)
                                    })
                                    .inner;
                                set_rects.push((i, at));
                                // a brush found (from a search, or the Recent set) shows its set, as
                                // the library opening does
                                if found.is_some_and(|f| f.0 as usize == i) || (reveal && !recent && i == shown) {
                                    ui.scroll_to_rect(at, None);
                                }
                                if self.set_press.is_none()
                                    && self.press.is_none()
                                    && response.is_pointer_button_down_on()
                                    && let Some(p) = response.interact_pointer_pos()
                                {
                                    self.set_press = Some(SetPress {
                                        set: i,
                                        id: set.id,
                                        origin: p,
                                        since: Instant::now(),
                                        grab: p - at.min,
                                        last: p,
                                        lifted: false,
                                        spent: false,
                                    });
                                }
                                if response.clicked() {
                                    set_tapped = Some(i);
                                }
                                ui.add_space(12.0);
                            }
                        })
                });
                let brushes_out = ui.scope_builder(UiBuilder::new().max_rect(brushes), |ui| {
                    let list = ScrollArea::vertical()
                        .id_salt(("library brushes", if recent { usize::MAX } else { shown }))
                        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                        // the list follows a press itself, and carries on when flicked; a brush
                        // slid or dragged keeps it still
                        .scroll_source(if taken {
                            egui::scroll_area::ScrollSource::NONE
                        } else {
                            egui::scroll_area::ScrollSource::ALL
                        });
                    // a dragged brush past the list's top or bottom scrolls it, held where it goes
                    let held_at = self.edge_scroll(ui.ctx(), brushes).or(held_at);
                    let list = match (held_at, restore) {
                        (Some(at), _) => list.vertical_scroll_offset(at),
                        (None, Some(spot)) => list.vertical_scroll_offset(spot.brushes_offset),
                        (None, None) => list,
                    };
                    list.show(ui, |ui| {
                        ui.add_space(9.75);
                        // the Recent set's brushes (pinned there or not), or the shown set's
                        let listed = listed_brushes(&library, &recents, shown, recent);
                        #[cfg(test)]
                        let listed = {
                            let former =
                                self.former_list_rows.then(|| former_listed_brushes(&library, &recents, shown, recent));
                            self.list_row_snapshot_bytes = former
                                .as_ref()
                                .map_or(0, |rows| rows.capacity() * std::mem::size_of::<(&BrushInfo, Option<bool>)>());
                            let mut old = former.map(Vec::into_iter);
                            let mut streamed = listed;
                            std::iter::from_fn(move || match &mut old {
                                Some(rows) => rows.next(),
                                None => streamed.next(),
                            })
                        };
                        for (b, pinned) in listed {
                            // the brush in use, alone: a set opened brings back its own last
                            // choice as the brush, so another set's choice never shows chosen
                            let selected = (b.set, b.index) == (current.set, current.index);
                            if selected {
                                highlighted = Some((b.set, b.index));
                            }
                            let (response, cell) = self.brush_row(ui, look, session, b, selected, pinned);
                            // a brush found from the Recent set is scrolled to in its own; the brush in
                            // use, as the library opens
                            if self.found == Some(b.id) {
                                self.found = None;
                                ui.scroll_to_rect(cell, Some(egui::Align::Center));
                            } else if reveal && selected {
                                ui.scroll_to_rect(cell, None);
                            }
                            brush_rects.push(((b.set, b.index), cell));
                            if let Some(r) = response {
                                if r.0 {
                                    brush_tapped = Some(((b.set, b.index), selected));
                                }
                                if let Some(chose) = r.1 {
                                    swipe_chose = Some(((b.set, b.index), b.name.clone(), chose));
                                }
                            }
                            ui.add_space(BRUSH_GAP);
                        }
                        ui.add_space(12.0 - BRUSH_GAP);
                    })
                });
                self.list_at = brushes_out.inner.state.clamped_offset().y;
                // (scrolled no further than the list goes)
                if let Some(p) = self.press.as_mut().filter(|p| p.way == Way::Drag) {
                    p.list = self.list_at;
                }
                self.lists_spot = Some(LibraryScroll {
                    shown_set: if recent { -1 } else { i32::try_from(shown).unwrap_or(i32::MAX) },
                    sets_first: 0,
                    sets_offset: sets_out.inner.state.clamped_offset().y,
                    brushes_first: 0,
                    brushes_offset: self.list_at,
                });
                self.lists_top =
                    (sets_out.inner.state.clamped_offset().y <= 0.5, brushes_out.inner.state.clamped_offset().y <= 0.5);
            }
            // the dragged brush follows the pointer, over the lists
            if let Some(p) = dragging
                && let Some(b) = library.iter().flat_map(|s| &s.brushes).find(|b| (b.set, b.index) == p.key)
            {
                let at = Rect::from_min_size(p.last - p.grab, self.dragged_size);
                let painter = ui.painter_at(lists);
                painter.rect_filled(at, 12, argb(pc::ACCENT).gamma_multiply(0.9));
                if self.want_preview(ui, session, b, at) {
                    self.preview_in(&painter, (b.set, b.index), at, true);
                }
                let name = one_line(ui, &b.name, 14.0, Weight::SemiBold, Color32::WHITE, at.width() - 28.0);
                crate::look::draw_layout(&painter, at.min + vec2(18.0, 11.0), name, Color32::WHITE);
                // several going together: how many
                if self.dragged_with.len() > 1 {
                    let badge = pos2(at.right() - 20.0, at.top() + 20.0);
                    painter.circle_filled(badge, 12.0, Color32::WHITE);
                    let count = self.dragged_with.len().to_string();
                    text(&painter, badge, Align2::CENTER_CENTER, &count, 13.0, Weight::SemiBold, argb(pc::ACCENT));
                }
                // over another set they would be copied into: a green plus on its corner
                if self.drop_copies(p) {
                    let lands = ui.painter_at(lists.expand(12.0));
                    lands.circle_filled(at.right_top(), 12.0, argb(crate::held_layers::LANDS));
                    text(&lands, at.right_top(), Align2::CENTER_CENTER, "+", 15.0, Weight::Medium, Color32::WHITE);
                }
                ctx.request_repaint();
            }
            // and the lifted set
            if let Some(p) = lifted
                && let Some(set) = library.get(p.set)
            {
                let size = self
                    .set_rects
                    .iter()
                    .find(|(s, _)| *s == p.set)
                    .map_or(vec2(SETS_WIDTH - 24.0, SET_HEIGHT), |(_, r)| r.size());
                let at = Rect::from_min_size(p.last - p.grab, size);
                let painter = ui.painter_at(lists);
                painter.rect_filled(at, 12, argb(pc::ACCENT).gamma_multiply(0.9));
                let icon = icons::SET_ICONS.get(set.icon as usize).unwrap_or(&icons::BRUSH_SET);
                look.icon(ui, icon, pos2(at.left() + 24.0, at.center().y), 40.0, Color32::WHITE);
                let left = at.left() + 4.0 + 40.0 + 1.0;
                let name = one_line(ui, &set.name, 14.0, Weight::SemiBold, Color32::WHITE, at.right() - 8.0 - left);
                crate::look::draw_layout(
                    &painter,
                    pos2(left, at.center().y - name.size().y / 2.0),
                    name,
                    Color32::WHITE,
                );
                ctx.request_repaint();
            }
        });
        self.set_rects = set_rects;
        self.brush_rects = brush_rects;
        self.brush_list = brush_list;
        self.highlighted = highlighted;
        self.draw_previews(ctx, session);
        self.follow_press(ctx, session);
        // a set let go after it was lifted was dragged, not tapped
        if self.follow_set_press(ctx, session, shown) {
            set_tapped = None;
        }

        if let Some(i) = set_tapped {
            if i == shown && !recent {
                self.set_menu_for = library.get(i).map(|set| set.id);
                self.set_menu.open();
            } else {
                self.shown_set = Some(i);
                self.recent = false;
                // the brush last chosen in it becomes the one in use, as it shows highlighted
                if let Some(b) = library.get(i).and_then(|set| session.brush_set_choice_by_id(set.id)) {
                    session.select_brush_by_id(b.id);
                    self.changed = true;
                }
            }
        }
        if recent_tapped {
            if recent {
                self.recent_menu.open();
            } else {
                self.recent = true;
                self.swiped = None;
            }
        }
        if let Some((key, selected)) = brush_tapped {
            // with a brush slid open, a tap only closes it; with brushes picked, only lets them go
            if self.swiped.is_some() {
                self.swiped = None;
            } else if !self.picked.is_empty() {
                self.picked.clear();
            } else {
                session.select_brush_by_id(number_at(&library, key));
                self.changed = true;
                // the brush in use opens in the studio; another becomes the brush
                if selected {
                    self.studio = Some(None);
                }
            }
        }
        // picked from the search, a brush ends it and shows in its own set, chosen there and
        // scrolled to (as the original)
        if let Some(id) = found_tapped {
            self.select_search_result(ctx, session, id);
        }
        if let Some((key, name, chose)) = swipe_chose {
            self.swiped = None;
            let id = number_at(&library, key);
            match chose {
                Swiped::Share => {
                    if let Some(bytes) = session.brush_as_file_by_id(id) {
                        crate::files::save_file(&bytes, &name, "brush", tr("Brush"));
                    }
                }
                Swiped::Duplicate => {
                    if session.duplicate_brush_by_id(id) {
                        self.library_changed();
                    }
                }
                Swiped::Delete => self.ask_delete(Deleting::Brush(id)),
                Swiped::Reset => self.ask_delete(Deleting::Reset(id)),
                // shown in its own set, chosen there
                Swiped::Find => {
                    self.select_found(session, id);
                }
                Swiped::Pin | Swiped::Unpin => {
                    self.changed |= session.pin_recent_brush_by_id(id, matches!(chose, Swiped::Pin));
                }
                Swiped::Clear => self.changed |= session.clear_recent_brush_by_id(id),
            }
        }
        self.plus_menu(ctx, look, session, &library, plus, shown, backdrops);
        self.set_menu(ctx, look, session, &library, backdrops);
        self.title_menu(ctx, look, session, title_row, &libraries, backdrops);
        if let Some(row) = recent_row {
            self.recent_menu(ctx, look, session, row, backdrops);
        }
        self.brush_menu(ctx, look, session, backdrops);
        self.libraries_plus_menu(ctx, look, session, plus, backdrops);
        self.card_menu(ctx, look, session, &libraries, backdrops);
        self.follow_pinch(ctx, session, rect, &libraries);
        if self.deleting.show(ctx, look) == Some(Answer::Action) {
            match self.delete_what.take() {
                Some(Deleting::Set(id)) => {
                    let at = library.iter().position(|set| set.id == id);
                    if let Some(at) = at.filter(|_| session.delete_brush_set_by_id(id)) {
                        self.shown_set = Some(if shown >= at { shown.saturating_sub(1) } else { shown });
                        self.library_changed();
                    }
                }
                Some(Deleting::Brush(id)) if session.delete_brush_by_id(id) => self.library_changed(),
                Some(Deleting::Picked(brushes)) => {
                    for id in brushes {
                        session.delete_brush_by_id(id);
                    }
                    self.library_changed();
                }
                Some(Deleting::Library(id)) if session.delete_brush_library_by_id(id) => {
                    // the one in use may be another now
                    self.shown_set = None;
                    self.library_changed();
                }
                Some(Deleting::Reset(id)) if session.reset_brush_by_id(id) => {
                    self.library_changed();
                    self.changed = true;
                }
                Some(Deleting::Brush(..) | Deleting::Library(_) | Deleting::Reset(..)) | None => {}
            }
        }
        match hang {
            panel::Hang::Button(_) => rect,
            panel::Hang::Floating(window) => window,
        }
    }

    /// In the place of the `plus`: Delete for the picked brushes, and Combine beside it
    /// for one in the current brush's set, it taking the picked brush as its second.
    fn picked_actions(&mut self, ui: &Ui, session: &CanvasSession, plus: Rect) {
        let (right, top) = (plus.right(), plus.top() + 4.0);
        let word = |ui: &Ui, text: &str, at: Rect, salt: &str| {
            let galley = one_line(ui, text, 15.0, Weight::Regular, argb(SWIPE_INK), at.width());
            let middle = at.center() - galley.size() / 2.0;
            crate::look::draw_layout(ui.painter(), middle, galley, argb(SWIPE_INK));
            ui.interact(at, ui.scope_id().with(salt), Sense::click()).clicked()
        };
        let delete = Rect::from_min_size(pos2(right - 63.0, top), vec2(63.0, 32.0));
        if word(ui, "Delete", delete, "delete picked") {
            let library = session.brush_library();
            self.ask_delete(Deleting::Picked(self.picked.iter().map(|&key| number_at(&library, key)).collect()));
        }
        // two picked (the current brush counts): Combine, which a combined one among them refuses
        let current = session.current_brush();
        let pair = match self.picked[..] {
            [key] if key.0 == current.set => Some(key),
            _ => None,
        };
        if let Some(second) = pair {
            let combine = Rect::from_min_size(pos2(delete.left() - 4.0 - 80.0, top), vec2(80.0, 32.0));
            if word(ui, "Combine", combine, "combine picked") {
                let second = number_at(&session.brush_library(), second);
                if let Some(refusal) = session.combine_refusal_by_id(current.id, second) {
                    self.notice = Some(refusal);
                } else if session.combine_brushes_by_id(current.id, second) {
                    self.library_changed();
                }
            }
        }
    }

    fn ask_delete(&mut self, what: Deleting) {
        let title = match what {
            Deleting::Set(_) => tr("Delete this set and its brushes?"),
            Deleting::Brush(..) => tr("Delete this brush?"),
            Deleting::Picked(_) => tr("Delete these brushes?"),
            Deleting::Library(_) => tr("Delete this library?"),
            Deleting::Reset(..) => menrva_core::tr("Reset brush?"),
        };
        let reset = matches!(what, Deleting::Reset(..));
        self.delete_what = Some(what);
        if reset {
            self.deleting.open(
                title,
                menrva_core::tr("Its settings go back to how it came. It can't be undone."),
                "Reset",
                None,
            );
        } else {
            self.deleting.open(title, tr("It can't be brought back."), tr("Delete"), Some(&icons::TRASH));
        }
    }

    /// The plus's menu, hanging below it, their right edges in line: a new brush, a new set, or
    /// brushes from a file.
    #[allow(clippy::too_many_arguments)]
    fn plus_menu(
        &mut self,
        ctx: &egui::Context,
        look: &mut Look,
        session: &Arc<CanvasSession>,
        library: &[BrushSetInfo],
        plus: Rect,
        shown: usize,
        backdrops: &mut Vec<f32>,
    ) {
        let ink = menu::INK;
        // the Recent set holds no brushes of its own to add one to
        let mut entries = vec![
            Entry::Item(&icons::MENU_NEW_BRUSH, menrva_core::message!("Create new brush"), ink),
            Entry::Item(&icons::MENU_NEW_SET, menrva_core::message!("Create new set"), ink),
            Entry::Rule(11.0),
            Entry::Item(&icons::MENU_FOLDER, menrva_core::message!("Import from Files"), ink),
            Entry::Item(&icons::MENU_NEW_SET, menrva_core::message!("Add 100 Oil Brushes"), ink),
            Entry::Rule(11.0),
            Entry::Item(&icons::MENU_NEW_BRUSH, menrva_core::message!("Live Oil / Low"), ink),
            Entry::Item(&icons::MENU_NEW_BRUSH, menrva_core::message!("Live Oil / Body"), ink),
            Entry::Item(&icons::MENU_NEW_BRUSH, menrva_core::message!("Live Oil / Ridge"), ink),
            Entry::Rule(11.0),
            Entry::Item(&icons::MENU_NEW_BRUSH, menrva_core::message!("Live Oil / Round bristles"), ink),
            Entry::Item(&icons::MENU_NEW_BRUSH, menrva_core::message!("Live Oil / Flat bristles"), ink),
            Entry::Item(&icons::MENU_NEW_BRUSH, menrva_core::message!("Live Oil / Fan bristles"), ink),
            Entry::Item(&icons::MENU_NEW_BRUSH, menrva_core::message!("Exit Live Oil"), ink),
        ];
        if self.recent {
            entries.remove(0);
        }
        let size = vec2(menu::LIBRARY_WIDTH, menu::entries_height(&entries));
        let rect = Rect::from_min_size(pos2(plus.right() - size.x, plus.bottom()), size);
        let mut tapped = None;
        self.plus_menu.show(ctx, "library plus menu", rect, rect.right_top(), menu::OVER_A_PANEL, backdrops, |ui| {
            tapped = menu::entries(ui, look, rect, &entries);
        });
        let Some(Entry::Item(_, label, _)) = tapped.and_then(|t| entries.get(t)) else { return };
        self.plus_menu.close();
        match *label {
            // a new brush, opened in the studio
            "Create new brush" => {
                if let Some(id) = library.get(shown).and_then(|set| session.new_brush_by_id(set.id)) {
                    self.library_changed();
                    self.studio = Some(Some(id));
                }
            }
            "Create new set" => {
                let set = session.new_brush_set() as usize;
                self.shown_set = Some(set);
                self.recent = false;
                self.renaming_set = session.brush_library().into_iter().nth(set).map(|s| (s.id, s.name, false));
                self.library_changed();
            }
            "Live Oil / Low" => {
                session.set_live_oil_preset(Some(menrva_core::live_oil::OilReliefPreset::Low));
            }
            "Live Oil / Body" => {
                session.set_live_oil_preset(Some(menrva_core::live_oil::OilReliefPreset::Body));
            }
            "Live Oil / Ridge" => {
                session.set_live_oil_preset(Some(menrva_core::live_oil::OilReliefPreset::Ridge));
            }
            "Live Oil / Round bristles" => {
                session.set_live_oil_preset(Some(menrva_core::live_oil::OilReliefPreset::BristleRound));
            }
            "Live Oil / Flat bristles" => {
                session.set_live_oil_preset(Some(menrva_core::live_oil::OilReliefPreset::BristleFlat));
            }
            "Live Oil / Fan bristles" => {
                session.set_live_oil_preset(Some(menrva_core::live_oil::OilReliefPreset::BristleFan));
            }
            "Exit Live Oil" => {
                session.set_live_oil_preset(None);
            }
            "Add 100 Oil Brushes" => {
                // Current native Brush owner only. No actual oil material /
                // new relief layer is enabled by installing editable recipes.
                if let Some(first) = session.add_oil_study_brushes() {
                    self.shown_set = Some(first as usize);
                    self.recent = false;
                    self.opening = Some(None); // reveal the actual appended sets
                    self.library_changed(); // ordinary native persistence
                }
            }
            _ => {
                let Some((path, name)) = crate::files::pick_path(tr("Import brushes")) else { return };
                self.shown_set = Some(shown);
                self.picked_file = Some((path, name, false));
            }
        }
    }

    /// The shown set's menu, left of it and centred on it: Rename, Duplicate, Customize icon (its
    /// icons to choose from beside it), Share, Delete.
    fn set_menu(
        &mut self,
        ctx: &egui::Context,
        look: &mut Look,
        session: &CanvasSession,
        library: &[BrushSetInfo],
        backdrops: &mut Vec<f32>,
    ) {
        let Some(id) = self.set_menu_for else { return };
        let Some(i) = library.iter().position(|set| set.id == id) else {
            self.set_menu.close();
            self.icon_picker.close();
            return;
        };
        let Some(set_rect) = self.set_rects.iter().find(|(s, _)| *s == i).map(|(_, r)| *r) else { return };
        let ink = menu::INK;
        let own = library.get(i).map_or(0, |s| s.icon as usize);
        let set_icon = icons::SET_ICONS.get(own).unwrap_or(&icons::BRUSH_SET);
        let entries = [
            Entry::Item(&icons::MENU_RENAME, menrva_core::message!("Rename"), ink),
            Entry::Item(&icons::MENU_DUPLICATE, menrva_core::message!("Duplicate"), ink),
            Entry::More(set_icon, menrva_core::message!("Customize icon"), ink),
            menu::DIVIDER,
            Entry::Item(&icons::MENU_SHARE, menrva_core::message!("Share"), ink),
            // the only set too: the library is then left with none
            menu::DIVIDER,
            Entry::Item(&icons::MENU_TRASH, menrva_core::message!("Delete"), menu::DANGER),
        ];
        let size = vec2(menu::LIBRARY_WIDTH, menu::entries_height(&entries));
        let screen = panel::screen(ctx);
        let top = (set_rect.center().y - size.y / 2.0)
            .clamp(screen.top() + MENU_TOP, (screen.bottom() - size.y).max(screen.top() + MENU_TOP));
        let rect = Rect::from_min_size(pos2(set_rect.left() - SET_MENU_GAP - size.x, top), size);
        let mut tapped = None;
        self.set_menu.show(ctx, "library set menu", rect, rect.right_center(), SET_MENU_GLASS, backdrops, |ui| {
            tapped = menu::entries(ui, look, rect, &entries);
        });
        if !self.set_menu.is_open() {
            self.icon_picker.close();
        }
        // the icons to choose from: under the Customize icon row, or over it with no room below
        let row_top = rect.top() + menu::entry_top(&entries, 2);
        let (row_top, row_bottom) = (row_top, row_top + menu::ITEM_HEIGHT);
        let below = row_bottom + PICKER.1 <= screen.bottom() - PICKER_MARGIN;
        let picker = Rect::from_min_size(
            pos2(set_rect.left() - PICKER_INSET, if below { row_bottom } else { row_top - PICKER.1 }),
            vec2(PICKER.0, PICKER.1),
        );
        let mut picked = None;
        let scrolled = self.picker_scrolled;
        self.icon_picker.show(ctx, "set icon picker", picker, picker.min, PICKER_GLASS, backdrops, |ui| {
            picked = icon_grid(ui, look, picker, own, scrolled);
        });
        self.picker_scrolled = self.icon_picker.is_open();
        if let Some(icon) = picked {
            self.icon_picker.close();
            self.set_menu.close();
            if session.set_brush_set_icon_by_id(id, icon as u32) {
                self.library_changed();
            }
            return;
        }
        let Some(Entry::Item(_, label, _) | Entry::More(_, label, _)) = tapped.and_then(|t| entries.get(t)) else {
            return;
        };
        if *label == "Customize icon" {
            if self.icon_picker.is_open() {
                self.icon_picker.close();
            } else {
                self.icon_picker.open();
            }
            return;
        }
        self.set_menu.close();
        match *label {
            "Rename" => {
                let name = library.get(i).map(|s| s.name.clone()).unwrap_or_default();
                self.renaming_set = Some((id, name, false));
            }
            "Duplicate" => {
                if let Some(copy) = session.duplicate_brush_set_by_id(id) {
                    self.shown_set = Some(copy as usize);
                    self.library_changed();
                }
            }
            "Share" => {
                let name = library.get(i).map_or("Brushes", |s| s.name.as_str());
                if let Some(bytes) = session.brush_set_as_file_by_id(id) {
                    crate::files::save_file(&bytes, name, "brushset", tr("Brush set"));
                }
            }
            _ => self.ask_delete(Deleting::Set(id)),
        }
    }

    /// A held brush's menu, under it, their left edges in line: Rename, Duplicate, Share and
    /// Delete; in the Recent set Find, Pin or Unpin, Share and Clear.
    fn brush_menu(&mut self, ctx: &egui::Context, look: &mut Look, session: &CanvasSession, backdrops: &mut Vec<f32>) {
        let Some((id, pinned)) = self.brush_menu_for else { return };
        // where it is now: gone, its menu goes too
        let Some(BrushInfo { set, index, name, .. }) = session.brush_by_id(id) else {
            self.brush_menu.close();
            return;
        };
        let key = (set, index);
        let Some(cell) = self.brush_rects.iter().find(|(k, _)| *k == key).map(|(_, r)| *r) else {
            self.brush_menu.close();
            return;
        };
        let ink = menu::INK;
        let mut entries = match pinned {
            Some(pinned) => vec![
                Entry::Item(&icons::SWIPE_FIND, menrva_core::message!("Find"), ink),
                if pinned {
                    Entry::Item(&icons::SWIPE_UNPIN, menrva_core::message!("Unpin"), ink)
                } else {
                    Entry::Item(&icons::SWIPE_PIN, menrva_core::message!("Pin"), ink)
                },
            ],
            None => {
                vec![
                    Entry::Item(&icons::MENU_RENAME, menrva_core::message!("Rename"), ink),
                    Entry::Item(&icons::MENU_DUPLICATE, menrva_core::message!("Duplicate"), ink),
                ]
            }
        };
        entries.extend([
            menu::DIVIDER,
            Entry::Item(&icons::MENU_SHARE, menrva_core::message!("Share"), ink),
            menu::DIVIDER,
        ]);
        entries.push(match pinned {
            Some(_) => Entry::Item(&icons::MENU_CLEAR, menrva_core::message!("Clear"), ink),
            None => Entry::Item(&icons::MENU_TRASH, menrva_core::message!("Delete"), menu::DANGER),
        });
        let size = vec2(menu::LIBRARY_WIDTH, menu::entries_height(&entries));
        let screen = panel::screen(ctx);
        let top = cell.bottom().clamp(screen.top() + MENU_TOP, (screen.bottom() - size.y).max(screen.top() + MENU_TOP));
        let rect = Rect::from_min_size(pos2(cell.left(), top), size);
        let mut tapped = None;
        self.brush_menu.show(ctx, "library brush menu", rect, rect.left_top(), menu::OVER_A_PANEL, backdrops, |ui| {
            tapped = menu::entries(ui, look, rect, &entries);
        });
        let Some(Entry::Item(_, label, _)) = tapped.and_then(|t| entries.get(t)) else { return };
        self.brush_menu.close();
        match *label {
            "Rename" => self.renaming_brush = Some((id, name, false)),
            "Duplicate" => {
                if session.duplicate_brush_by_id(id) {
                    self.library_changed();
                }
            }
            "Share" => {
                if let Some(bytes) = session.brush_as_file_by_id(id) {
                    crate::files::save_file(&bytes, &name, "brush", tr("Brush"));
                }
            }
            "Delete" => self.ask_delete(Deleting::Brush(id)),
            // shown in its own set, chosen there
            "Find" => {
                self.select_found(session, id);
            }
            "Pin" | "Unpin" => self.changed |= session.pin_recent_brush_by_id(id, *label == "Pin"),
            _ => self.changed |= session.clear_recent_brush_by_id(id),
        }
    }

    /// The Recent set's menu, left of its row and centred on it as a set's: Clear alone.
    fn recent_menu(
        &mut self,
        ctx: &egui::Context,
        look: &mut Look,
        session: &CanvasSession,
        row: Rect,
        backdrops: &mut Vec<f32>,
    ) {
        let entries = [Entry::Item(&icons::MENU_CLEAR, menrva_core::message!("Clear"), menu::INK)];
        let size = vec2(menu::LIBRARY_WIDTH, menu::entries_height(&entries) + RECENT_MENU_EXTRA);
        let screen = panel::screen(ctx);
        let top = (row.center().y - size.y / 2.0)
            .clamp(screen.top() + MENU_TOP, (screen.bottom() - size.y).max(screen.top() + MENU_TOP));
        let rect = Rect::from_min_size(pos2(row.left() - SET_MENU_GAP - size.x, top), size);
        let mut tapped = None;
        self.recent_menu.show(ctx, "library recent menu", rect, rect.right_center(), SET_MENU_GLASS, backdrops, |ui| {
            tapped = menu::entries(ui, look, rect.shrink2(vec2(0.0, RECENT_MENU_EXTRA / 2.0)), &entries);
        });
        if tapped.is_some() {
            self.recent_menu.close();
            session.clear_recent_brushes();
            self.changed = true;
        }
    }

    /// The brushes not being slid go back, or open to their buttons, as they were left.
    fn settle_slides(&mut self, ctx: &egui::Context) {
        #[cfg(test)]
        {
            self.slide_width_work = SlideWidthWork::default();
            if self.former_slide_widths {
                self.settle_slides_former(ctx);
                return;
            }
        }
        if self.slid.is_empty() && self.swiped.is_none() {
            return;
        }
        let dt = ctx.input(|i| i.stable_dt).min(0.05);
        let held = self.press.filter(|p| p.way == Way::Swipe).map(|p| p.key);
        // All closing slides target zero. Only the one open, non-held brush
        // needs its last laid-out width. Search backwards: the old collected
        // map replaced a duplicate key with the last row's width.
        #[cfg(test)]
        let mut inspected = 0;
        let open_width = self
            .swiped
            .filter(|&key| held != Some(key))
            .and_then(|open| {
                self.brush_rects
                    .iter()
                    .rev()
                    .find(|(key, _)| {
                        #[cfg(test)]
                        {
                            inspected += 1;
                        }
                        *key == open
                    })
                    .map(|(_, rect)| rect.width())
            })
            .unwrap_or(0.0);
        #[cfg(test)]
        {
            self.slide_width_work.inspected = inspected;
        }
        let mut keys: Vec<(u32, u32)> = self.slid.keys().copied().collect();
        if let Some(open) = self.swiped
            && !keys.contains(&open)
        {
            keys.push(open);
        }
        for key in keys {
            if held == Some(key) {
                continue;
            }
            let to = if self.swiped == Some(key) { -open_width } else { 0.0 };
            let v = self.slid.entry(key).or_insert(0.0);
            *v += (to - *v) * (dt * 14.0).min(1.0);
            if (to - *v).abs() < 0.5 {
                *v = to;
            } else {
                #[cfg(test)]
                {
                    self.slide_width_work.repaints += 1;
                }
                ctx.request_repaint();
            }
            if *v == 0.0 {
                self.slid.remove(&key);
            }
        }
    }

    /// The exact former width-map path for the same-artifact comparison.
    #[cfg(test)]
    fn settle_slides_former(&mut self, ctx: &egui::Context) {
        let dt = ctx.input(|i| i.stable_dt).min(0.05);
        let widths: HashMap<(u32, u32), f32> = self.brush_rects.iter().map(|(k, r)| (*k, r.width())).collect();
        self.slide_width_work.inspected = self.brush_rects.len();
        self.slide_width_work.map_payload = widths.capacity() * std::mem::size_of::<((u32, u32), f32)>();
        let held = self.press.filter(|p| p.way == Way::Swipe).map(|p| p.key);
        let mut keys: Vec<(u32, u32)> = self.slid.keys().copied().collect();
        if let Some(open) = self.swiped
            && !keys.contains(&open)
        {
            keys.push(open);
        }
        for key in keys {
            if held == Some(key) {
                continue;
            }
            let to = if self.swiped == Some(key) { -widths.get(&key).copied().unwrap_or(0.0) } else { 0.0 };
            let v = self.slid.entry(key).or_insert(0.0);
            *v += (to - *v) * (dt * 14.0).min(1.0);
            if (to - *v).abs() < 0.5 {
                *v = to;
            } else {
                self.slide_width_work.repaints += 1;
                ctx.request_repaint();
            }
            if *v == 0.0 {
                self.slid.remove(&key);
            }
        }
    }

    /// Follows the press on a brush: moved sideways it slides the brush (let go past a third of
    /// the way, it stays open); moved up or down, the list scrolls; held still, its menu shows, and
    /// moved on from there, however long it was held, the brush is dragged and, let go, goes to the
    /// top of the set it is over, or to the place of the brush it is over (a Recent brush stays: the
    /// list scrolls under the menu, which stays).
    fn follow_press(&mut self, ctx: &egui::Context, session: &CanvasSession) {
        let Some(mut p) = self.press else { return };
        let (at, down) = ctx.input(|i| (i.pointer.interact_pos(), i.pointer.primary_down()));
        let at = at.map_or(p.last, |at| panel::in_panel(ctx, at));
        let d = at - p.origin;
        let width = self.brush_rects.iter().find(|(k, _)| *k == p.key).map_or(0.0, |(_, r)| r.width());
        if down {
            match p.way {
                Way::Undecided => {
                    if let Some(way) = way_moved(d) {
                        p.way = way;
                    } else if d.length() > BRUSH_HOLD_SLOP {
                        // going somewhere, not yet plain which way: it is no hold
                    } else if p.since.elapsed() >= brush_hold() {
                        // held still: its menu shows
                        p.way = Way::Held;
                        self.swiped = None;
                        self.open_brush_menu(session, p.id);
                    } else {
                        ctx.request_repaint_after(brush_hold().saturating_sub(p.since.elapsed()));
                    }
                }
                // moved on from there, however long it was held, the menu goes and the brush is
                // dragged (the Recent set's brushes stay where they are: the list has the press and
                // scrolls, the menu staying)
                Way::Held => {
                    let what = brush_hold_move(d.length(), BRUSH_HOLD_SLOP, !self.recent);
                    if what == BrushHoldMove::Leaves {
                        p.way = Way::Scroll;
                    } else if what == BrushHoldMove::Drags {
                        p.way = Way::Drag;
                        self.brush_menu.close();
                        let current = session.current_brush();
                        let selected = (current.set, current.index) == p.key;
                        self.dragged_with = dragged_together(p.key, &self.picked, selected);
                        let library = session.brush_library();
                        self.dragging = self.dragged_with.iter().map(|&key| number_at(&library, key)).collect();
                        self.dragged_size = self
                            .brush_rects
                            .iter()
                            .find(|(k, _)| *k == p.key)
                            .map_or(vec2(240.0, BRUSH_HEIGHT), |(_, r)| r.size());
                        ctx.request_repaint();
                    }
                }
                Way::Swipe => {
                    // the current brush counts as picked already
                    let current = session.current_brush();
                    let closed = self.swiped != Some(p.key) && !self.recent && p.key != (current.set, current.index);
                    let most = if closed { PICK_REACH } else { 0.0 };
                    self.slid.insert(p.key, (p.start + d.x).clamp(-width, most));
                    ctx.request_repaint();
                }
                Way::Scroll => {}
                Way::Drag => ctx.request_repaint(),
            }
            p.last = at;
            self.press = Some(p);
            return;
        }
        self.press = None;
        match p.way {
            Way::Swipe => {
                let slide = self.slid.get(&p.key).copied().unwrap_or(0.0);
                if slide > PICK_REACH / 2.0 {
                    if let Some(at) = self.picked.iter().position(|k| *k == p.key) {
                        self.picked.remove(at);
                    } else {
                        self.picked.push(p.key);
                    }
                }
                let open = self.swiped == Some(p.key);
                let opened = slide < -width / 3.0;
                if opened != open {
                    self.swiped = opened.then_some(p.key);
                }
            }
            Way::Drag => {
                // onto another set: copied to its top; onto a brush of the set shown not among
                // them: above it or below it as the pointer is on its upper or lower half (the
                // first of them there, the rest after it), copied there from another set, moved
                // along their own; into a list away from its brushes, after the last
                let over = drop_over(at, &self.set_rects, self.brush_list, &self.brush_rects);
                let brushes = std::mem::take(&mut self.dragging);
                self.dragged_with.clear();
                // the sample strokes drawn go with their brushes, none drawn again
                let kept: Vec<BrushPlace> = self
                    .previews
                    .iter()
                    .filter(|(_, drawn)| drawn.is_some())
                    .map(|(k, _)| BrushPlace { set: k.0, index: k.1 })
                    .collect();
                let dropped = over.and_then(|over| {
                    let (BrushDropOver::OnSet { set }
                    | BrushDropOver::OnBrush { set, .. }
                    | BrushDropOver::InList { set, .. }) = over;
                    let onto = session.brush_library().get(set as usize)?.id;
                    session.drop_brushes_by_id(brushes, over, onto, kept)
                });
                if let Some(changes) = dropped {
                    self.library_changed_keeping(&changes, session);
                }
            }
            Way::Undecided | Way::Held | Way::Scroll => {}
        }
    }

    /// Two fingers pinching on the library at `rect` (a touch screen's, or a trackpad's under the
    /// pointer): let go pinched in to [`PINCH_TO_LIBRARIES`], every library's card shows; pinched
    /// out past [`PINCH_TO_LIBRARY`] over a card, that library opens. Not while a menu is up.
    fn follow_pinch(
        &mut self,
        ctx: &egui::Context,
        session: &CanvasSession,
        rect: Rect,
        libraries: &[menrva_core::BrushLibraryInfo],
    ) {
        let (touch, trackpad, pointer) = ctx.input(|i| {
            let trackpad = crate::input::trackpad_zoom_delta(&i.events);
            (i.multi_touch(), trackpad, i.pointer.hover_pos())
        });
        let now = Instant::now();
        let modal = self.modal() || self.press.is_some() || self.set_press.is_some();
        match (touch, trackpad) {
            (Some(t), _) => {
                let at = panel::in_panel(ctx, t.center_pos);
                match self.pinch.as_mut().filter(|p| p.touch) {
                    Some(p) => {
                        p.zoom *= t.zoom_delta;
                        p.at = at;
                        p.last = now;
                    }
                    None if !modal && rect.contains(panel::in_panel(ctx, t.start_pos)) => {
                        self.pinch = Some(Pinch { zoom: t.zoom_delta, at, last: now, touch: true });
                    }
                    None => {}
                }
                return;
            }
            (None, Some(z)) => {
                let Some(at) = pointer.map(|p| panel::in_panel(ctx, p)) else { return };
                match self.pinch.as_mut().filter(|p| !p.touch) {
                    Some(p) => {
                        p.zoom *= z;
                        p.last = now;
                    }
                    None if !modal && rect.contains(at) => {
                        self.pinch = Some(Pinch { zoom: z, at, last: now, touch: false });
                    }
                    None => {}
                }
                ctx.request_repaint_after(PINCH_QUIET);
                return;
            }
            (None, None) => {}
        }
        // the fingers lifted (a trackpad's pinch still for a while): where it ended up
        let Some(p) = self.pinch else { return };
        if !p.touch && p.last.elapsed() < PINCH_QUIET {
            ctx.request_repaint_after(PINCH_QUIET.saturating_sub(p.last.elapsed()));
            return;
        }
        self.pinch = None;
        if self.showing_libraries {
            if p.zoom > PINCH_TO_LIBRARY
                && let Some(&(i, _)) = self.card_rects.iter().find(|(_, r)| r.contains(p.at))
            {
                self.open_library(session, libraries, i);
            }
        } else if p.zoom <= PINCH_TO_LIBRARIES {
            self.showing_libraries = true;
            self.renaming_set = None;
            self.renaming_brush = None;
        }
    }

    /// The menu of the brush of number `id` opens (a brush held, or clicked with the secondary
    /// button).
    fn open_brush_menu(&mut self, session: &CanvasSession, id: u64) {
        let pinned =
            self.recent.then(|| session.recent_brushes().iter().find(|r| r.id == id).is_some_and(|r| r.pinned));
        self.brush_menu_for = Some((id, pinned));
        self.brush_menu.open();
    }

    /// Follows the press on a set: moved first, it is left to the list; held still, the set lifts
    /// and follows the pointer and, let go over another set, takes its place (the set shown stays
    /// shown). True when a lifted set was let go.
    fn follow_set_press(&mut self, ctx: &egui::Context, session: &CanvasSession, shown: usize) -> bool {
        let Some(mut p) = self.set_press else { return false };
        let (at, down) = ctx.input(|i| (i.pointer.interact_pos(), i.pointer.primary_down()));
        let at = at.map_or(p.last, |at| panel::in_panel(ctx, at));
        if down {
            if p.lifted {
                ctx.request_repaint();
            } else if !p.spent {
                if (at - p.origin).length() > SLOP {
                    p.spent = true;
                } else if p.since.elapsed() >= HOLD {
                    p.lifted = true;
                    ctx.request_repaint();
                } else {
                    ctx.request_repaint_after(HOLD.saturating_sub(p.since.elapsed()));
                }
            }
            p.last = at;
            self.set_press = Some(p);
            return false;
        }
        self.set_press = None;
        if !p.lifted {
            return false;
        }
        if let Some(&(to, _)) = self.set_rects.iter().find(|(_, r)| r.contains(at))
            && to != p.set
            && session.move_brush_set_by_id(p.id, to as u32)
        {
            let from = p.set;
            self.shown_set = Some(match shown {
                s if s == from => to,
                s if s > from && s <= to => s - 1,
                s if s >= to && s < from => s + 1,
                s => s,
            });
            self.library_changed();
        }
        true
    }

    /// The Recent set's row, as a set's: its hourglass and its name. Returns its response and where
    /// it is.
    fn recent_row(&mut self, ui: &mut Ui, look: &mut Look, selected: bool) -> (egui::Response, Rect) {
        let width = ui.available_width();
        let (outer, response) = ui.allocate_exact_size(vec2(width, SET_HEIGHT), Sense::click());
        let rect = outer.shrink2(vec2(12.0, 0.0));
        ui.painter().rect_filled(rect, 12, panel::row_fill(selected, SET_CELL));
        let ink = if selected { Color32::WHITE } else { argb(PANEL_TITLE) };
        look.icon(ui, &icons::RECENT_SET, pos2(rect.left() + 24.0, rect.center().y), 40.0, ink);
        let name = one_line(ui, "Recent", 14.0, Weight::SemiBold, ink, rect.width() - 53.0);
        let left = rect.left() + 4.0 + 40.0 + 1.0;
        crate::look::draw_layout(ui.painter(), pos2(left, rect.center().y - name.size().y / 2.0), name, ink);
        (response, rect)
    }

    /// A set: its icon and its name (two lines at most), or a field renaming it. Returns its
    /// response and where it is.
    #[allow(clippy::too_many_arguments)]
    fn set_row(
        &mut self,
        ui: &mut Ui,
        look: &mut Look,
        session: &CanvasSession,
        set: &BrushSetInfo,
        selected: bool,
        fill: Option<Color32>,
    ) -> (egui::Response, Rect) {
        let width = ui.available_width();
        let (outer, response) = ui.allocate_exact_size(vec2(width, SET_HEIGHT), Sense::click());
        let rect = outer.shrink2(vec2(12.0, 0.0));
        // All rows still allocate and return the same click response and full geometry.
        // A hidden row is not removed from the list: scrolling, set menus and drop
        // placement use these rectangles, and the separate lifted set paints as before.
        let renaming = self.renaming_set.as_ref().is_some_and(|(id, _, _)| *id == set.id);
        let (box_visible, name_visible) = set_row_paint(ui, outer, &set.name, renaming);
        #[cfg(test)]
        let (box_visible, name_visible) = {
            self.set_row_work.allocated += 1;
            if self.former_set_rows { (true, true) } else { (box_visible, name_visible) }
        };
        if !box_visible && !name_visible {
            return (response, rect);
        }
        let ink = if selected { Color32::WHITE } else { argb(PANEL_TITLE) };
        if box_visible {
            #[cfg(test)]
            {
                self.set_row_work.icons += 1;
            }
            ui.painter().rect_filled(rect, 12, fill.unwrap_or_else(|| panel::row_fill(selected, SET_CELL)));
            // a 40 frame centred 24 in
            let icon = icons::SET_ICONS.get(set.icon as usize).unwrap_or(&icons::BRUSH_SET);
            look.icon(ui, icon, pos2(rect.left() + 24.0, rect.center().y), 40.0, ink);
        }
        let left = rect.left() + 4.0 + 40.0 + 1.0;
        if let Some((_, typed, focused)) = self.renaming_set.as_mut().filter(|(id, _, _)| *id == set.id) {
            #[cfg(test)]
            {
                self.set_row_work.editors += 1;
            }
            let field = Rect::from_min_max(
                pos2(left, rect.center().y - 10.0),
                pos2(rect.right() - 8.0, rect.center().y + 10.0),
            );
            let mut output = egui::TextEdit::singleline(typed)
                .font(Weight::SemiBold.font(14.0))
                .text_color(ink)
                .frame(egui::Frame::NONE)
                .margin(vec2(0.0, 0.0))
                .desired_width(field.width())
                .show(&mut ui.new_child(UiBuilder::new().max_rect(field)));
            if !*focused {
                // the whole name chosen, to type over
                output.response.request_focus();
                let all = CCursorRange::two(CCursor::new(0), CCursor::new(typed.chars().count()));
                output.state.cursor.set_char_range(Some(all));
                output.state.store(ui.ctx(), output.response.id);
                *focused = true;
            } else if output.response.lost_focus() {
                let name = typed.clone();
                self.renaming_set = None;
                if session.rename_brush_set_by_id(set.id, name) {
                    self.library_changed();
                }
            }
            return (response, rect);
        }
        if !name_visible {
            return (response, rect);
        }
        #[cfg(test)]
        {
            self.set_row_work.names += 1;
        }
        let mut job = LayoutJob::default();
        job.append(&set.name, 0.0, format(14.0, Weight::SemiBold, ink));
        job.wrap = TextWrapping {
            max_width: rect.right() - 8.0 - left,
            max_rows: 2,
            break_anywhere: false,
            overflow_character: Some('…'),
        };
        let galley = crate::look::layout_job(ui.painter(), job);
        let at = Align2::LEFT_CENTER.anchor_size(pos2(left, rect.center().y), galley.size());
        crate::look::draw_layout(ui.painter(), at.min, galley, ink);
        (response, rect)
    }

    /// A brush: its sample stroke filling the cell's height (its ends past the cell's sides), under
    /// its name (typed over while it is renamed); slid left, its buttons behind it. `pinned`: in the
    /// Recent set, whether it is pinned there (marked so). Returns whether it was tapped and which
    /// of its buttons was, and where its cell is. Clicked with the secondary button, its menu opens.
    #[allow(clippy::too_many_arguments)]
    fn brush_row(
        &mut self,
        ui: &mut Ui,
        look: &mut Look,
        session: &CanvasSession,
        b: &BrushInfo,
        selected: bool,
        pinned: Option<bool>,
    ) -> (Option<(bool, Option<Swiped>)>, Rect) {
        let row = ui.available_width();
        let (outer, _) = ui.allocate_exact_size(vec2(row, BRUSH_HEIGHT), Sense::hover());
        let cell = outer.shrink2(vec2(12.0, 0.0));
        if !ui.is_rect_visible(outer) {
            return (None, cell);
        }
        let key = (b.set, b.index);
        let slide = self.slid.get(&key).copied().unwrap_or(0.0);
        let at = cell.translate(vec2(slide, 0.0));
        let mut chose = None;
        if slide < 0.0 {
            // a changed brush that came with the app offers Reset too
            let resettable = pinned.is_none() && session.brush_resettable(key.0, key.1);
            chose = swipe_buttons(ui, look, cell, slide, key, pinned, resettable);
        }
        // (only a click: a drag goes through to the list, which scrolls by itself)
        let response = ui.interact(at.intersect(cell), ui.scope_id().with(("brush", key)), Sense::click());
        if response.is_pointer_button_down_on()
            && self.press.is_none()
            && let Some(origin) = ui.input(|i| i.pointer.interact_pos()).map(|p| panel::in_panel(ui.ctx(), p))
        {
            let since = Instant::now();
            self.press = Some(Press {
                list: self.list_at,
                key,
                id: b.id,
                origin,
                since,
                way: Way::Undecided,
                start: slide,
                grab: origin - cell.min,
                last: origin,
            });
        }
        let admitted = self.want_preview(ui, session, b, cell);
        let painter = ui.painter_at(cell);
        // the dragged brushes are faint where they were
        let faint = self.press.is_some_and(|p| p.way == Way::Drag) && self.dragged_with.contains(&key);
        let alpha = if faint { 0.3 } else { 1.0 };
        let picked = self.picked.contains(&key);
        if selected {
            painter.rect_filled(at, 12, argb(pc::ACCENT).gamma_multiply(alpha));
        } else if picked {
            painter.rect_filled(at, 12, argb(PICKED_BRUSH).gamma_multiply(alpha));
        }
        let mut faded = painter.clone();
        faded.multiply_opacity(alpha);
        let shaded = admitted && self.preview_in(&faded, key, at, selected);
        let ink = if selected || picked { Color32::WHITE } else { argb(PANEL_TITLE) }.gamma_multiply(alpha);
        let name_at = at.min + vec2(18.0, 11.75);
        if self.renaming_brush.as_ref().is_some_and(|(id, _, _)| *id == b.id) {
            let field = Rect::from_min_size(name_at, vec2(at.width() - 18.0 - 12.0, 18.0));
            self.brush_name_field(ui, session, field, ink);
        } else {
            let galley = one_line(ui, &b.name, 14.0, Weight::SemiBold, ink, at.width() - 18.0 - 10.0);
            if shaded {
                let pill = Rect::from_min_size(name_at, galley.size()).expand2(vec2(6.0, 2.0));
                painter.rect_filled(pill, pill.height() / 2.0, argb(NAME_PILL).gamma_multiply(alpha));
            }
            crate::look::draw_layout(&painter, name_at, galley, ink);
        }
        if response.secondary_clicked() {
            self.swiped = None;
            self.open_brush_menu(session, b.id);
        }
        // a pinned brush's mark, at the cell's top right
        if pinned == Some(true) {
            let mut marked = ui.new_child(UiBuilder::new().max_rect(cell));
            marked.set_clip_rect(cell.intersect(ui.clip_rect()));
            look.icon(&marked, &icons::PIN_MARK, pos2(at.right() - 11.0 - 8.0, at.top() + 12.5 + 8.0), 16.0, ink);
        }
        let tapped = response.clicked() && self.press.is_none_or(|p| p.way == Way::Undecided);
        (Some((tapped, chose)), cell)
    }

    /// The panel closed: a name still being typed is its brush's, set's or library's (its field goes
    /// before it can say it let go).
    pub fn keep_typed_name(&mut self, session: &CanvasSession) {
        let mut renamed = false;
        if let Some((set, name, true)) = self.renaming_set.take() {
            renamed |= session.rename_brush_set_by_id(set, name);
        }
        if let Some((brush, name, true)) = self.renaming_brush.take() {
            renamed |= session.rename_brush_by_id(brush, name);
        }
        if let Some((library, name, true)) = self.renaming_library.take() {
            renamed |= session.rename_brush_library_by_id(library, name);
        }
        if renamed {
            self.library_changed();
        }
    }

    /// The brush being renamed: its name typed over at `field`, all of it chosen to start with; the
    /// name it has when the field lets go of the keys is its own.
    fn brush_name_field(&mut self, ui: &mut Ui, session: &CanvasSession, field: Rect, ink: Color32) {
        let Some((id, typed, focused)) = self.renaming_brush.as_mut() else { return };
        let mut output = egui::TextEdit::singleline(typed)
            .font(Weight::SemiBold.font(14.0))
            .text_color(ink)
            .frame(egui::Frame::NONE)
            .margin(vec2(0.0, 0.0))
            .desired_width(field.width())
            .show(&mut ui.new_child(UiBuilder::new().max_rect(field)));
        if !*focused {
            // the whole name chosen, to type over
            output.response.request_focus();
            let all = CCursorRange::two(CCursor::new(0), CCursor::new(typed.chars().count()));
            output.state.cursor.set_char_range(Some(all));
            output.state.store(ui.ctx(), output.response.id);
            *focused = true;
        } else if output.response.lost_focus() {
            let (id, name) = (*id, typed.clone());
            self.renaming_brush = None;
            if session.rename_brush_by_id(id, name) {
                self.library_changed();
            }
        }
    }

    /// Asks for a brush's sample stroke when in sight. Only a receipt for the actual current
    /// source may be painted, not another brush at the same numeric place.
    fn want_preview(&mut self, ui: &Ui, session: &CanvasSession, b: &BrushInfo, cell: Rect) -> bool {
        let key = (b.set, b.index);
        if !ui.is_rect_visible(cell) {
            return false;
        }
        let Some((current, source)) = session.brush_preview_owner_at(key.0, key.1) else {
            self.retire_preview(key);
            return false;
        };
        if b.id == 0 || current.id != b.id || current.name != b.name {
            self.retire_preview(key);
            return false;
        }
        self.want_preview_owner(key, current.id, source);
        true
    }

    fn want_preview_owner(&mut self, key: (u32, u32), id: u64, source: BrushPreviewSource) {
        if self.preview_owners.get(&key).is_none_or(|(owner, stamp)| *owner != id || stamp != &source) {
            self.retire_preview(key);
        }
        match self.previews.get_mut(&key) {
            Some(Some(p)) => p.seen = self.frames,
            Some(None) => {}
            None => {
                if !self.wanted.iter().any(|(_, owner, stamp)| *owner == id && stamp == &source) {
                    self.wanted.push((key, id, source));
                }
            }
        }
    }

    fn retire_preview(&mut self, key: (u32, u32)) {
        self.preview_owners.remove(&key);
        if let Some(Some(previous)) = self.previews.remove(&key) {
            self.preview_retired.push(previous);
        }
    }

    fn invalidate_previews(&mut self) {
        self.preview_retired.extend(self.previews.drain().filter_map(|(_, p)| p));
        self.preview_owners.clear();
        self.drawing = None;
        self.wanted.clear();
    }

    /// Both the ordinary library and plugin-only panels enter here before consuming any cache,
    /// wanted list or completed worker. A retired canvas's channel is never reattached.
    fn prepare_preview_owner(&mut self, ctx: &egui::Context, session: &Arc<CanvasSession>) {
        let frame = ctx.cumulative_frame_nr();
        if self.preview_frame != Some(frame) {
            self.preview_frame = Some(frame);
            self.preview_retired.clear();
            self.card_retired.clear();
        }
        let switched = !std::ptr::eq(self.preview_session.as_ptr(), Arc::as_ptr(session));
        let stale = std::mem::take(&mut self.stale);
        if switched {
            self.preview_session = Arc::downgrade(session);
            self.forget_cards();
        }
        if switched || stale {
            self.invalidate_previews();
            ctx.request_repaint();
        }
    }

    /// Offscreen entries also must not become another brush's when a later native drop remaps
    /// the entries that are already kept. Visible rows test their current source before use.
    fn keep_preview_owners(&mut self, library: &[BrushSetInfo]) {
        let previews = &mut self.previews;
        let retired = &mut self.preview_retired;
        self.preview_owners.retain(|key, (id, _)| {
            let keep = number_at(library, *key) == *id;
            if !keep && let Some(Some(p)) = previews.remove(key) {
                retired.push(p);
            }
            keep
        });
    }

    /// Lets go of the sample strokes' pictures out of sight last frame past `most` kept, the
    /// longest unseen first: one scrolled back into sight is asked for again (and comes from the
    /// strokes the session keeps, drawn already).
    fn keep_previews_seen(&mut self, most: usize) {
        let held = self.previews.values().filter(|p| p.is_some()).count();
        if held <= most {
            return;
        }
        // (called before the frame's count goes up: those seen last frame were seen at it)
        let last = self.frames;
        let mut unseen: Vec<(u64, (u32, u32))> = self
            .previews
            .iter()
            .filter_map(|(k, p)| p.as_ref().filter(|p| p.seen < last).map(|p| (p.seen, *k)))
            .collect();
        unseen.sort_unstable();
        for (_, key) in unseen.into_iter().take(held - most) {
            self.preview_owners.remove(&key);
            self.previews.remove(&key);
        }
    }

    /// Lets go of every sample stroke's picture, the cards' too (the GPU short of memory): those in
    /// sight are asked for again, and come from the strokes the session keeps. Between frames only,
    /// as one may draw them.
    pub fn let_go_of_previews(&mut self) {
        self.previews.clear();
        self.preview_owners.clear();
        self.preview_retired.clear();
        self.drawing = None;
        self.wanted.clear();
        self.card_previews.clear();
        self.card_retired.clear();
        self.card_drawing = None;
        self.card_wanted.clear();
    }

    #[cfg(test)]
    fn seed_preview(&mut self, session: &Arc<CanvasSession>, key: (u32, u32), preview: Option<Preview>) {
        self.preview_session = Arc::downgrade(session);
        let (info, source) = session.brush_preview_owner_at(key.0, key.1).unwrap();
        self.preview_owners.insert(key, (info.id, source));
        self.previews.insert(key, preview);
    }

    /// How many sample strokes' pictures are held.
    #[cfg(test)]
    fn previews_held(&self) -> usize {
        self.previews.values().filter(|p| p.is_some()).count()
    }

    /// The sample strokes of `brushes` (their places and names) for a plugin's panel, as drawn so
    /// far: those not drawn yet are drawn on the library's thread, a frame asked for as they come.
    pub fn panel_strokes(
        &mut self,
        ctx: &egui::Context,
        session: &Arc<CanvasSession>,
        brushes: &[((u32, u32), String)],
    ) -> crate::actions::Strokes {
        self.prepare_preview_owner(ctx, session);
        let mut requested = Vec::new();
        for (key, name) in brushes {
            let Some((info, source)) = session.brush_preview_owner_at(key.0, key.1) else {
                self.retire_preview(*key);
                continue;
            };
            if info.id == 0 || &info.name != name {
                continue;
            }
            self.want_preview_owner(*key, info.id, source.clone());
            requested.push((*key, info.id, source));
        }
        self.draw_previews(ctx, session);
        requested
            .into_iter()
            .filter_map(|(key, id, source)| {
                if self.preview_owners.get(&key).is_none_or(|(owner, stamp)| *owner != id || stamp != &source) {
                    return None;
                }
                Some((key, self.previews.get(&key)?.as_ref()?.texture.id()))
            })
            .collect()
    }

    /// Takes the sample strokes drawn so far, and has those wanted drawn on a thread of their own.
    fn draw_previews(&mut self, ctx: &egui::Context, session: &Arc<CanvasSession>) {
        self.prepare_preview_owner(ctx, session);
        // Take the receiver while admitting results so retiring a replaced texture never
        // borrows its channel. At most one batch is pending.
        if let Some(drawing) = self.drawing.take() {
            loop {
                match drawing.try_recv() {
                    Ok((id, source, drawn)) => {
                        let Some((info, current)) = session.brush_preview_owner(id) else { continue };
                        if source != current {
                            continue;
                        }
                        let key = (info.set, info.index);
                        if self.preview_owners.get(&key).is_some_and(|(owner, stamp)| *owner == id && stamp == &source)
                            && self.previews.get(&key).is_some_and(Option::is_some)
                        {
                            continue;
                        }
                        self.retire_preview(key);
                        let preview = drawn.map(|(image, shaded)| {
                            let texture = ctx.load_texture(format!("brush {key:?}"), image, TextureOptions::LINEAR);
                            Preview { texture, shaded, seen: self.frames }
                        });
                        self.previews.insert(key, preview);
                        self.preview_owners.insert(key, (id, source));
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => {
                        self.drawing = Some(drawing);
                        break;
                    }
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => break,
                }
            }
        }
        let owners = &self.preview_owners;
        self.wanted
            .retain(|(key, id, source)| owners.get(key).is_none_or(|(owner, stamp)| owner != id || stamp != source));
        if self.drawing.is_none() && !self.wanted.is_empty() {
            let (done, drawing) = std::sync::mpsc::channel();
            let batch: Vec<_> = self.wanted.drain(..self.wanted.len().min(PREVIEWS_AT_A_TIME)).collect();
            let session = Arc::clone(session);
            let started = std::thread::Builder::new().name("brush previews".into()).spawn(move || {
                for (_, id, source) in batch {
                    let Some((info, issued, picture)) = session.brush_preview_owned(id, &source, PREVIEW.0, PREVIEW.1)
                    else {
                        continue;
                    };
                    let drawn = picture.map(|t| {
                        let shaded = under_name(&t.rgba, &info.name);
                        let size = [t.width as usize, t.height as usize];
                        (egui::ColorImage::from_rgba_premultiplied(size, &t.rgba), shaded)
                    });
                    // The result belongs only to its admitted source and this original channel.
                    if done.send((id, issued, drawn)).is_err() {
                        return;
                    }
                }
            });
            match started {
                Ok(_) => self.drawing = Some(drawing),
                Err(e) => log::warn!("the brushes' sample strokes aren't drawn: {e}"),
            }
        }
        if self.drawing.is_some() {
            ctx.request_repaint_after(PREVIEW_LOOK);
        }
    }

    /// The search field in `block` (shown where it overlaps `clip`): a magnifier, what is typed
    /// (or "Search"), and once typed, a button that clears it. Enter, Escape or a press elsewhere
    /// leaves it.
    fn search_field(&mut self, ui: &mut Ui, block: Rect, clip: Rect) {
        let field = Rect::from_min_max(block.min + vec2(12.0, 10.0), pos2(block.right() - 12.0, block.top() + 50.0));
        let hint = argb(SEARCH_HINT);
        let mut inside = ui.new_child(UiBuilder::new().max_rect(field));
        inside.set_clip_rect(clip.intersect(field));
        let painter = inside.painter().clone();
        painter.rect_filled(field, 10, argb(SEARCH_FILL));
        // a magnifier: a ring and its handle
        let c = pos2(field.left() + 41.0 * 0.47, field.top() + 40.0 * 0.46);
        painter.circle_stroke(c, 7.0, egui::Stroke::new(2.0, hint));
        let d = 7.0 * std::f32::consts::FRAC_1_SQRT_2;
        painter.line_segment([c + vec2(d, d), c + vec2(d + 5.0, d + 5.0)], egui::Stroke::new(2.4, hint));
        let clear = (!self.query.is_empty())
            .then(|| Rect::from_center_size(pos2(field.right() - 5.0 - 9.5, field.center().y), vec2(19.0, 18.0)));
        let words = Rect::from_min_max(
            pos2(field.left() + 41.0, field.top()),
            pos2(clear.map_or(field.right() - 8.0, |r| r.left() - 6.0), field.bottom()),
        );
        if self.query.is_empty() {
            text(&painter, words.left_center(), Align2::LEFT_CENTER, tr("Search"), 17.0, Weight::Regular, hint);
        }
        let edit = egui::TextEdit::singleline(&mut self.query)
            .frame(egui::Frame::NONE)
            .font(Weight::Regular.font(17.0))
            .text_color(Color32::WHITE)
            .align(Align2::LEFT_CENTER)
            .min_size(words.size())
            .desired_width(words.width())
            .show(&mut inside.new_child(UiBuilder::new().max_rect(words)));
        // taking or leaving the keys changes what shows: drawn again now
        if self.searching != edit.response.has_focus() {
            self.searching = edit.response.has_focus();
            ui.ctx().request_repaint();
        }
        if let Some(clear) = clear {
            // a filled circle with a cross through it
            painter.circle_filled(clear.center(), 9.0, hint);
            let k = 3.5;
            for s in [1.0, -1.0] {
                let (a, b) = (clear.center() + vec2(-k, -k * s), clear.center() + vec2(k, k * s));
                painter.line_segment([a, b], egui::Stroke::new(1.8, argb(CLEAR_CROSS)));
            }
            if inside.interact(clear, inside.scope_id().with("clear search"), Sense::click()).clicked() {
                self.query.clear();
            }
        }
    }

    /// Selects a brush by its live number. If it is gone (including a different library now in
    /// use), there is nothing to reveal. Otherwise the next shown frame finds its actual set.
    fn select_found(&mut self, session: &CanvasSession, id: u64) -> bool {
        if !session.select_brush_by_id(id) {
            return false;
        }
        self.recent = false;
        self.shown_set = None;
        self.found = Some(id);
        self.changed = true;
        true
    }

    /// A result ends Search only after the core has actually selected its brush.
    fn select_search_result(&mut self, ctx: &egui::Context, session: &CanvasSession, id: u64) {
        if self.select_found(session, id) {
            self.query.clear();
            self.searching = false;
            self.search_down = false;
            ctx.memory_mut(|m| m.stop_text_input());
            ctx.request_repaint();
        }
    }

    /// The brushes of every set whose name holds the search, two to a row in `area`; returns the
    /// number of the one tapped. None found (or nothing typed yet): "No results".
    fn search_results(
        &mut self,
        ui: &mut Ui,
        session: &CanvasSession,
        library: &[BrushSetInfo],
        current: u64,
        area: Rect,
    ) -> Option<u64> {
        let query = self.query.trim().to_lowercase();
        let found: Vec<&BrushInfo> = if query.is_empty() {
            Vec::new()
        } else {
            library.iter().flat_map(|s| &s.brushes).filter(|b| b.name.to_lowercase().contains(&query)).collect()
        };
        if found.is_empty() {
            let at = pos2(area.center().x, area.top() + 24.0);
            text(ui.painter(), at, Align2::CENTER_TOP, tr("No results"), 15.0, Weight::Medium, argb(PANEL_TITLE));
            return None;
        }
        let mut tapped = None;
        ui.scope_builder(UiBuilder::new().max_rect(area), |ui| {
            ScrollArea::vertical()
                .id_salt("library results")
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .show(ui, |ui| {
                    ui.add_space(11.0);
                    let width = (area.width() - 12.0 * 2.0 - 6.0) / 2.0;
                    for pair in found.chunks(2) {
                        let (row, _) = ui.allocate_exact_size(vec2(area.width(), RESULT_HEIGHT), Sense::hover());
                        for (k, b) in pair.iter().enumerate() {
                            let tile = Rect::from_min_size(
                                pos2(row.left() + 12.0 + (width + 6.0) * k as f32, row.top()),
                                vec2(width, RESULT_HEIGHT),
                            );
                            let key = (b.set, b.index);
                            let selected = b.id != 0 && b.id == current;
                            self.result_rects.push((b.id, tile));
                            let admitted = self.want_preview(ui, session, b, tile);
                            let painter = ui.painter_at(tile);
                            painter.rect_filled(tile, 12, if selected { argb(pc::ACCENT) } else { argb(RESULT_FILL) });
                            let shaded = admitted && self.preview_in(&painter, key, tile, selected);
                            let ink = if selected { Color32::WHITE } else { argb(PANEL_TITLE) };
                            let galley = one_line(ui, &b.name, 14.0, Weight::SemiBold, ink, tile.width() - 14.0 - 10.0);
                            let name_at = tile.min + vec2(14.0, 11.0);
                            if shaded {
                                let pill = Rect::from_min_size(name_at, galley.size()).expand2(vec2(6.0, 2.0));
                                painter.rect_filled(pill, pill.height() / 2.0, argb(NAME_PILL));
                            }
                            crate::look::draw_layout(&painter, name_at, galley, ink);
                            // egui holds this widget's ID from press to release. Its row could
                            // acquire a different brush meanwhile, but not this brush's number.
                            if b.id != 0
                                && ui.interact(tile, ui.scope_id().with(("result", b.id)), Sense::click()).clicked()
                            {
                                tapped = Some(b.id);
                            }
                        }
                        ui.add_space(6.0);
                    }
                    ui.add_space(12.0 - 6.0);
                });
        });
        tapped
    }

    /// Draws brush `key`'s sample stroke filling `at`'s height (white on blue when `selected`,
    /// black on the light interface's rows); returns whether it runs under the name.
    fn preview_in(&self, painter: &egui::Painter, key: (u32, u32), at: Rect, selected: bool) -> bool {
        let Some(Some(p)) = self.previews.get(&key) else { return false };
        let (pw, ph) = (PREVIEW.0 as f32, PREVIEW.1 as f32);
        let k = (at.width() / pw).max(at.height() / ph);
        let shown = Rect::from_center_size(at.center(), vec2(pw * k, ph * k));
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        painter.image(p.texture.id(), shown, uv, self.tint(selected));
        p.shaded
    }
}

/// The set icons to choose from, five across in `rect` (scrolled at first to put `own` a few rows
/// down, unless `scrolled` already): `own` blue. Returns the one tapped.
fn icon_grid(ui: &mut Ui, look: &mut Look, rect: Rect, own: usize, scrolled: bool) -> Option<usize> {
    let inner = rect.shrink(3.0);
    let cell_w = inner.width() / PICKER_COLUMNS as f32;
    let mut picked = None;
    ui.scope_builder(UiBuilder::new().max_rect(inner), |ui| {
        let mut area = ScrollArea::vertical()
            .id_salt("set icons")
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden);
        if !scrolled {
            // an icon that isn't one of these starts it at the top
            let first = if own < PICKED_SET_ICONS { (own / PICKER_COLUMNS).saturating_sub(3) } else { 0 };
            area = area.vertical_scroll_offset(first as f32 * cell_w);
        }
        area.show(ui, |ui| {
            let rows = PICKED_SET_ICONS.div_ceil(PICKER_COLUMNS);
            let (all, _) = ui.allocate_exact_size(vec2(inner.width(), rows as f32 * cell_w), Sense::hover());
            for k in 0..PICKED_SET_ICONS {
                let (col, row) = (k % PICKER_COLUMNS, k / PICKER_COLUMNS);
                let slot =
                    Rect::from_min_size(all.min + vec2(col as f32 * cell_w, row as f32 * cell_w), vec2(cell_w, cell_w));
                let cell = Rect::from_center_size(slot.center(), vec2(PICKER_CELL, PICKER_CELL));
                if k == own {
                    ui.painter().rect_filled(cell, 21, argb(pc::ACCENT));
                }
                if let Some(icon) = icons::SET_ICONS.get(k) {
                    look.icon(ui, icon, cell.center(), 40.0, Color32::WHITE);
                }
                if ui.interact(cell, ui.scope_id().with(("set icon", k)), Sense::click()).clicked() {
                    picked = Some(k);
                }
            }
        });
    });
    picked
}

/// What a slid brush's buttons do.
#[derive(Clone, Copy)]
enum Swiped {
    Share,
    Duplicate,
    Reset,
    Delete,
    Find,
    Pin,
    Unpin,
    Clear,
}

/// A slid brush's buttons, filling its cell: Share, Duplicate, Reset (if `resettable`: a changed
/// brush that came with the app) and Delete; in the Recent set (`pinned` there or not) Find, Pin or
/// Unpin, and Clear. Returns the one tapped.
/// The buttons of a brush slid `slide` points (left negative) off its `cell`, in their places there: only
/// the part it has slid off shows, the rest under it hidden. (They showed whole under a brush slid at
/// all, through its clear row: all but the brush in use's, so a slide showed them at once under its
/// name and stroke rather than the brush going off them.)
fn swipe_buttons(
    ui: &Ui,
    look: &mut Look,
    cell: Rect,
    slide: f32,
    key: (u32, u32),
    pinned: Option<bool>,
    resettable: bool,
) -> Option<Swiped> {
    let shown = Rect::from_min_max(pos2((cell.right() + slide).max(cell.left()), cell.top()), cell.max);
    if shown.width() <= 0.0 {
        return None;
    }
    let painter = ui.painter_at(shown);
    let buttons = match pinned {
        None => {
            let mut list = vec![
                (&icons::SWIPE_SHARE, "Share", SWIPE_FILL, SWIPE_INK, Swiped::Share),
                (&icons::SWIPE_DUPLICATE, "Duplicate", SWIPE_FILL, SWIPE_INK, Swiped::Duplicate),
            ];
            if resettable {
                list.push((&icons::SWIPE_RESET, "Reset", SWIPE_FILL, SWIPE_INK, Swiped::Reset));
            }
            list.push((&icons::SWIPE_TRASH, "Delete", SWIPE_DELETE, 0xFFFFFFFF, Swiped::Delete));
            list
        }
        Some(pinned) => vec![
            (&icons::SWIPE_FIND, "Find", SWIPE_FILL, SWIPE_INK, Swiped::Find),
            if pinned {
                (&icons::SWIPE_UNPIN, "Unpin", SWIPE_FILL, SWIPE_INK, Swiped::Unpin)
            } else {
                (&icons::SWIPE_PIN, "Pin", SWIPE_FILL, SWIPE_INK, Swiped::Pin)
            },
            (&icons::SWIPE_CLEAR, "Clear", SWIPE_FILL, SWIPE_INK, Swiped::Clear),
        ],
    };
    let n = buttons.len() as f32;
    let w = (cell.width() - SWIPE_GAP * (n - 1.0)) / n;
    let mut chose = None;
    for (i, (icon, label, fill, ink, does)) in buttons.into_iter().enumerate() {
        let rect =
            Rect::from_min_size(pos2(cell.left() + (w + SWIPE_GAP) * i as f32, cell.top()), vec2(w, cell.height()));
        painter.rect_filled(rect, 16, argb(fill));
        // 19 across, the label under it, the two in the middle (5 down)
        let middle = rect.center().y + 2.5;
        look.icon_on(ui, &painter, icon, pos2(rect.center().x, middle - 9.5 - 1.0), 19.0, argb(ink));
        text(&painter, pos2(rect.center().x, middle + 1.0), Align2::CENTER_TOP, label, 14.0, Weight::Medium, argb(ink));
        let touched = rect.intersect(shown);
        if touched.is_positive()
            && ui.interact(touched, ui.scope_id().with(("swipe", key, i)), Sense::click()).clicked()
        {
            chose = Some(does);
        }
    }
    chose
}

fn format(size: f32, weight: Weight, colour: Color32) -> TextFormat {
    TextFormat { font_id: weight.font(size), color: colour, extra_letter_spacing: -0.045 * size, ..Default::default() }
}

/// Text on one line, cut short with an ellipsis past `max_width`.
fn one_line(
    ui: &Ui,
    text: &str,
    size: f32,
    weight: Weight,
    colour: Color32,
    max_width: f32,
) -> crate::look::TextLayout {
    let mut job = LayoutJob::default();
    job.append(text, 0.0, format(size, weight, colour));
    job.wrap = TextWrapping { max_width, max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
    crate::look::layout_job(ui.painter(), job)
}

/// Whether a sample stroke (`PREVIEW` big, premultiplied RGBA) runs under its name: the name's box
/// (19.5 in, 14 to 26 down, about 7.7 a letter wide, in a cell the picture fills 80 high) covered
/// more than 2/255 on average.
fn under_name(rgba: &[u8], name: &str) -> bool {
    let (w, h) = (PREVIEW.0 as usize, PREVIEW.1 as usize);
    let k = PREVIEW.1 as f32 / BRUSH_HEIGHT;
    let x0 = ((19.5 + 6.85) * k) as usize;
    let x1 = (((19.5 + 6.85 + 7.7 * name.chars().count() as f32) * k) as usize).min(w);
    let (y0, y1) = (((14.0 * k) as usize).min(h), ((26.0 * k) as usize).min(h));
    if x1 <= x0 || y1 <= y0 {
        return false;
    }
    let mut cover = 0u64;
    for y in y0..y1 {
        let line = rgba.get((y * w + x0) * 4..(y * w + x1) * 4).unwrap_or(&[]);
        cover += line.as_chunks::<4>().0.iter().map(|&[_, _, _, a]| u64::from(a)).sum::<u64>();
    }
    cover > 2 * ((x1 - x0) * (y1 - y0)) as u64
}

#[cfg(test)]
mod tests {
    use egui::{Event, PointerButton, RawInput, TouchDeviceId, TouchId, TouchPhase};

    use super::*;

    #[test]
    fn native_library_row_stream_preserves_borrowed_order_and_avoids_snapshot_payload() {
        use std::{hint::black_box, mem::size_of};

        // Bounded metadata-only long set. Both paths use the same live borrowed
        // BrushInfo storage; neither is allowed to substitute a name or pointer.
        const COUNT: usize = 4096;
        let library = [
            BrushSetInfo {
                name: "Long set".into(),
                brushes: (0..COUNT)
                    .map(|i| BrushInfo { set: 0, index: i as u32, name: format!("Brush {i}"), id: i as u64 + 1 })
                    .collect(),
                icon: 0,
                chosen: Some(0),
                id: 1,
            },
            BrushSetInfo { name: "Empty set".into(), brushes: Vec::new(), icon: 1, chosen: None, id: 2 },
        ];
        // A Recent snapshot may contain positions no longer in the library:
        // preserve the former filtering exactly, including order, duplicate
        // positions, and the pinned flags. It still resolves the ordinary row
        // name/ID from the same brush snapshot, not the Recent name/ID.
        let recent = |set, index, pinned| RecentBrush { set, index, name: "Older label".into(), pinned, id: 99 };
        let recents = [
            recent(0, 6, true),
            recent(1, 0, true),
            recent(0, 3, false),
            recent(u32::MAX, 0, false),
            recent(0, COUNT as u32, false),
            recent(0, 6, false),
        ];
        for shown in [0, 1, usize::MAX] {
            for recent in [false, true] {
                let former = former_listed_brushes(&library, &recents, shown, recent);
                let mut streamed = listed_brushes(&library, &recents, shown, recent);
                for (brush, pin) in former {
                    let (actual, actual_pin) = streamed.next().expect("same admitted row");
                    assert!(std::ptr::eq(brush, actual));
                    assert_eq!(pin, actual_pin);
                }
                assert!(streamed.next().is_none());
            }
        }
        let keys: Vec<_> = listed_brushes(&library, &recents, 0, true).map(|(b, pinned)| (b.id, pinned)).collect();
        assert_eq!(keys, [(7, Some(true)), (4, Some(false)), (7, Some(false))]);
        assert!(listed_brushes(&[], &recents, 0, true).next().is_none());

        fn checksum<'a>(rows: impl Iterator<Item = (&'a BrushInfo, Option<bool>)>) -> (usize, u64) {
            rows.fold((0, 0u64), |(n, hash), (b, pin)| {
                (n + 1, hash.rotate_left(3) ^ b.id ^ u64::from(pin.is_some_and(|p| p)))
            })
        }
        let old = former_listed_brushes(&library, &recents, 0, false);
        let old_payload = old.capacity() * size_of::<(&BrushInfo, Option<bool>)>();
        assert_eq!(old.len(), COUNT);
        assert!(old_payload >= COUNT * size_of::<(&BrushInfo, Option<bool>)>());
        let expected = checksum(old.into_iter());
        assert_eq!(expected, checksum(listed_brushes(&library, &recents, 0, false)));

        // Pair the old materialization with the very same streamed walk, 64
        // bounded passes of 4,096 rows. Do not require a timing ratio on CI;
        // the real Vec capacity above and lack of a list owner are the scoped
        // source work witness. The source metadata stays allocated for both.
        const PASSES: usize = 64;
        let timed = |former| {
            let started = Instant::now();
            for _ in 0..PASSES {
                let got = if former {
                    checksum(former_listed_brushes(black_box(&library), &recents, 0, false).into_iter())
                } else {
                    checksum(listed_brushes(black_box(&library), &recents, 0, false))
                };
                assert_eq!(black_box(got), expected);
            }
            started.elapsed()
        };
        let former_time = timed(true);
        let streamed_time = timed(false);
        println!(
            "NATIVE LIBRARY ROW STREAM: {COUNT} rows; former snapshot payload {old_payload} bytes, streamed 0; {PASSES} passes {former_time:?} / {streamed_time:?}"
        );
    }

    /// Native render/readback of the actual Library::show, using the original
    /// list materialization only when the fixture flag asks for it. Both paths
    /// share all row, clip, input, preview, icon and text drawing code.
    struct RowRaster {
        ctx: egui::Context,
        look: Look,
        library: Library,
        session: Arc<CanvasSession>,
        gpu: menrva_gpu::Gpu,
        renderer: egui_wgpu::Renderer,
        target: menrva_gpu::wgpu::Texture,
        time: f64,
    }

    impl RowRaster {
        const SIZE: (u32, u32) = (1200, 700);

        // These are consecutive captures. A fading Area would change even the shared
        // panel shadow between them. Observe the real opening on the fixture's 60 Hz clock.
        fn fully_open(ctx: &egui::Context) -> bool {
            let start = egui::AreaState::load(ctx, egui::Id::unique("brush library"))
                .and_then(|area| area.last_became_visible_at)
                .expect("visible brush library area");
            let age = ctx.input(|i| (i.time - start) as f32);
            age >= ctx.global_style().animation_time
        }

        fn finish_opening(&mut self) {
            let frames = (self.ctx.global_style().animation_time * 60.0).ceil() as usize;
            for _ in 0..frames {
                if Self::fully_open(&self.ctx) {
                    break;
                }
                self.frame(false, false);
            }
        }

        fn frame(&mut self, former: bool, capture: bool) -> Option<Vec<u8>> {
            use menrva_gpu::wgpu;
            self.library.former_list_rows = former;
            self.time += 1.0 / 60.0;
            let size = Self::SIZE;
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(size.0 as f32, size.1 as f32))),
                time: Some(self.time),
                ..RawInput::default()
            };
            let Self { ctx, look, library, session, gpu, renderer, target, .. } = self;
            let mut output = ctx.clone().run_ui(raw, |ui| {
                let button = Rect::from_min_size(pos2(600.0, 10.0), vec2(40.0, 40.0));
                library.show(ui.ctx(), look, session, crate::panel::Hang::Button(button), &mut Vec::new());
            });
            // Own both lists before upload. A texture may be set and freed in this frame.
            let updates = std::mem::take(&mut output.textures_delta.set);
            let frees = std::mem::take(&mut output.textures_delta.free);
            for (id, deltas) in updates {
                for delta in &deltas {
                    crate::interface_pass::upload(renderer, gpu, id, delta);
                }
            }
            let screenshot = if capture {
                let jobs = ctx.tessellate(output.shapes, 1.0);
                let screen = egui_wgpu::ScreenDescriptor { size_in_pixels: [size.0, size.1], pixels_per_point: 1.0 };
                let view = target.create_view(&Default::default());
                let mut encoder = gpu.device.create_command_encoder(&Default::default());
                crate::interface_pass::record(
                    renderer,
                    gpu,
                    &mut encoder,
                    &view,
                    wgpu::LoadOp::Clear(wgpu::Color { r: 0.13, g: 0.13, b: 0.13, a: 1.0 }),
                    &jobs,
                    &screen,
                )
                .map(|uploads| {
                    gpu.queue.submit(uploads.into_iter().chain([encoder.finish()]));
                    menrva_gpu::read_texture(gpu, target, size.0, size.1)
                })
            } else {
                None
            };
            for id in &frees {
                renderer.free_texture(id);
            }
            if !capture {
                return None;
            }
            // Retire this frame's textures before reporting capture or opening failures.
            let pixels = screenshot
                .expect("actual native brush library interface draw")
                .expect("native brush library RGBA readback");
            assert!(Self::fully_open(ctx), "brush library capture during opening fade");
            Some(pixels)
        }

        fn compare(&mut self, expected: &[(u32, u32)], highlighted: Option<(u32, u32)>) -> Vec<u8> {
            // Warm the actual chosen list and its font/icon atlas first. No
            // background sample requests may perturb paired frames.
            for _ in 0..3 {
                self.frame(false, false);
            }
            assert!(self.library.wanted.is_empty() && self.library.drawing.is_none());
            self.finish_opening();
            let old = self.frame(true, true).unwrap();
            let old_rects = self.library.brush_rects.clone();
            let old_sets = self.library.set_rects.clone();
            let old_list = self.library.brush_list;
            let old_scroll = self.library.list_at.to_bits();
            let keys: Vec<_> = old_rects.iter().map(|r| r.0).collect();
            assert_eq!(keys.as_slice(), expected);
            assert_eq!(self.library.highlighted, highlighted);
            let old_payload = self.library.list_row_snapshot_bytes;
            assert!(old_payload >= expected.len() * std::mem::size_of::<(&BrushInfo, Option<bool>)>());
            if expected.is_empty() {
                assert_eq!(old_payload, 0);
            }
            let new = self.frame(false, true).unwrap();
            assert_eq!(self.library.list_row_snapshot_bytes, 0);
            assert_eq!(self.library.brush_rects, old_rects, "all row rectangles, including clipped rows");
            assert_eq!(self.library.set_rects, old_sets);
            assert_eq!(self.library.brush_list, old_list);
            assert_eq!(self.library.list_at.to_bits(), old_scroll);
            assert_eq!(self.library.highlighted, highlighted, "actual selected row");
            assert!(self.library.wanted.is_empty() && self.library.drawing.is_none());
            assert_eq!(old.len(), (Self::SIZE.0 * Self::SIZE.1 * 4) as usize);
            assert!(
                old.as_chunks::<4>().0.iter().filter(|p| *p != &old[..4]).count() > 10_000,
                "nonblank actual panel"
            );
            assert!(
                old == new,
                "native interface pixels differ at byte {:?}",
                old.iter().zip(&new).position(|(a, b)| a != b)
            );
            new
        }
    }

    /// Real large library, not a metadata stand-in: every set has a core runtime ID. Most
    /// labels use the bundled face, while a few retain the full shaped/fallback path.
    fn native_many_sets(session: &Arc<CanvasSession>) {
        const COUNT: usize = 1024;
        let initial = session.brush_library().len();
        assert!(initial < COUNT);
        for _ in initial..COUNT {
            assert_eq!(session.new_brush_set(), 0);
        }
        let all = session.brush_library();
        assert_eq!(all.len(), COUNT);
        for (i, set) in all.iter().take(COUNT - initial).enumerate() {
            let name = if i % 127 == 0 {
                format!("مجموعة {i:04} 筆")
            } else if i % 13 == 0 {
                format!("Crème série {i:04} – long label")
            } else if i % 11 == 0 {
                format!("Set {i:04} with a long name that wraps and is cut after its second line")
            } else {
                format!("Set {i:04}")
            };
            assert!(session.rename_brush_set_by_id(set.id, name));
            session.set_brush_set_icon_by_id(set.id, (i % icons::SET_ICONS.len()) as u32);
        }
    }

    #[test]
    fn native_library_offscreen_set_rows_preserve_large_list_geometry_and_visible_pixels() {
        use menrva_gpu::{Gpu, wgpu};
        const COUNT: usize = 1024;
        assert!(bounded_set_label("Set — Crème Ελληνικα Русский"));
        assert!(!bounded_set_label("e\u{0301}"));
        assert!(!bounded_set_label("مجموعة 筆"));
        let gpu = Gpu::headless().expect("actual native set-list rendering");
        let session = CanvasSession::new(64, 64);
        session.use_gpu(gpu.clone());
        session.show_in(200, 200);
        native_many_sets(&session);
        let initial_brush = session.current_brush().id;
        let edits = session.edits();
        let ctx = egui::Context::default();
        crate::look::install_fonts_now(&ctx);
        let library = Library { shown_set: Some(0), ..Library::default() };
        let size = RowRaster::SIZE;
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("native set list ink culling parity"),
            size: wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let renderer = egui_wgpu::Renderer::new(&gpu.device, format, egui_wgpu::RendererOptions::default());
        let mut open = RowRaster { ctx, look: Look::default(), library, session, gpu, renderer, target, time: 0.0 };

        // A paired raster, same actual egui context, font/preview owner and geometry. The former
        // path paints every row but clip/scissor hides almost all. The current path must not.
        let compare = |open: &mut RowRaster| {
            for _ in 0..2 {
                open.frame(false, false);
            }
            open.finish_opening();
            open.library.former_set_rows = true;
            let old = open.frame(false, true).unwrap();
            let old_work = open.library.set_row_work;
            let rows = open.library.set_rects.clone();
            let scroll = open.library.lists_spot;
            let brushes = open.library.brush_rects.clone();
            assert_eq!(rows.len(), COUNT);
            assert_eq!(old_work.allocated, COUNT);
            assert_eq!(old_work.icons, COUNT);
            assert_eq!(old_work.names, COUNT);
            assert_eq!(old_work.editors, 0);

            open.library.former_set_rows = false;
            let new = open.frame(false, true).unwrap();
            let work = open.library.set_row_work;
            assert_eq!(work.allocated, COUNT, "every click response and drag rectangle is still allocated");
            assert_eq!(open.library.set_rects, rows);
            assert_eq!(open.library.lists_spot, scroll);
            assert_eq!(open.library.brush_rects, brushes);
            assert!((1..32).contains(&work.icons), "{work:?}");
            // The conservative one-row halo and names using other fallback paths are retained.
            assert!((1..128).contains(&work.names), "{work:?}");
            assert!(work.names > work.icons);
            assert_eq!(work.editors, 0);
            assert!(open.library.wanted.is_empty() && open.library.drawing.is_none());
            assert_eq!(old.len(), (size.0 * size.1 * 4) as usize);
            assert!(old.as_chunks::<4>().0.iter().filter(|p| *p != &old[..4]).count() > 10_000);
            assert!(
                old == new,
                "native rendered set-list bytes differ at {:?}",
                old.iter().zip(&new).position(|(a, b)| a != b)
            );
            println!("NATIVE SET ROW PAINT {COUNT}: previous {old_work:?}, clipped {work:?}");
            rows
        };
        let top = compare(&mut open);
        let stride = top[1].1.top() - top[0].1.top();
        assert!(stride > SET_HEIGHT);
        // Native programmatic scroll to an interior point with fractionally clipped rows,
        // then to the end. In both, old and current must hit the same exact row geometry.
        let spot = |offset| LibraryScroll {
            shown_set: 0,
            sets_first: 0,
            sets_offset: offset,
            brushes_first: 0,
            brushes_offset: 0.0,
        };
        open.library.opening = Some(Some(spot(stride * 511.0 + 23.375)));
        let middle = compare(&mut open);
        assert!(middle[0].1.bottom() < 0.0 && middle[511].1.center().y > 0.0 && middle[511].1.center().y < 700.0);
        open.library.opening = Some(Some(spot(stride * 1024.0)));
        let end = compare(&mut open);
        assert!(end[0].1.bottom() < 0.0);
        assert!((0.0..700.0).contains(&end.last().unwrap().1.center().y));
        assert_eq!(open.session.current_brush().id, initial_brush);
        assert_eq!(open.session.edits(), edits);
        assert_eq!(open.gpu.errors(), 0);
    }

    #[test]
    fn native_library_offscreen_set_rename_and_lift_keep_actual_owner_and_drop_rectangles() {
        const COUNT: usize = 1024;
        let session = CanvasSession::new(64, 64);
        native_many_sets(&session);
        let ids = session.brush_library();
        let initial_brush = session.current_brush().id;
        let ctx = egui::Context::default();
        crate::look::install_fonts_now(&ctx);
        let library = Library { shown_set: Some(0), ..Library::default() };
        let mut f = Finger { ctx, look: Look::default(), library, session, time: 0.0 };
        f.frame(Vec::new());
        f.frame(Vec::new());
        let stride = f.library.set_rects[1].1.top() - f.library.set_rects[0].1.top();
        let hidden = 901;
        assert!(f.library.set_rects[hidden].1.top() > 700.0);
        let draft = "R138 offscreen rename";
        f.library.renaming_set = Some((ids[hidden].id, draft.into(), false));
        f.frame(Vec::new());
        assert_eq!(f.library.set_row_work.allocated, COUNT);
        assert_eq!(f.library.set_row_work.editors, 1, "offscreen editor still executes");
        assert!(
            matches!(f.library.renaming_set.as_ref(), Some((id, name, true)) if *id == ids[hidden].id && name == draft)
        );
        f.library.keep_typed_name(&f.session);
        assert_eq!(f.session.brush_library()[hidden].name, draft);
        assert!(f.library.renaming_set.is_none());
        f.ctx.memory_mut(|m| m.stop_text_input());

        // Restore the top and lift an actual, short-named set from its native row. Scroll the
        // full list under the held pointer through the existing programmatic restoration route,
        // so its original row is no longer painted but its separate floating glyph/icon are.
        let spot = |offset| LibraryScroll {
            shown_set: 0,
            sets_first: 0,
            sets_offset: offset,
            brushes_first: 0,
            brushes_offset: 0.0,
        };
        f.library.opening = Some(Some(spot(0.0)));
        f.frame(Vec::new());
        f.frame(Vec::new());
        let (from, rect) = f
            .library
            .set_rects
            .iter()
            .find(|(i, r)| (150.0..500.0).contains(&r.center().y) && ids[*i].name == format!("Set {i:04}"))
            .map(|(i, r)| (*i, *r))
            .expect("visible short bundled-face set");
        let id = ids[from].id;
        let name = ids[from].name.clone();
        let at = rect.center();
        f.down(at);
        std::thread::sleep(HOLD + Duration::from_millis(50));
        f.frame(Vec::new());
        assert!(f.library.set_press.is_some_and(|p| p.lifted && p.id == id));
        f.library.opening = Some(Some(spot(stride * 500.0 + 17.25)));
        f.frame(Vec::new());
        f.frame(Vec::new());
        assert!(f.library.set_press.is_some_and(|p| p.lifted && p.id == id));
        assert_eq!(f.library.set_rects.len(), COUNT);
        assert!(f.library.set_rects[from].1.bottom() < 0.0, "lifted source row is clipped");
        let shapes = f.frame_shapes(Vec::new());
        fn lifted_label(shape: &egui::Shape, name: &str, at: Pos2) -> bool {
            match shape {
                egui::Shape::Text(t) => t.galley.text() == name && (t.pos.y - at.y).abs() < SET_HEIGHT,
                egui::Shape::Vec(v) => v.iter().any(|s| lifted_label(s, name, at)),
                _ => false,
            }
        }
        assert!(shapes.iter().any(|s| lifted_label(&s.shape, &name, at)), "actual lifted label remains painted");
        assert!((1..32).contains(&f.library.set_row_work.icons));
        let (to, there) = f
            .library
            .set_rects
            .iter()
            .find(|(to, r)| *to != from && (250.0..500.0).contains(&r.center().y))
            .map(|(to, r)| (*to, r.center()))
            .expect("actual drop rectangle");
        f.to(there);
        f.up(there);
        f.frame(Vec::new());
        assert!(f.library.set_press.is_none());
        assert_eq!(f.session.brush_library()[to].id, id);
        assert_eq!(f.session.current_brush().id, initial_brush);
        assert_eq!(f.library.set_rects.len(), COUNT);
    }

    #[test]
    fn native_library_row_stream_keeps_exact_ordinary_recent_and_empty_list_pixels() {
        use menrva_gpu::{Gpu, wgpu};
        let gpu = Gpu::headless().expect("actual native row rendering requires GPU");
        let session = CanvasSession::new(64, 64);
        session.use_gpu(gpu.clone());
        session.show_in(200, 200);
        let empty = session.new_brush_set() as usize;
        let empty_id = session.brush_library()[empty].id;
        let main = session.new_brush_set() as usize;
        let main_id = session.brush_library()[main].id;
        assert!(session.rename_brush_set_by_id(main_id, "Warm rows".into()));
        for i in 0..128 {
            let id = session.new_brush_by_id(main_id).unwrap();
            assert!(session.rename_brush_by_id(id, format!("Native brush {i}")));
        }
        let other = session.new_brush_set() as usize;
        let other_id = session.brush_library()[other].id;
        let other_brush = session.new_brush_by_id(other_id).unwrap();
        assert!(session.rename_brush_by_id(other_brush, "Other native brush".into()));

        let sets = session.brush_library();
        let shown = sets.iter().position(|s| s.id == main_id).unwrap();
        let empty = sets.iter().position(|s| s.id == empty_id).unwrap();
        let rows = &sets[shown].brushes;
        assert_eq!(rows.len(), 128);
        let selected = rows[0].id;
        assert!(session.select_brush_by_id(selected));
        let chosen = (rows[0].set, rows[0].index);
        session.clear_recent_brushes();
        assert!(session.pin_recent_brush_by_id(selected, true));
        assert!(session.pin_recent_brush_by_id(other_brush, true));
        assert!(session.pin_recent_brush_by_id(rows[1].id, true));
        assert!(session.pin_recent_brush_by_id(rows[1].id, false));
        let recents = session.recent_brushes();
        assert_eq!(
            recents.iter().map(|b| (b.id, b.pinned)).collect::<Vec<_>>(),
            [(selected, true), (other_brush, true), (rows[1].id, false)]
        );

        let ctx = egui::Context::default();
        crate::look::install_fonts_now(&ctx);
        let mut library = Library { shown_set: Some(shown), ..Library::default() };
        // Keep sample ownership fixed across the comparisons. This uses three
        // actual native sample pixels, including the selected row and the
        // cross-set Recent pin; rows without samples deliberately take the
        // existing unavailable-picture route, not a synthetic preview texture.
        for b in sets.iter().flat_map(|s| &s.brushes) {
            library.seed_preview(&session, (b.set, b.index), None);
        }
        for b in [&rows[0], &rows[1], sets.iter().flat_map(|s| &s.brushes).find(|b| b.id == other_brush).unwrap()] {
            let drawn = session.brush_preview(b.set, b.index, PREVIEW.0, PREVIEW.1).expect("actual native sample");
            let shaded = under_name(&drawn.rgba, &b.name);
            let rgba =
                egui::ColorImage::from_rgba_premultiplied([drawn.width as usize, drawn.height as usize], &drawn.rgba);
            assert!(rgba.pixels.iter().any(|p| p.a() != 0));
            let texture = ctx.load_texture(format!("fixture native brush {}", b.id), rgba, TextureOptions::LINEAR);
            library.seed_preview(&session, (b.set, b.index), Some(Preview { texture, shaded, seen: 0 }));
        }
        let size = RowRaster::SIZE;
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("native brush list row parity"),
            size: wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let renderer = egui_wgpu::Renderer::new(&gpu.device, format, egui_wgpu::RendererOptions::default());
        let mut open = RowRaster { ctx, look: Look::default(), library, session, gpu, renderer, target, time: 0.0 };
        let before = open.session.saved_brush_library();
        let edits = open.session.edits();
        let ordinary: Vec<_> = rows.iter().map(|b| (b.set, b.index)).collect();
        let first = open.compare(&ordinary, Some(chosen));
        assert_eq!(open.library.brush_rects.len(), 128);
        assert!(open.library.brush_rects.last().unwrap().1.top() > size.1 as f32, "offscreen rows retained");
        assert!(open.library.brush_rects[0].1.top() < size.1 as f32);

        open.library.recent = true;
        let recent_keys: Vec<_> = recents.iter().map(|b| (b.set, b.index)).collect();
        let recent = open.compare(&recent_keys, Some(chosen));
        assert!(first != recent, "actual different list and pin marks");
        open.library.recent = false;
        open.library.shown_set = Some(empty);
        let none = open.compare(&[], None);
        assert!(recent != none, "actual empty list differs from Recent");
        assert_eq!(open.session.current_brush().id, selected);
        assert_eq!(open.session.recent_brushes(), recents);
        assert_eq!(open.session.saved_brush_library(), before);
        assert_eq!(open.session.edits(), edits);
        assert_eq!(open.gpu.errors(), 0);
        println!("NATIVE LIBRARY ROW STREAM ORDINARY RECENT EMPTY EXACT PIXELS EXECUTED");
    }

    /// The library open with a finger on it, as the window's touches reach the interface.
    struct Finger {
        ctx: egui::Context,
        look: Look,
        library: Library,
        session: Arc<CanvasSession>,
        time: f64,
    }

    impl Finger {
        fn new() -> Finger {
            let session = CanvasSession::new(64, 64);
            let (ctx, look, library) = (egui::Context::default(), Look::default(), Library::default());
            let mut finger = Finger { ctx, look, library, session, time: 0.0 };
            // two frames to lay the list out and find it scrolls
            finger.frame(Vec::new());
            finger.frame(Vec::new());
            finger
        }

        fn frame(&mut self, events: Vec<Event>) {
            self.frame_shapes(events);
        }

        /// [`Finger::frame`], with what it painted.
        fn frame_shapes(&mut self, events: Vec<Event>) -> Vec<egui::epaint::ClippedShape> {
            let mut output = self.frame_output(events);
            output.textures_delta.clear();
            output.shapes
        }

        fn frame_output(&mut self, events: Vec<Event>) -> egui::FullOutput {
            self.time += 1.0 / 60.0;
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 700.0))),
                time: Some(self.time),
                events,
                ..RawInput::default()
            };
            let Finger { ctx, look, library, session, .. } = self;
            ctx.clone().run_ui(raw, |ui| {
                let button = Rect::from_min_size(pos2(600.0, 10.0), vec2(40.0, 40.0));
                library.show(ui.ctx(), look, session, crate::panel::Hang::Button(button), &mut Vec::new());
            })
        }

        fn touch(phase: TouchPhase, pos: Pos2) -> Event {
            let (device_id, id) = (TouchDeviceId(1), TouchId(1));
            Event::Touch { device_id, id, phase, pos, force: None }
        }

        fn down(&mut self, at: Pos2) {
            self.frame(vec![
                Self::touch(TouchPhase::Start, at),
                Event::PointerMoved(at),
                Event::PointerButton {
                    pos: at,
                    button: PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ]);
        }

        fn to(&mut self, at: Pos2) {
            self.frame(vec![Self::touch(TouchPhase::Move, at), Event::PointerMoved(at)]);
        }

        fn up(&mut self, at: Pos2) {
            self.frame(vec![
                Self::touch(TouchPhase::End, at),
                Event::PointerButton {
                    pos: at,
                    button: PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
                Event::PointerGone,
            ]);
        }

        /// How far up the list has gone: where its first brush is.
        fn top(&self) -> f32 {
            self.library.brush_rects.first().map_or(0.0, |(_, r)| r.top())
        }

        /// A point on a brush in the middle of the list as it shows (a long set's further brushes
        /// lie past the window).
        fn on_a_brush(&self) -> Pos2 {
            let shown: Vec<Pos2> = self
                .library
                .brush_rects
                .iter()
                .map(|(_, r)| r.center())
                .filter(|c| (0.0..700.0).contains(&c.y))
                .collect();
            shown.get(shown.len() / 3).copied().unwrap_or(Pos2::ZERO)
        }
    }

    #[test]
    fn oil_studio_native_library_plus_menu_installs_100_without_selecting_a_brush() {
        fn label(shape: &egui::Shape) -> Option<Pos2> {
            match shape {
                egui::Shape::Text(t) if t.galley.text() == "Add 100 Oil Brushes" => Some(t.pos + t.galley.size() / 2.0),
                egui::Shape::Vec(children) => children.iter().find_map(label),
                _ => None,
            }
        }
        let mut f = Finger::new();
        let initial = f.session.brush_library();
        let chosen = f.session.current_brush();
        let before = f.session.info();
        let color = f.session.color();
        let screen = panel::screen(&f.ctx);
        let top = screen.top() + pc::BAR_HEIGHT;
        let (left, _) = panel::place(&f.ctx, LIBRARY_WIDTH, 620.0);
        let rect = panel::hung_rect(
            &f.ctx,
            Rect::from_min_size(
                pos2(left, top),
                vec2(LIBRARY_WIDTH, (screen.bottom() - BOTTOM_MARGIN - top).max(200.0)),
            ),
            f32::INFINITY,
            BOTTOM_MARGIN,
        );
        let body = panel::body_in(&f.ctx, rect);
        let plus = pos2(body.right() - 12.0 - 41.0, body.top() + 12.0) + vec2(20.5, 20.0);
        f.down(plus);
        f.up(plus);
        assert!(f.library.plus_menu.is_open(), "actual brush library plus opens");
        // Existing native test helper only removes real-time popover animation.
        f.library.plus_menu.open_whole();
        let shapes = f.frame_shapes(Vec::new());
        let row = shapes.iter().find_map(|s| label(&s.shape)).expect("actual drawn Oil Study command");
        assert_eq!(f.session.brush_library(), initial, "opening the menu is read-only");
        f.down(row);
        f.up(row);
        f.frame(Vec::new());
        let now = f.session.brush_library();
        assert_eq!(&now[..initial.len()], initial.as_slice());
        assert_eq!(now.len(), initial.len() + 10);
        assert_eq!(now[initial.len()..].iter().map(|s| s.brushes.len()).sum::<usize>(), 100);
        assert_eq!(f.session.current_brush(), chosen);
        assert_eq!(f.session.color(), color);
        assert_eq!(f.session.info().revision, before.revision);
        assert!(!f.library.plus_menu.is_open());
        assert_eq!(f.library.shown_set, Some(initial.len()));
        assert!(f.library.changed);
    }

    /// The library shown in a window of a laptop's size with its sample strokes drawn on the GPU
    /// (one device) and shown through egui-wgpu as the window shows them (another, whose memory is
    /// the interface's alone), scrolled by a finger.
    #[test]
    fn live_oil_native_plus_menu_refuses_unready_canvas_without_changing_brushes() {
        fn label(shape: &egui::Shape) -> Option<Pos2> {
            match shape {
                egui::Shape::Text(t) if t.galley.text() == "Live Oil / Body" => Some(t.pos + t.galley.size() / 2.0),
                egui::Shape::Vec(children) => children.iter().find_map(label),
                _ => None,
            }
        }
        let mut f = Finger::new();
        let initial = f.session.brush_library();
        let chosen = f.session.current_brush();
        let before = f.session.info();
        let screen = panel::screen(&f.ctx);
        let top = screen.top() + pc::BAR_HEIGHT;
        let (left, _) = panel::place(&f.ctx, LIBRARY_WIDTH, 620.0);
        let rect = panel::hung_rect(
            &f.ctx,
            Rect::from_min_size(
                pos2(left, top),
                vec2(LIBRARY_WIDTH, (screen.bottom() - BOTTOM_MARGIN - top).max(200.0)),
            ),
            f32::INFINITY,
            BOTTOM_MARGIN,
        );
        let body = panel::body_in(&f.ctx, rect);
        let plus = pos2(body.right() - 12.0 - 41.0, body.top() + 12.0) + vec2(20.5, 20.0);
        f.down(plus);
        f.up(plus);
        assert!(f.library.plus_menu.is_open());
        f.library.plus_menu.open_whole();
        let shapes = f.frame_shapes(Vec::new());
        let row = shapes.iter().find_map(|s| label(&s.shape)).expect("actual drawn live oil command");
        assert_eq!(f.session.live_oil_preset(), None);
        f.down(row);
        f.up(row);
        f.frame(Vec::new());
        assert_eq!(f.session.live_oil_preset(), None, "unready canvas cannot switch modes");
        assert!(f.session.take_live_oil_notice().is_some_and(|(_, warning)| warning));
        assert_eq!(f.session.current_brush(), chosen);
        assert_eq!(f.session.brush_library(), initial);
        assert_eq!(f.session.info().revision, before.revision);
        assert!(!f.library.plus_menu.is_open());
    }

    struct Shown {
        ctx: egui::Context,
        look: Look,
        library: Library,
        session: Arc<CanvasSession>,
        showing: menrva_gpu::Gpu,
        renderer: egui_wgpu::Renderer,
        time: f64,
    }

    impl Shown {
        /// The window's height (points), as a laptop's of 1080 pixels at 1.25 pixels a point.
        const HEIGHT: f32 = 820.0;

        fn frame(&mut self, events: Vec<Event>) {
            self.time += 1.0 / 60.0;
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1500.0, Self::HEIGHT))),
                time: Some(self.time),
                events,
                ..RawInput::default()
            };
            let Shown { ctx, look, library, session, .. } = self;
            let mut output = ctx.clone().run_ui(raw, |ui| {
                let button = Rect::from_min_size(pos2(600.0, 10.0), vec2(40.0, 40.0));
                library.show(ui.ctx(), look, session, crate::panel::Hang::Button(button), &mut Vec::new());
            });
            let (device, queue) = (&self.showing.device, &self.showing.queue);
            for (id, deltas) in &output.textures_delta.set {
                for delta in deltas {
                    self.renderer.update_texture(device, queue, *id, delta);
                }
            }
            for id in &output.textures_delta.free {
                self.renderer.free_texture(id);
            }
            output.textures_delta.clear();
        }

        /// Frames until every sample stroke in sight is drawn and shown, and the list is still.
        fn settle(&mut self) {
            let mut at = f32::NAN;
            for _ in 0..20_000 {
                self.frame(Vec::new());
                let still = self.library.list_at == at;
                at = self.library.list_at;
                if still && self.library.drawing.is_none() && self.library.wanted.is_empty() {
                    return;
                }
                std::thread::sleep(Duration::from_millis(1));
            }
        }

        /// A finger drags the brushes up the list by `by` points, slowly (no fling).
        fn drag_up(&mut self, by: f32) {
            let low = Self::HEIGHT - 200.0;
            let Some(from) = self.library.brush_rects.iter().map(|(_, r)| r.center()).find(|c| c.y > low) else {
                return;
            };
            let touch =
                |phase, pos| Event::Touch { device_id: TouchDeviceId(1), id: TouchId(1), phase, pos, force: None };
            let press = |pos, pressed| Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            self.frame(vec![touch(TouchPhase::Start, from), Event::PointerMoved(from), press(from, true)]);
            let steps = (by / 8.0).ceil() as usize;
            let mut at = from;
            for _ in 0..steps {
                at.y -= 8.0;
                self.frame(vec![touch(TouchPhase::Move, at), Event::PointerMoved(at)]);
            }
            // held still a moment, so it isn't flicked on
            for _ in 0..10 {
                self.frame(vec![touch(TouchPhase::Move, at), Event::PointerMoved(at)]);
            }
            self.frame(vec![touch(TouchPhase::End, at), press(at, false)]);
        }

        /// What the interface's device holds, bytes.
        fn held(&self) -> u64 {
            self.showing.flush();
            self.showing.device.generate_allocator_report().map_or(0, |r| r.total_allocated_bytes)
        }
    }

    /// Every set of the library as it ships browsed, scrolled from its top to its end, each brush's
    /// sample stroke drawn and shown in turn: the pictures held on the GPU stay within those kept
    /// ([`PREVIEWS_KEPT`]), not every brush's (all 598 of them came to 205 MB, which a laptop's
    /// integrated GPU runs out of beside a canvas). `PREVIEWS_MEASURED=1` says what was held after
    /// each set.
    #[test]
    fn browsing_every_set_holds_few_sample_strokes_on_the_gpu() {
        use menrva_gpu::{Gpu, wgpu};
        let (Ok(drawing), Ok(showing)) = (Gpu::headless(), Gpu::headless()) else {
            return eprintln!("skipped: no GPU");
        };
        let session = CanvasSession::new(64, 64);
        session.use_gpu(drawing.clone());
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let renderer = egui_wgpu::Renderer::new(&showing.device, format, egui_wgpu::RendererOptions::default());
        let (ctx, look, library) = (egui::Context::default(), Look::default(), Library::default());
        let mut shown = Shown { ctx, look, library, session, showing, renderer, time: 0.0 };
        // laid out first, its fonts' pictures made: what the strokes hold is counted from there
        shown.frame(Vec::new());
        shown.frame(Vec::new());
        let before = shown.held();
        let drawn = |gpu: &Gpu| {
            gpu.flush();
            gpu.device.generate_allocator_report().map_or(0, |r| r.total_allocated_bytes)
        };
        let drawing_before = drawn(&drawing);
        let sets = shown.session.brush_library();
        let measured = std::env::var_os("PREVIEWS_MEASURED").is_some();
        let (mut most, mut seen) = (0, std::collections::HashSet::new());
        for (i, set) in sets.iter().enumerate() {
            shown.library.shown_set = Some(i);
            shown.settle();
            // scrolled down to the set's end, most of a window's height at a time
            loop {
                let at = shown.library.list_at;
                seen.extend(shown.library.previews.iter().filter(|(_, p)| p.is_some()).map(|(k, _)| *k));
                most = most.max(shown.library.previews_held());
                shown.drag_up(Shown::HEIGHT - 300.0);
                shown.settle();
                if shown.library.list_at <= at + 1.0 {
                    break;
                }
            }
            seen.extend(shown.library.previews.iter().filter(|(_, p)| p.is_some()).map(|(k, _)| *k));
            most = most.max(shown.library.previews_held());
            if measured {
                let mb = shown.held().saturating_sub(before) as f64 / f64::from(1 << 20);
                let held = shown.library.previews_held();
                println!("{:<20} {:3} brushes: {held:3} pictures held, {mb:5.1} MB", set.name, set.brushes.len());
            }
        }
        let brushes: usize = sets.iter().map(|s| s.brushes.len()).sum();
        let picture = u64::from(PREVIEW.0 * PREVIEW.1 * 4);
        let bytes = shown.held().saturating_sub(before);
        let drawing_bytes = drawn(&drawing).saturating_sub(drawing_before);
        println!("the strokes' own device holds {:.1} MB more", drawing_bytes as f64 / f64::from(1 << 20));
        println!(
            "{} of {brushes} brushes' strokes shown in {} sets: at most {most} pictures held, {:.1} MB on the GPU after \
             (every one's would be {:.1} MB)",
            seen.len(),
            sets.len(),
            bytes as f64 / f64::from(1 << 20),
            (seen.len() as u64 * picture) as f64 / f64::from(1 << 20)
        );
        // every brush's stroke shown on the way (the window shows each in turn)
        assert!(seen.len() * 10 >= brushes * 9, "{} of {brushes} brushes' strokes shown", seen.len());
        // those kept and those in sight at once, which is fewer
        assert!(most <= PREVIEWS_KEPT + 16, "{most} pictures held");
        // the pictures kept, half more for the device's alignment, and 16 MB for the meshes' buffers
        // (34 MB on the PC it was written on; every brush's came to 205); where the device can't
        // say, nothing to compare
        let bound = PREVIEWS_KEPT as u64 * picture * 3 / 2 + (16 << 20);
        assert!(bytes <= bound, "{bytes} bytes held on the GPU, past {bound}");
        // and the strokes' own device, which draws them all on the one canvas kept for them, holds
        // as much whatever the number drawn (102 MB there)
        assert!(drawing_bytes <= 160 << 20, "{drawing_bytes} bytes held drawing the strokes");
        assert_eq!(drawing.errors() + shown.showing.errors(), 0);
    }

    #[test]
    fn the_brushes_keep_up_with_a_finger_and_carry_on_when_flicked() {
        let mut f = Finger::new();
        assert!(f.library.brush_rects.len() > 6, "too few brushes to scroll");
        let (start, from) = (f.top(), f.on_a_brush());
        f.down(from);
        // up the list, frame by frame: past a press's slop it moves as far as the finger does
        let mut at = from;
        for _ in 0..4 {
            at.y -= 5.0;
            f.to(at);
        }
        let (mid, finger) = (f.top(), at.y);
        for _ in 0..16 {
            at.y -= 5.0;
            f.to(at);
            let (moved, went) = (mid - f.top(), finger - at.y);
            assert!((moved - went).abs() < 0.01, "the list went {moved} as the finger went {went}");
        }
        assert!(start > f.top());
        // let go moving, it runs on
        f.up(at);
        let lifted = f.top();
        for _ in 0..10 {
            f.frame(Vec::new());
        }
        assert!(f.top() < lifted - 10.0, "stopped dead: {} to {}", lifted, f.top());
    }

    #[test]
    fn the_sample_strokes_show_in_the_colour_a_plugin_gives_by_the_colour_painted_with() {
        const ID: &str = "io.github.artcraftandroid.interface-look";
        let dir = std::env::temp_dir().join(format!("procraft-library-tints-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let plugins = menrva_core::Plugins::with_bundled(dir.to_string_lossy().into_owned());
        // the app woken as the desktop's is, each wake drawing a frame
        let (wake, woken) = std::sync::mpsc::channel();
        plugins.use_platform(Arc::new(Woken(wake)));
        let mut f = Finger::new();
        f.session.use_plugins(Arc::clone(&plugins));
        f.session.set_color(1.0, 0.0, 0.0);
        f.frame(Vec::new());
        let red = Color32::from_rgb(255, 0, 0);
        // as the interface draws them with the plugin off (it comes so)
        assert_ne!(f.library.tint(false), red);
        assert_eq!(f.library.tint(true), Color32::WHITE);
        // on: each brush's in the colour painted with, the one in use's white on the accent; with
        // the compiler, as the interface it waits for its code to compile aside, then the app is
        // woken and the frame drawn for it shows them so (at once on the interpreter)
        assert!(plugins.set_on(ID.to_owned(), true));
        assert!(plugins.set_switch(format!("{ID}.coloured_previews"), true));
        let (asked, due) = (std::time::Instant::now(), std::time::Instant::now() + std::time::Duration::from_secs(60));
        f.frame(Vec::new());
        while f.library.tint(false) != red
            && woken.recv_timeout(due.saturating_duration_since(std::time::Instant::now())).is_ok()
        {
            f.frame(Vec::new());
        }
        println!(
            "the strokes in the plugin's colour {:.0} ms after it was turned on",
            asked.elapsed().as_secs_f64() * 1000.0
        );
        assert_eq!((f.library.tint(false), f.library.tint(true)), (red, Color32::WHITE));
        // the colour changed, the next frame shows it, the strokes themselves not drawn again
        f.session.set_color(0.0, 0.0, 1.0);
        f.frame(Vec::new());
        assert_eq!(f.library.tint(false), Color32::from_rgb(0, 0, 255));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A test's app as plugins wake it: each wake sent on.
    struct Woken(std::sync::mpsc::Sender<()>);

    impl menrva_core::PluginPlatform for Woken {
        fn wake(&self) {
            let _ = self.0.send(());
        }

        fn fetch(&self, _request: menrva_core::PluginRequest) -> menrva_core::PluginResponse {
            menrva_core::PluginResponse { status: 0, headers: Vec::new(), body: Vec::new(), error: None }
        }

        fn pick_file(&self, _plugin: String, _request: u64, _pick: menrva_core::PluginPick) -> bool {
            false
        }

        fn save_file(&self, _plugin: String, _request: u64, _path: String, _name: String) -> bool {
            false
        }

        fn pick_folder(&self, _plugin: String, _request: u64) -> bool {
            false
        }
    }

    #[test]
    fn a_press_on_a_brush_holds_the_list_until_it_goes_up_or_down() {
        let mut f = Finger::new();
        let from = f.on_a_brush();
        f.down(from);
        let mut at = from;
        for _ in 0..12 {
            at.y -= 8.0;
            f.to(at);
        }
        f.up(at);
        f.frame(Vec::new());
        // still running on, a press stops it
        let press = f.on_a_brush();
        f.down(press);
        let held = f.top();
        for _ in 0..6 {
            f.frame(Vec::new());
        }
        assert!((f.top() - held).abs() < 0.01, "ran on from {held} to {}", f.top());
        // and however the pointer jumps while it is undecided or slid sideways, the list stays
        f.to(press + vec2(-30.0, 3.0));
        f.to(press + vec2(-60.0, 12.0));
        f.to(press + vec2(-90.0, -9.0));
        assert!((f.top() - held).abs() < 0.01, "moved from {held} to {}", f.top());
        f.up(press + vec2(-90.0, -9.0));
    }

    fn slide_bits(library: &Library) -> Vec<((u32, u32), u32)> {
        let mut bits: Vec<_> = library.slid.iter().map(|(key, value)| (*key, value.to_bits())).collect();
        bits.sort_unstable();
        bits
    }

    fn same_slide_state(former: &Library, streamed: &Library) {
        assert_eq!(slide_bits(former), slide_bits(streamed), "all easing states, bit for bit");
        assert_eq!(former.swiped, streamed.swiped);
        assert_eq!(former.slide_width_work.repaints, streamed.slide_width_work.repaints);
        assert_eq!(streamed.slide_width_work.map_payload, 0);
        assert_eq!(former.slide_width_work.inspected, former.brush_rects.len());
        assert!(streamed.slide_width_work.inspected <= streamed.brush_rects.len());
    }

    #[test]
    fn native_library_slide_width_lookup_eliminates_idle_map_and_matches_all_targets() {
        const ROWS: u32 = 4096;
        let duplicate = (0, 27);
        let alternate = (0, 2);
        let missing = (99, 99);
        let rect = |width, y| Rect::from_min_size(pos2(5.0, y), vec2(width, 80.0));
        let mut rows: Vec<_> = (0..ROWS).map(|i| ((0, i), rect(90.0 + (i % 17) as f32, i as f32 * 88.0))).collect();
        rows.push((duplicate, rect(333.25, 90.0)));
        let mut old = Library { former_slide_widths: true, brush_rects: rows.clone(), ..Library::default() };
        let mut new = Library { brush_rects: rows, ..Library::default() };
        let ctx = egui::Context::default();
        let mut time = 0.0;
        let mut pair = |old: &mut Library, new: &mut Library, step: f32| {
            time += f64::from(step);
            let raw = RawInput { time: Some(time), predicted_dt: step, ..RawInput::default() };
            ctx.clone()
                .run_ui(raw, |ui| {
                    old.settle_slides(ui.ctx());
                    new.settle_slides(ui.ctx());
                })
                .textures_delta
                .clear();
            same_slide_state(old, new);
        };
        pair(&mut old, &mut new, 1.0 / 60.0);
        assert_eq!(new.slide_width_work.inspected, 0, "ordinary idle library does not even scan row widths");
        assert_eq!(new.slide_width_work.repaints, 0);
        let former_payload = old.slide_width_work.map_payload;
        assert!(former_payload >= ROWS as usize * std::mem::size_of::<((u32, u32), f32)>());

        // Closing only: no open brush needs a width. Preserve each original
        // value, removal threshold and repaint count through varied frame steps.
        old.slid = HashMap::from([(duplicate, -55.25), (alternate, 14.5), (missing, -42.0)]);
        new.slid = old.slid.clone();
        for i in 0..80 {
            pair(&mut old, &mut new, [1.0 / 120.0, 1.0 / 60.0, 0.025, 0.1][i % 4]);
            assert_eq!(new.slide_width_work.inspected, 0);
        }
        assert!(new.slid.is_empty());

        // The one pointer-held open swipe is not settled or scanned.
        let press = Press {
            list: 0.0,
            key: duplicate,
            id: 1,
            origin: Pos2::ZERO,
            since: Instant::now(),
            way: Way::Swipe,
            start: -42.5,
            grab: Vec2::ZERO,
            last: Pos2::ZERO,
        };
        old.swiped = Some(duplicate);
        new.swiped = old.swiped;
        old.slid.insert(duplicate, -42.5);
        new.slid = old.slid.clone();
        old.press = Some(press);
        new.press = Some(press);
        pair(&mut old, &mut new, 1.0 / 60.0);
        assert_eq!(new.slid[&duplicate].to_bits(), (-42.5f32).to_bits());
        assert_eq!(new.slide_width_work.inspected, 0);

        // Release to open: the earlier duplicate would give a quite different
        // width. The pinned old HashMap's last value and reverse lookup agree.
        old.press = None;
        new.press = None;
        for _ in 0..80 {
            pair(&mut old, &mut new, 0.025);
            assert_eq!(new.slide_width_work.inspected, 1);
        }
        assert_eq!(new.slid[&duplicate], -333.25);
        assert_eq!(new.slide_width_work.repaints, 0);

        // No sticky width cache: the next frame sees a changed prior rectangle,
        // then reverses to another row while the former closes.
        old.brush_rects.last_mut().unwrap().1 = rect(217.5, 90.0);
        new.brush_rects = old.brush_rects.clone();
        for _ in 0..80 {
            pair(&mut old, &mut new, 0.025);
        }
        assert_eq!(new.slid[&duplicate], -217.5);
        old.swiped = Some(alternate);
        new.swiped = old.swiped;
        for _ in 0..80 {
            pair(&mut old, &mut new, 0.025);
            assert!(new.slide_width_work.inspected > 0);
        }
        assert!(!new.slid.contains_key(&duplicate));
        assert_eq!(new.slid[&alternate], -92.0);

        // A removed/reindexed open brush uses the former missing-width zero
        // fallback; its state closes, and no wrong row is treated as its owner.
        old.swiped = Some(missing);
        new.swiped = old.swiped;
        for _ in 0..80 {
            pair(&mut old, &mut new, 0.025);
            assert_eq!(new.slide_width_work.inspected, new.brush_rects.len());
        }
        assert!(new.slid.is_empty());
        assert_eq!(new.swiped, Some(missing));
        old.swiped = None;
        new.swiped = None;

        // Scoped paired idle work on the exact actual settle functions, after
        // warm-up. No timing threshold and no full-frame/device speed claim.
        let mut timings = [Duration::ZERO; 2];
        let raw = RawInput { time: Some(time + 1.0 / 60.0), ..RawInput::default() };
        ctx.clone()
            .run_ui(raw, |ui| {
                for (i, library) in [&mut old, &mut new].into_iter().enumerate() {
                    let started = Instant::now();
                    for _ in 0..128 {
                        std::hint::black_box(&mut *library).settle_slides(ui.ctx());
                    }
                    timings[i] = started.elapsed();
                }
            })
            .textures_delta
            .clear();
        same_slide_state(&old, &new);
        assert_eq!(new.slide_width_work.inspected, 0);
        println!(
            "NATIVE LIBRARY SLIDE WIDTH TARGETS: {ROWS} rows, former map logical capacity {former_payload} bytes, current zero; 128 actual idle calls {:?}",
            timings
        );
    }

    /// Draw the actual Library::show on two otherwise equivalent native egui
    /// contexts; the old selector exists only in tests. Real button SVG texture
    /// deltas and glyph/clip geometry must remain identical through easing.
    #[test]
    fn native_library_slide_width_lookup_preserves_actual_swipe_button_shapes_and_texels() {
        let session = CanvasSession::new(64, 64);
        let brushes = session.brush_library();
        let make = |former| {
            let ctx = egui::Context::default();
            crate::look::install_fonts_now(&ctx);
            let mut library = Library { former_slide_widths: former, ..Library::default() };
            // This test compares the native swipe layout/texture path, not the
            // independently scheduled stroke samples. Keep that route unavailable
            // on both contexts so actual asynchronous replies cannot affect parity.
            for b in brushes.iter().flat_map(|s| &s.brushes) {
                library.seed_preview(&session, (b.set, b.index), None);
            }
            Finger { ctx, look: Look::default(), library, session: Arc::clone(&session), time: 0.0 }
        };
        let (mut old, mut new) = (make(true), make(false));
        for _ in 0..3 {
            old.frame(Vec::new());
            new.frame(Vec::new());
        }
        let key = old
            .library
            .brush_rects
            .iter()
            .find(|(_, r)| (120.0..550.0).contains(&r.center().y))
            .map(|(key, _)| *key)
            .expect("actual visible brush row");
        let initial = session.current_brush().id;
        let compare = |old: &mut Finger, new: &mut Finger| {
            let mut a = old.frame_output(Vec::new());
            let uploads_a = std::mem::take(&mut a.textures_delta.set);
            let frees_a = std::mem::take(&mut a.textures_delta.free);
            assert!(a.textures_delta.is_empty());
            let mut b = new.frame_output(Vec::new());
            let uploads_b = std::mem::take(&mut b.textures_delta.set);
            let frees_b = std::mem::take(&mut b.textures_delta.free);
            assert!(b.textures_delta.is_empty());
            same_slide_state(&old.library, &new.library);
            assert_eq!(old.library.brush_rects, new.library.brush_rects);
            assert_eq!(old.library.highlighted, new.library.highlighted);
            assert_eq!(old.library.list_at.to_bits(), new.library.list_at.to_bits());
            assert!(a.shapes == b.shapes, "exact actual native row, glyph, swipe geometry");
            assert_eq!(uploads_a.len(), uploads_b.len());
            for (id, deltas) in &uploads_a {
                let other = uploads_b.get(id).expect("same actual texture ID");
                assert_eq!(deltas.len(), other.len());
                for (x, y) in deltas.iter().zip(other) {
                    assert_eq!((x.options, x.pos), (y.options, y.pos));
                    let (egui::ImageData::Color(x), egui::ImageData::Color(y)) = (&x.image, &y.image);
                    assert_eq!(x.size, y.size);
                    assert!(x.pixels == y.pixels, "exact uploaded native SVG/font texels");
                }
            }
            assert_eq!(frees_a, frees_b);
            (b, uploads_b)
        };
        old.library.slid.insert(key, -55.0);
        new.library.slid = old.library.slid.clone();
        old.library.swiped = Some(key);
        new.library.swiped = Some(key);
        let mut actual_buttons = false;
        let mut uploaded = false;
        for _ in 0..36 {
            let (frame, uploads) = compare(&mut old, &mut new);
            actual_buttons |= frame.shapes.iter().any(|c| {
                matches!(&c.shape, egui::Shape::Rect(r)
                if [argb(SWIPE_FILL), argb(SWIPE_DELETE)].contains(&r.fill))
            });
            uploaded |= !uploads.is_empty();
        }
        assert!(actual_buttons, "actual native swipe button painter ran");
        assert!(uploaded, "actual swipe icons uploaded on first reveal");
        assert!(new.library.slid[&key] < -100.0);
        old.library.swiped = None;
        new.library.swiped = None;
        for _ in 0..36 {
            compare(&mut old, &mut new);
            assert_eq!(new.library.slide_width_work.inspected, 0);
        }
        assert!(new.library.slid.is_empty());
        assert_eq!(session.current_brush().id, initial);
        println!("NATIVE LIBRARY SLIDE WIDTH SWIPE SHAPE AND TEXEL PARITY EXECUTED");
    }

    #[test]
    fn a_press_slides_a_brush_only_going_plainly_sideways() {
        let swipe = |x, y| way_moved(vec2(x, y)) == Some(Way::Swipe);
        let scroll = |x, y| way_moved(vec2(x, y)) == Some(Way::Scroll);
        // straight across, and a little off it, either way
        assert!(swipe(-14.0, 0.0) && swipe(14.0, 0.0) && swipe(-20.0, 9.0) && swipe(20.0, -9.0));
        // straight up or down, and a hand's arc across as far as along, or further
        assert!(scroll(0.0, 8.0) && scroll(0.0, -8.0) && scroll(-12.0, -10.0) && scroll(-19.0, 10.0));
        // too little to tell: it waits
        assert_eq!(way_moved(vec2(-13.0, 7.0)), None);
        assert_eq!(way_moved(vec2(-5.0, 5.0)), None);
    }

    #[test]
    fn a_hand_swinging_across_as_it_scrolls_moves_the_list_and_slides_no_brush() {
        let mut f = Finger::new();
        let (start, from) = (f.top(), f.on_a_brush());
        f.down(from);
        let mut at = from;
        // up and to the left, as a wrist turns: as far across as along at first
        for k in 0..16 {
            at += if k < 3 { vec2(-6.0, -5.0) } else { vec2(-3.0, -8.0) };
            f.to(at);
            assert!(f.library.slid.values().all(|s| *s == 0.0), "a brush slid on a scroll, step {k}");
        }
        f.up(at);
        assert!(f.top() < start - 50.0, "the list stayed: {} to {}", start, f.top());
        assert!(f.library.swiped.is_none(), "a brush opened on a scroll");
    }

    #[test]
    fn a_brush_held_then_moved_onto_another_takes_its_place_and_a_still_hold_shows_the_menu() {
        let mut f = Finger::new();
        let from = f.on_a_brush();
        let (key, cell) = f.library.brush_rects.iter().find(|(_, r)| r.contains(from)).copied().unwrap();
        let name = |f: &Finger, (set, index): (u32, u32)| {
            f.session.brush_library()[set as usize].brushes[index as usize].name.clone()
        };
        let held = name(&f, key);
        // the brush two places further down, as it shows: on its lower half, just below it (in its
        // place once the held one has left its own)
        let (target, onto) = f
            .library
            .brush_rects
            .iter()
            .find(|(k, r)| k.0 == key.0 && k.1 == key.1 + 2 && r.top() > cell.bottom())
            .map(|(k, r)| (*k, r.center() + vec2(0.0, r.height() / 4.0)))
            .unwrap();
        // held still: the menu, and nothing moved
        f.down(from);
        std::thread::sleep(HOLD + Duration::from_millis(50));
        f.frame(Vec::new());
        assert!(f.library.brush_menu.is_open());
        // moved on and down onto the other brush, let go there: the menu went, the brush took that place
        let steps = 6;
        for i in 1..=steps {
            f.to(from + (onto - from) * (i as f32 / steps as f32));
        }
        assert!(!f.library.brush_menu.is_open());
        f.up(onto);
        f.frame(Vec::new());
        assert_eq!(name(&f, target), held);
        assert_ne!(name(&f, key), held);
        assert!(!f.library.brush_menu.is_open());
    }

    /// A brush dragged past the bottom of a long set's list scrolls the list down under it, slowly
    /// at first and faster the longer it is held there (#422), and let go there it lands among the
    /// brushes scrolled to; dragged back inside the list, it stops.
    #[test]
    fn a_brush_dragged_past_the_bottom_of_the_list_scrolls_it_faster_the_longer_it_is_held() {
        let mut f = Finger::new();
        let from = f.on_a_brush();
        let (key, _) = f.library.brush_rects.iter().find(|(_, r)| r.contains(from)).copied().unwrap();
        let list = f.library.brush_list.map(|(_, _, r)| r).unwrap();
        let count = f.session.brush_library()[key.0 as usize].brushes.len();
        assert!(count > 12, "a long set: {count}");
        let held_name = f.session.brush_library()[key.0 as usize].brushes[key.1 as usize].name.clone();
        f.down(from);
        std::thread::sleep(HOLD + Duration::from_millis(50));
        f.frame(Vec::new());
        // dragged down until the brush reaches past the list's bottom
        let below = pos2(from.x, list.bottom() - 10.0);
        for i in 1..=6 {
            f.to(from + (below - from) * (i as f32 / 6.0));
        }
        assert!(f.library.press.is_some_and(|p| p.way == Way::Drag), "not dragged");
        // (the list, drawn before the press follows the pointer, sees it there the frame after)
        f.to(below);
        assert!(f.library.edge_scroll.is_some_and(|(way, ..)| way == 1), "{:?}", f.library.edge_scroll);
        let start = f.top();
        // held there: a 60th, then a second
        f.to(below);
        let first = start - f.top();
        for _ in 0..59 {
            f.to(below);
        }
        let second = start - f.top();
        assert!(first > 0.5 && first < 5.0, "the first 60th: {first}");
        assert!(second > 300.0, "a second: {second}");
        // the last 60th of that second went faster than the first
        let before = f.top();
        f.to(below);
        let last = before - f.top();
        assert!(last > 4.0 * first || f.library.list_at > 0.0 && last == 0.0, "{first} then {last}");
        // back inside the list: it stays
        let inside = pos2(from.x, list.center().y);
        f.to(inside);
        let held = f.top();
        for _ in 0..30 {
            f.to(inside);
        }
        assert!((f.top() - held).abs() < 0.01, "moved on from {held} to {}", f.top());
        f.up(inside);
        f.frame(Vec::new());
        // let go there: further down the set than the list showed before it scrolled
        let library = f.session.brush_library();
        let brushes = &library[key.0 as usize].brushes;
        assert_eq!(brushes.len(), count);
        let landed = brushes.iter().position(|b| b.name == held_name).unwrap();
        assert!(landed > key.1 as usize + 3, "landed at {landed} from {}", key.1);
        eprintln!(
            "edge scroll in the library: {first:.1} points the first 60th, {second:.0} in a second, {last:.1} its last 60th"
        );
    }

    /// A brush held well past its menu showing (a second more, where only the first 0.37 s after it
    /// used to lift it) and moved on is still lifted and dragged, as on the original (holds of about
    /// 1.2 s lifted their brushes); let go on another set's row it is copied to that set's top, a
    /// green plus on it over the row, its own set keeping it and the brush in use staying the one it
    /// was; and the sample strokes drawn stay with their brushes, none of the rows going blank to
    /// be drawn again (a copy shows its original's at once).
    #[test]
    fn a_brush_held_long_then_moved_onto_another_set_is_dragged_and_copied_to_its_top() {
        let mut f = Finger::new();
        let names = |f: &Finger, set: usize| -> Vec<String> {
            f.session.brush_library()[set].brushes.iter().map(|b| b.name.clone()).collect()
        };
        let chosen = f.session.current_brush();
        let from = f.on_a_brush();
        let key = f.library.brush_rects.iter().find(|(_, r)| r.contains(from)).map(|(k, _)| *k).unwrap();
        let shown = key.0 as usize;
        let theirs = names(&f, shown);
        // another set, on the screen
        let (to, over) = f
            .library
            .set_rects
            .iter()
            .find(|(s, r)| *s != shown && (0.0..700.0).contains(&r.center().y))
            .map(|(s, r)| (*s, r.center()))
            .unwrap();
        let others = names(&f, to);
        // the shown set's brushes in sight with their sample strokes drawn, each a picture of its own
        let in_sight: Vec<(u32, u32)> = f
            .library
            .brush_rects
            .iter()
            .filter(|(_, r)| (0.0..700.0).contains(&r.center().y))
            .map(|(k, _)| *k)
            .collect();
        assert!(in_sight.contains(&key) && in_sight.len() < PREVIEWS_KEPT);
        // (strokes asked for as it opened come back drawn as none here, with no GPU: not over these)
        f.library.drawing = None;
        f.library.wanted.clear();
        let seen = f.library.frames;
        let pictures: Vec<((u32, u32), egui::TextureId)> = in_sight
            .iter()
            .map(|&k| {
                let image = egui::ColorImage::from_rgba_premultiplied([1, 1], &[255, 255, 255, 255]);
                let texture = f.ctx.load_texture(format!("test {k:?}"), image, TextureOptions::LINEAR);
                let id = texture.id();
                f.library.seed_preview(&f.session, k, Some(Preview { texture, shaded: false, seen }));
                (k, id)
            })
            .collect();
        f.down(from);
        std::thread::sleep(brush_hold() + Duration::from_millis(50));
        f.frame(Vec::new());
        assert!(f.library.brush_menu.is_open());
        // held on, the menu up, a second more
        std::thread::sleep(Duration::from_secs(1));
        f.frame(Vec::new());
        assert!(f.library.press.is_some_and(|p| p.way == Way::Held));
        for i in 1..=6 {
            f.to(from + (over - from) * (i as f32 / 6.0));
        }
        let press = f.library.press.unwrap();
        assert!(press.way == Way::Drag, "not lifted");
        assert!(!f.library.brush_menu.is_open(), "the menu stayed");
        // over another set's row, before it would open: the green plus says it would be copied
        assert!(f.library.drop_copies(press));
        assert_eq!(f.library.shown_set.unwrap_or(shown), shown);
        f.up(over);
        f.frame(Vec::new());
        let now = names(&f, to);
        assert_eq!(now.len(), others.len() + 1);
        assert_eq!(now[0], theirs[key.1 as usize]);
        assert_eq!(now[1..], others[..]);
        assert_eq!(names(&f, shown), theirs);
        let c = f.session.current_brush();
        assert_eq!((c.set, c.index, c.name), (chosen.set, chosen.index, chosen.name));
        // each picture still its brush's, and the copy's its original's: none to be drawn again
        let held =
            |f: &Finger, k: (u32, u32)| f.library.previews.get(&k).and_then(|p| p.as_ref()).map(|p| p.texture.id());
        for (k, id) in &pictures {
            assert_eq!(held(&f, *k), Some(*id), "{k:?}");
        }
        let original = pictures.iter().find(|(k, _)| *k == key).map(|(_, id)| *id);
        assert_eq!(held(&f, (to as u32, 0)), original);
    }

    /// What a dragged brush is over: a set's row; in the shown set's list, the brush nearest up or
    /// down and which half of it (a gap or the room below the last going to the nearest); an empty
    /// list itself; nothing elsewhere or over the Recent set's list.
    #[test]
    fn a_dragged_brush_is_over_a_set_or_the_nearest_brush_s_upper_or_lower_half() {
        let sets = [
            (0, Rect::from_min_size(pos2(0.0, 0.0), vec2(150.0, 50.0))),
            (3, Rect::from_min_size(pos2(0.0, 62.0), vec2(150.0, 50.0))),
        ];
        let area = Rect::from_min_max(pos2(170.0, 0.0), pos2(600.0, 500.0));
        // set 2's brushes 0 to 2, 80 tall and 8 apart
        let rows: Vec<((u32, u32), Rect)> = (0..3)
            .map(|i| ((2, i), Rect::from_min_size(pos2(180.0, 10.0 + 88.0 * i as f32), vec2(400.0, 80.0))))
            .collect();
        let list = Some((2, 3, area));
        let over = |x: f32, y: f32| drop_over(pos2(x, y), &sets, list, &rows);
        let brush = |index, lower| Some(BrushDropOver::OnBrush { set: 2, index, lower });
        assert_eq!(over(60.0, 80.0), Some(BrushDropOver::OnSet { set: 3 }));
        assert_eq!(over(60.0, 56.0), None);
        // brush 1 (98 to 178): its upper half, its lower half
        assert_eq!(over(300.0, 120.0), brush(1, false));
        assert_eq!(over(300.0, 160.0), brush(1, true));
        // in the gap under brush 0, nearer it; above the first; far below the last
        assert_eq!(over(300.0, 92.0), brush(0, true));
        assert_eq!(over(300.0, 4.0), brush(0, false));
        assert_eq!(over(300.0, 450.0), brush(2, true));
        // an empty set's list: the list itself
        assert_eq!(
            drop_over(pos2(300.0, 200.0), &sets, Some((5, 0, area)), &[]),
            Some(BrushDropOver::InList { set: 5, count: 0 })
        );
        // off the list, or the Recent set's list (none): nothing
        assert_eq!(over(650.0, 120.0), None);
        assert_eq!(drop_over(pos2(300.0, 120.0), &sets, None, &rows), None);
    }

    /// A brush let go on another of its set's goes just above it from its upper half and just below
    /// it from its lower half, the rest of the set as it was.
    #[test]
    fn a_brush_let_go_on_another_s_upper_half_goes_above_it_and_on_its_lower_half_below() {
        let names = |f: &Finger, set: u32| -> Vec<String> {
            f.session.brush_library()[set as usize].brushes.iter().map(|b| b.name.clone()).collect()
        };
        for lower in [false, true] {
            let mut f = Finger::new();
            let from = f.on_a_brush();
            let key = f.library.brush_rects.iter().find(|(_, r)| r.contains(from)).map(|(k, _)| *k).unwrap();
            let before = names(&f, key.0);
            // the brush just above it: on its upper half the held one goes before it; on its lower
            // half it stays where it is
            let (target, onto) = f
                .library
                .brush_rects
                .iter()
                .find(|(k, _)| k.0 == key.0 && k.1 + 1 == key.1)
                .map(|(k, r)| (*k, r.center() + vec2(0.0, if lower { 1.0 } else { -1.0 } * r.height() / 4.0)))
                .unwrap();
            f.down(from);
            std::thread::sleep(HOLD + Duration::from_millis(50));
            f.frame(Vec::new());
            for i in 1..=6 {
                f.to(from + (onto - from) * (i as f32 / 6.0));
            }
            // along its own set: no green plus
            assert!(!f.library.drop_copies(f.library.press.unwrap()));
            f.up(onto);
            f.frame(Vec::new());
            let mut after = before.clone();
            if !lower {
                after.swap(target.1 as usize, key.1 as usize);
            }
            assert_eq!(names(&f, key.0), after, "lower half {lower}");
        }
    }

    /// A brush held over a new, empty set opens it, and let go in its list it is copied in.
    #[test]
    fn a_brush_held_over_an_empty_set_until_it_opens_is_copied_in_let_go_in_its_list() {
        let mut f = Finger::new();
        assert_eq!(f.session.new_brush_set(), 0);
        f.library.library_changed();
        f.frame(Vec::new());
        f.frame(Vec::new());
        let names = |f: &Finger, set: usize| -> Vec<String> {
            f.session.brush_library()[set].brushes.iter().map(|b| b.name.clone()).collect()
        };
        let from = f.on_a_brush();
        let key = f.library.brush_rects.iter().find(|(_, r)| r.contains(from)).map(|(k, _)| *k).unwrap();
        assert_ne!(key.0, 0);
        let theirs = names(&f, key.0 as usize);
        let over = f.library.set_rects.iter().find(|(s, _)| *s == 0).map(|(_, r)| r.center()).unwrap();
        f.down(from);
        std::thread::sleep(HOLD + Duration::from_millis(50));
        f.frame(Vec::new());
        for i in 1..=6 {
            f.to(from + (over - from) * (i as f32 / 6.0));
        }
        std::thread::sleep(SPRING_LOAD + Duration::from_millis(50));
        f.frame(Vec::new());
        f.frame(Vec::new());
        assert_eq!(f.library.shown_set, Some(0));
        assert!(f.library.brush_rects.is_empty());
        // into its list, away from the sets
        let (_, _, area) = f.library.brush_list.unwrap();
        let inside = area.center();
        for i in 1..=4 {
            f.to(over + (inside - over) * (i as f32 / 4.0));
        }
        assert!(f.library.drop_copies(f.library.press.unwrap()));
        f.up(inside);
        f.frame(Vec::new());
        assert_eq!(names(&f, 0), [theirs[key.1 as usize].clone()]);
        assert_eq!(names(&f, key.0 as usize), theirs);
    }

    /// A name being typed, a menu open and brushes dragged keep to the brushes they are of when a set
    /// joins the library above them (a plugin's, another window's), and go with a brush that goes.
    #[test]
    fn a_name_a_menu_and_a_drag_keep_to_their_brush_as_a_set_joins_above() {
        let mut f = Finger::new();
        let from = f.on_a_brush();
        let key = f.library.brush_rects.iter().find(|(_, r)| r.contains(from)).map(|(k, _)| *k).unwrap();
        let brush = f.session.brush_library()[key.0 as usize].brushes[key.1 as usize].clone();
        f.library.renaming_brush = Some((brush.id, "Mine".into(), true));
        f.library.renaming_set = Some((f.session.brush_library()[key.0 as usize].id, "My set".into(), true));
        assert_eq!(f.session.new_brush_set(), 0);
        f.library.keep_typed_name(&f.session);
        let library = f.session.brush_library();
        assert_eq!(library[key.0 as usize + 1].name, "My set");
        assert_eq!(library[key.0 as usize + 1].brushes[key.1 as usize].name, "Mine");
        let named = |name: &str| library.iter().flat_map(|set| &set.brushes).filter(|b| b.name == name).count();
        assert_eq!((named("Mine"), named("")), (1, 0));
        // its menu: there while the brush is, gone with it
        f.library.open_brush_menu(&f.session, brush.id);
        assert!(f.library.brush_menu.is_open());
        assert!(f.session.delete_brush_by_id(brush.id));
        f.frame(Vec::new());
        assert!(!f.library.brush_menu.is_open());
    }

    /// Brushes picked go with the one held and dragged; held over a set that isn't shown, the set
    /// opens, and let go on one of its brushes they take its place there, in their order.
    #[test]
    fn picked_brushes_dragged_over_a_set_open_it_and_land_among_its_brushes() {
        let mut f = Finger::new();
        let names = |f: &Finger, set: usize| -> Vec<String> {
            f.session.brush_library()[set].brushes.iter().map(|b| b.name.clone()).collect()
        };
        let from = f.on_a_brush();
        let key = f.library.brush_rects.iter().find(|(_, r)| r.contains(from)).map(|(k, _)| *k).unwrap();
        let other =
            f.library.brush_rects.iter().find(|(k, _)| k.0 == key.0 && k.1 == key.1 + 1).map(|(k, _)| *k).unwrap();
        let before = names(&f, key.0 as usize);
        f.library.picked = vec![other, key];
        // a set other than this one, closed
        let (to, over) = f
            .library
            .set_rects
            .iter()
            .find(|(s, r)| *s != key.0 as usize && (0.0..700.0).contains(&r.center().y))
            .map(|(s, r)| (*s, r.center()))
            .unwrap();
        let theirs = names(&f, to);
        f.down(from);
        std::thread::sleep(HOLD + Duration::from_millis(50));
        f.frame(Vec::new());
        for i in 1..=6 {
            f.to(from + (over - from) * (i as f32 / 6.0));
        }
        assert_eq!(f.library.dragged_with, vec![key, other]);
        // over another set they would be copied there, as the green plus on them says
        let press = f.library.press.unwrap();
        assert!(f.library.drop_copies(press));
        // held there a moment: it opens, its brushes shown
        std::thread::sleep(SPRING_LOAD + Duration::from_millis(50));
        f.frame(Vec::new());
        f.frame(Vec::new());
        assert_eq!(f.library.shown_set, Some(to));
        assert!(f.library.brush_rects.iter().all(|(k, _)| k.0 as usize == to));
        // let go on its second brush: both take its place
        let onto = f.library.brush_rects.iter().find(|(k, _)| k.1 == 1).map(|(_, r)| r.center()).unwrap();
        for i in 1..=4 {
            f.to(over + (onto - over) * (i as f32 / 4.0));
        }
        f.up(onto);
        f.frame(Vec::new());
        let now = names(&f, to);
        assert_eq!(now.len(), theirs.len() + 2);
        assert_eq!(now[1..3], [before[key.1 as usize].clone(), before[other.1 as usize].clone()]);
        // copied there: their own set keeps them
        assert_eq!(names(&f, key.0 as usize), before);
    }

    #[test]
    fn a_brush_held_shows_its_menu_moved_on_is_dragged_and_renamed_keeps_its_name() {
        let mut f = Finger::new();
        let from = f.on_a_brush();
        let key = f.library.brush_rects.iter().find(|(_, r)| r.contains(from)).map(|(k, _)| *k).unwrap();
        let chosen = f.session.current_brush();
        let held = |f: &mut Finger| {
            f.down(from);
            std::thread::sleep(HOLD + Duration::from_millis(50));
            f.frame(Vec::new());
        };
        // held still: its menu, for it
        held(&mut f);
        assert!(f.library.brush_menu.is_open());
        assert_eq!(f.library.brush_menu_for.map(|(id, _)| id), Some(number_at(&f.session.brush_library(), key)));
        // let go there, the menu stays, and nothing is chosen or moved
        f.up(from);
        f.frame(Vec::new());
        assert!(f.library.brush_menu.is_open());
        assert_eq!((f.session.current_brush().set, f.session.current_brush().index), (chosen.set, chosen.index));
        // (closed as a press elsewhere would, a frame shown without it)
        f.library.brush_menu.close();
        f.frame(Vec::new());
        // held and moved on: the menu goes and the brush is dragged (back to its place: it stays)
        held(&mut f);
        assert!(f.library.brush_menu.is_open());
        f.to(from + vec2(0.0, 20.0));
        assert!(!f.library.brush_menu.is_open());
        assert!(f.library.press.is_some_and(|p| p.way == Way::Drag));
        f.to(from);
        f.up(from);
        // the secondary button opens it too
        let click = |pressed| Event::PointerButton {
            pos: from,
            button: PointerButton::Secondary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        f.frame(vec![Event::PointerMoved(from), click(true)]);
        f.frame(vec![click(false)]);
        assert!(f.library.brush_menu.is_open());
        f.library.brush_menu.close();
        f.frame(Vec::new());
        // Rename: the name typed over, kept when the field lets go
        f.library.renaming_brush = Some((number_at(&f.session.brush_library(), key), "old".into(), false));
        f.frame(Vec::new());
        f.frame(vec![Event::Text("My brush".into())]);
        let enter = egui::Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        f.frame(vec![enter]);
        f.frame(Vec::new());
        assert!(f.library.renaming_brush.is_none());
        // the panel closed while a name is typed: kept too, and nothing left being renamed
        let set = f.session.brush_library()[key.0 as usize].name.clone();
        let renamed = f.session.brush_library()[key.0 as usize].id;
        f.library.renaming_set = Some((renamed, format!("{set} 2"), true));
        f.library.keep_typed_name(&f.session);
        assert!(f.library.renaming_set.is_none());
        assert_eq!(f.session.brush_library()[key.0 as usize].name, format!("{set} 2"));
        let name = f.session.brush_library()[key.0 as usize].brushes[key.1 as usize].name.clone();
        assert_eq!(name, "My brush");
    }

    /// Two fingers on a touch screen pinched about `at`, from `from` apart to `to` apart over ten
    /// frames, then lifted.
    fn pinch(f: &mut Finger, at: Pos2, from: f32, to: f32) {
        let touch =
            |id, phase, pos| Event::Touch { device_id: TouchDeviceId(1), id: TouchId(id), phase, pos, force: None };
        // (the first finger moving the pointer, as the window's touches do)
        let pair = |spread: f32, phase| {
            let first = at - vec2(spread / 2.0, 0.0);
            vec![Event::PointerMoved(first), touch(1, phase, first), touch(2, phase, at + vec2(spread / 2.0, 0.0))]
        };
        f.frame(pair(from, TouchPhase::Start));
        for k in 1..=10 {
            f.frame(pair(from + (to - from) * k as f32 / 10.0, TouchPhase::Move));
        }
        f.frame(pair(to, TouchPhase::End));
        f.frame(Vec::new());
    }

    #[test]
    fn two_fingers_pinched_in_show_every_library_and_out_on_a_card_open_it() {
        let mut f = Finger::new();
        let at = f.on_a_brush();
        // a little: nothing
        pinch(&mut f, at, 200.0, 150.0);
        assert!(!f.library.showing_libraries);
        // to less than two thirds: every library's card
        pinch(&mut f, at, 200.0, 120.0);
        assert!(f.library.showing_libraries);
        f.frame(Vec::new());
        let card = f.library.card_rects.first().map(|(_, r)| r.center()).expect("a card");
        // out a little on a card: nothing; past twice as far apart, it opens
        pinch(&mut f, card, 60.0, 100.0);
        assert!(f.library.showing_libraries);
        pinch(&mut f, card, 60.0, 130.0);
        assert!(!f.library.showing_libraries);
    }

    #[test]
    fn native_library_trackpad_zoom_stream_keeps_thresholds_quiet_and_touch_priority() {
        let mut f = Finger::new();
        let at = f.on_a_brush();
        let id = f.session.current_brush().id;
        let edits = f.session.edits();
        f.frame(vec![Event::PointerMoved(pos2(1.0, 699.0)), Event::Zoom(0.5)]);
        assert!(f.library.pinch.is_none(), "a pinch outside the library does not start");
        f.frame(vec![Event::PointerMoved(at)]);
        assert!(f.library.pinch.is_none());
        f.frame(vec![Event::Zoom(1.0)]);
        let initial = f.library.pinch.expect("identity Zoom is a real trackpad event");
        assert_eq!(initial.zoom.to_bits(), 1.0f32.to_bits());
        assert!(!initial.touch);

        let factors = [0.92f32, 1.05, 0.65];
        let delta = factors.iter().product::<f32>();
        f.frame(vec![Event::Zoom(factors[0]), Event::Rotate(0.02), Event::Zoom(factors[1]), Event::Zoom(factors[2])]);
        assert_eq!(f.library.pinch.unwrap().zoom.to_bits(), (initial.zoom * delta).to_bits());
        assert!(delta < PINCH_TO_LIBRARIES);
        // Control the actual quiet receipt rather than a CPU-speed-dependent sleep.
        f.library.pinch.as_mut().unwrap().last = Instant::now() + Duration::from_secs(5);
        f.frame(Vec::new());
        assert!(f.library.pinch.is_some() && !f.library.showing_libraries);
        f.library.pinch.as_mut().unwrap().last = Instant::now() - PINCH_QUIET;
        f.frame(Vec::new());
        assert!(f.library.pinch.is_none() && f.library.showing_libraries);
        f.frame(Vec::new());

        let current = f.session.brush_libraries().iter().position(|l| l.current).unwrap();
        let card = f.library.card_rects.iter().find(|(i, _)| *i == current).unwrap().1.center();
        let factors = [1.19f32, 1.2, 1.65];
        f.frame(vec![
            Event::PointerMoved(card),
            Event::Zoom(factors[0]),
            Event::Rotate(0.03),
            Event::Zoom(factors[1]),
            Event::Zoom(factors[2]),
        ]);
        assert_eq!(f.library.pinch.unwrap().zoom.to_bits(), factors.iter().product::<f32>().to_bits());
        f.library.pinch.as_mut().unwrap().last = Instant::now() - PINCH_QUIET;
        f.frame(Vec::new());
        assert!(f.library.pinch.is_none() && !f.library.showing_libraries);
        assert_eq!(f.session.current_brush().id, id);
        assert_eq!(f.session.edits(), edits);
        f.frame(Vec::new());

        // A real two-finger gesture coexisting with raw Zoom events still owns the pinch.
        let at = f.on_a_brush();
        let pair = |spread: f32, phase, zoom| {
            let first = at - vec2(spread / 2.0, 0.0);
            let touch =
                |id, pos| Event::Touch { device_id: TouchDeviceId(1), id: TouchId(id), phase, pos, force: None };
            vec![Event::PointerMoved(first), touch(1, first), touch(2, at + vec2(spread / 2.0, 0.0)), Event::Zoom(zoom)]
        };
        f.frame(pair(80.0, TouchPhase::Start, 0.25));
        let start = f.library.pinch.expect("actual touch pinch");
        assert!(start.touch);
        let touch = f.ctx.input(|i| i.multi_touch().unwrap().zoom_delta);
        assert_eq!(start.zoom.to_bits(), touch.to_bits());
        f.frame(pair(100.0, TouchPhase::Move, 4.0));
        let touch = f.ctx.input(|i| i.multi_touch().unwrap().zoom_delta);
        assert!(f.library.pinch.unwrap().touch);
        assert_eq!(f.library.pinch.unwrap().zoom.to_bits(), (start.zoom * touch).to_bits());
        let mut end = pair(100.0, TouchPhase::End, 1.0);
        end.pop();
        f.frame(end);
        assert!(f.library.pinch.is_none());
        assert_eq!(f.session.current_brush().id, id);
        assert_eq!(f.session.edits(), edits);
    }

    /// In one set with its brush, another set tapped: the brush last chosen there becomes the one
    /// in use, and it alone shows highlighted. A tap on another of its brushes makes that the
    /// brush (no studio); a tap on the brush in use opens the studio.
    #[test]
    fn a_set_tapped_brings_back_its_brush_and_a_tap_on_another_there_takes_it() {
        let mut f = Finger::new();
        let current = |f: &Finger| (f.session.current_brush().set, f.session.current_brush().index);
        let set_row = |f: &Finger, set: usize| {
            f.library.set_rects.iter().find(|(s, _)| *s == set).map(|(_, r)| r.center()).expect("the set's row")
        };
        let brush_cell = |f: &Finger, key: (u32, u32)| {
            f.library.brush_rects.iter().find(|(k, _)| *k == key).map(|(_, r)| r.center()).expect("the brush's cell")
        };
        let tap = |f: &mut Finger, at: Pos2| {
            f.down(at);
            f.up(at);
            f.frame(Vec::new());
        };
        // a brush chosen in set 1, then in set 0, which shows
        assert!(f.session.select_brush_by_id(number_at(&f.session.brush_library(), (1, 2))));
        assert!(f.session.select_brush_by_id(number_at(&f.session.brush_library(), (0, 3))));
        f.library.tool_changed();
        f.frame(Vec::new());
        assert_eq!(f.library.highlighted, Some((0, 3)));
        // set 1 tapped: its brush is the one in use, and the one highlighted
        let row = set_row(&f, 1);
        tap(&mut f, row);
        assert_eq!(current(&f), (1, 2));
        assert_eq!(f.library.highlighted, Some((1, 2)));
        assert!(f.library.brush_rects.iter().all(|(k, _)| k.0 == 1));
        // another brush there tapped: it is the brush, and the studio stays shut
        let other = brush_cell(&f, (1, 0));
        tap(&mut f, other);
        assert_eq!(current(&f), (1, 0));
        assert_eq!(f.library.highlighted, Some((1, 0)));
        assert!(f.library.studio.is_none());
        // the brush in use tapped: the studio
        tap(&mut f, other);
        assert!(f.library.studio.is_some());
        f.library.studio = None;
        // back in set 0, its own again
        let row = set_row(&f, 0);
        tap(&mut f, row);
        assert_eq!(current(&f), (0, 3));
        assert_eq!(f.library.highlighted, Some((0, 3)));
    }

    /// A set on screen other than set `but`, with brushes, that nothing was chosen in: its choice
    /// is its first brush.
    fn never_chosen(f: &Finger, but: u32) -> usize {
        f.library
            .set_rects
            .iter()
            .filter(|(_, r)| (0.0..650.0).contains(&r.center().y))
            .map(|(s, _)| *s)
            .find(|&s| {
                s as u32 != but
                    && f.session.brush_library()[s].brushes.len() > 1
                    && f.session.brush_set_choice_by_id(f.session.brush_library()[s].id).map(|b| b.index) == Some(0)
            })
            .expect("a set never chosen in")
    }

    /// A set never chosen in, opened, takes its first brush as the one in use, lit (the original
    /// keeps one brush per set, the first until one is chosen); a tap on another of its brushes
    /// makes that the brush.
    #[test]
    fn a_set_never_chosen_in_opened_takes_its_first_brush_and_a_tap_takes_another() {
        let mut f = Finger::new();
        let start = f.session.current_brush();
        let set = never_chosen(&f, start.set);
        let row = f.library.set_rects.iter().find(|(s, _)| *s == set).map(|(_, r)| r.center()).unwrap();
        f.down(row);
        f.up(row);
        f.frame(Vec::new());
        assert_eq!((f.session.current_brush().set, f.session.current_brush().index), (set as u32, 0));
        assert_eq!(f.library.highlighted, Some((set as u32, 0)));
        let cell = f.library.brush_rects.iter().find(|(k, _)| k.1 == 1).map(|(_, r)| r.center()).unwrap();
        f.down(cell);
        f.up(cell);
        f.frame(Vec::new());
        assert_eq!((f.session.current_brush().set, f.session.current_brush().index), (set as u32, 1));
        assert!(f.library.studio.is_none());
    }

    /// The library opens on the current brush's set: a set with no brushes, looked at last time
    /// (the brush staying in another), isn't the one it opens on again.
    #[test]
    fn the_library_opens_on_the_current_brush_s_set() {
        let mut f = Finger::new();
        let empty = f.session.new_brush_set() as usize;
        f.library.library_changed();
        f.frame(Vec::new());
        f.frame(Vec::new());
        let start = f.session.current_brush();
        assert_ne!(start.set as usize, empty);
        let row = f.library.set_rects.iter().find(|(s, _)| *s == empty).map(|(_, r)| r.center()).unwrap();
        f.down(row);
        f.up(row);
        f.frame(Vec::new());
        assert_eq!(f.library.shown_set, Some(empty));
        assert!(f.library.brush_rects.is_empty());
        assert_eq!((f.session.current_brush().set, f.session.current_brush().index), (start.set, start.index));
        // shut, and opened again
        f.library.opens(&f.session);
        f.frame(Vec::new());
        assert!(f.library.brush_rects.iter().all(|(k, _)| k.0 == start.set));
        assert_eq!(f.library.highlighted, Some((start.set, start.index)));
    }

    /// The library opens with the brush in use in sight, as little scrolled as it takes (one in
    /// sight already leaves its list where it is); closed and opened again on the same set, its
    /// lists stand as they did when it closed.
    #[test]
    fn the_library_opens_with_the_brush_in_use_in_sight() {
        let mut f = Finger::new();
        let settle = |f: &mut Finger| {
            for _ in 0..40 {
                f.frame(Vec::new());
            }
        };
        // a brush in sight already: nothing scrolls
        let first = f.session.brush_library()[0].brushes[0].clone();
        assert!(f.session.select_brush_by_id(number_at(&f.session.brush_library(), (first.set, first.index))));
        f.library.opens(&f.session);
        settle(&mut f);
        assert_eq!(f.library.list_at, 0.0);
        // the longest set's last brush: brought into sight
        let library = f.session.brush_library();
        let longest = library.iter().max_by_key(|s| s.brushes.len()).unwrap();
        let last = longest.brushes.last().unwrap().clone();
        assert!(longest.brushes.len() > 12, "{} brushes", longest.brushes.len());
        assert!(f.session.select_brush_by_id(number_at(&f.session.brush_library(), (last.set, last.index))));
        f.library.opens(&f.session);
        settle(&mut f);
        let (_, _, area) = f.library.brush_list.unwrap();
        let lit = f.library.brush_rects.iter().find(|(k, _)| *k == (last.set, last.index)).map(|(_, r)| *r).unwrap();
        assert!(area.expand(0.5).contains_rect(lit), "{lit:?} not in {area:?}");
        let scrolled = f.library.list_at;
        assert!(scrolled > 0.0);
        // closed (a frame without it), and opened again on the same set: as it stood
        f.library.after_frame(&f.session);
        f.library.after_frame(&f.session);
        let kept = f.session.library_opens(i32::try_from(last.set).unwrap()).map(|s| s.brushes_offset);
        assert_eq!(kept, Some(scrolled));
        f.library.opens(&f.session);
        f.frame(Vec::new());
        assert_eq!(f.library.list_at, scrolled);
    }

    /// A brush dragged and held over another set opens it as a tap on it would (the original's
    /// set rows take a resting drag as their tap): the brush last chosen there becomes the one in
    /// use, lit; let go away from the library, nothing lands and that stays the brush.
    #[test]
    fn a_set_a_dragged_brush_opens_brings_back_its_brush_as_a_tap_does() {
        let mut f = Finger::new();
        let start = f.session.current_brush();
        let from = f.on_a_brush();
        let key = f.library.brush_rects.iter().find(|(_, r)| r.contains(from)).map(|(k, _)| *k).unwrap();
        // a set other than this one, on screen, its brush 2 chosen there before
        let (to, over) = f
            .library
            .set_rects
            .iter()
            .find(|(s, r)| *s != key.0 as usize && (0.0..650.0).contains(&r.center().y))
            .map(|(s, r)| (*s, r.center()))
            .unwrap();
        assert!(f.session.select_brush_by_id(number_at(&f.session.brush_library(), (to as u32, 2))));
        assert!(f.session.select_brush_by_id(number_at(&f.session.brush_library(), (start.set, start.index))));
        f.library.tool_changed();
        f.frame(Vec::new());
        let sizes: Vec<usize> = f.session.brush_library().iter().map(|s| s.brushes.len()).collect();
        f.down(from);
        std::thread::sleep(HOLD + Duration::from_millis(50));
        f.frame(Vec::new());
        for i in 1..=6 {
            f.to(from + (over - from) * (i as f32 / 6.0));
        }
        // not yet open: the brush as it was
        assert_eq!((f.session.current_brush().set, f.session.current_brush().index), (start.set, start.index));
        std::thread::sleep(SPRING_LOAD + Duration::from_millis(50));
        f.frame(Vec::new());
        f.frame(Vec::new());
        assert_eq!(f.library.shown_set, Some(to));
        assert_eq!((f.session.current_brush().set, f.session.current_brush().index), (to as u32, 2));
        assert_eq!(f.library.highlighted, Some((to as u32, 2)));
        // carried off the library and let go: nothing lands anywhere
        let away = pos2(40.0, 650.0);
        for i in 1..=4 {
            f.to(over + (away - over) * (i as f32 / 4.0));
        }
        f.up(away);
        f.frame(Vec::new());
        assert_eq!(f.session.brush_library().iter().map(|s| s.brushes.len()).collect::<Vec<_>>(), sizes);
        assert_eq!((f.session.current_brush().set, f.session.current_brush().index), (to as u32, 2));
    }

    /// A brush picked from the search ends it and shows in its own set, chosen there and lit (as
    /// the original), wherever the library stood.
    #[test]
    fn a_brush_picked_from_the_search_shows_in_its_own_set() {
        let mut f = Finger::new();
        let start = f.session.current_brush();
        let library = f.session.brush_library();
        let named = |name: &str| library.iter().flat_map(|s| &s.brushes).filter(|o| o.name == name).count();
        // a brush of another set, not its first, with a name no other brush holds
        let picked = library
            .iter()
            .flat_map(|s| &s.brushes)
            .find(|b| b.set != start.set && b.index > 0 && named(&b.name) == 1)
            .cloned()
            .expect("a brush of its own name");
        f.library.query = picked.name.clone();
        f.frame(Vec::new());
        f.frame(Vec::new());
        // the results in place of the lists: the one found, first
        assert!(f.library.brush_rects.is_empty());
        let (id, at) = f.library.result_rects.first().map(|(id, r)| (*id, r.center())).expect("a result");
        assert_eq!(id, picked.id);
        f.down(at);
        f.up(at);
        f.frame(Vec::new());
        f.frame(Vec::new());
        assert!(f.library.query.is_empty() && !f.library.searching);
        assert_eq!((f.session.current_brush().set, f.session.current_brush().index), (picked.set, picked.index));
        assert_eq!(f.library.shown_set, Some(picked.set as usize));
        assert_eq!(f.library.highlighted, Some((picked.set, picked.index)));
        assert!(f.library.brush_rects.iter().all(|(k, _)| k.0 == picked.set));
        assert!(f.library.studio.is_none());
    }

    #[test]
    fn native_library_preview_channel_revalidates_source_and_canvas_before_plugin_consumes() {
        use menrva_gpu::Gpu;
        use std::sync::mpsc::channel;

        struct TextureReceipt {
            set: HashMap<egui::TextureId, Vec<egui::epaint::ImageDelta>>,
            free: std::collections::HashSet<egui::TextureId>,
        }

        fn panel_frame(
            library: &mut Library,
            ctx: &egui::Context,
            session: &Arc<CanvasSession>,
            info: &BrushInfo,
        ) -> (crate::actions::Strokes, TextureReceipt) {
            let mut drawn = crate::actions::Strokes::new();
            let raw = RawInput::default();
            let mut output = ctx.clone().run_ui(raw, |_| {
                drawn = library.panel_strokes(ctx, session, &[((info.set, info.index), info.name.clone())]);
            });
            // This fixture observes publications and retirements, not a screen painter.
            let set = std::mem::take(&mut output.textures_delta.set)
                .into_iter()
                .map(|(id, deltas)| (id, deltas.into_vec()))
                .collect();
            let free = std::mem::take(&mut output.textures_delta.free).into_iter().collect();
            assert!(output.textures_delta.is_empty());
            (drawn, TextureReceipt { set, free })
        }
        fn actual(session: &Arc<CanvasSession>, id: u64) -> (BrushInfo, BrushPreviewSource, egui::ColorImage, bool) {
            let (_, asked) = session.brush_preview_owner(id).unwrap();
            let (info, source, picture) = session.brush_preview_owned(id, &asked, PREVIEW.0, PREVIEW.1).unwrap();
            let picture = picture.expect("actual native sample");
            let shaded = under_name(&picture.rgba, &info.name);
            let image = egui::ColorImage::from_rgba_premultiplied(
                [picture.width as usize, picture.height as usize],
                &picture.rgba,
            );
            assert!(image.pixels.iter().any(|p| p.a() != 0));
            (info, source, image, shaded)
        }
        fn exact_texture(output: &TextureReceipt, id: egui::TextureId, expected: &egui::ColorImage) {
            let deltas = output.set.get(&id).expect("actual texture publication");
            assert_eq!(deltas.len(), 1);
            let egui::ImageData::Color(image) = &deltas[0].image;
            assert!(deltas[0].is_whole());
            assert_eq!(image.as_ref(), expected);
        }

        // The next artwork really reads the same saved brush library in this native run.
        // Equal brush IDs and sources across canvases must not authorize an old worker.
        let dir = std::env::temp_dir().join(format!("menrva-native-preview-owner-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.to_string_lossy().into_owned();
        let gpu = Gpu::headless().expect("actual native preview renderer");
        let first = CanvasSession::new(64, 64);
        first.use_gpu(gpu.clone());
        first.show_in(200, 200);
        first.open_brushes(path.clone());
        let shelf = first.new_brush_library().unwrap();
        let shelf_id = first.brush_libraries()[shelf as usize].id;
        assert!(first.open_brush_library_by_id(shelf_id));
        let set = first.new_brush_set() as usize;
        let id = first.new_brush_by_id(first.brush_library()[set].id).unwrap();
        assert!(first.rename_brush_by_id(id, "R137 source".into()));
        let (info, source, image, shaded) = actual(&first, id);
        let ctx = egui::Context::default();
        let mut library = Library::default();
        library.prepare_preview_owner(&ctx, &first);
        let key = (info.set, info.index);
        let (send, recv) = channel();
        library.drawing = Some(recv);
        send.send((id, source.clone(), Some((image.clone(), shaded)))).unwrap();
        let (strokes, output) = panel_frame(&mut library, &ctx, &first, &info);
        let old_texture = strokes[&key];
        exact_texture(&output, old_texture, &image);
        assert_eq!(library.preview_owners[&key].0, id);

        // Edit the same stable brush without the desktop library_changed notification.
        // Neither the installed texture nor a completed old-source channel result is current.
        assert!(first.rename_brush_by_id(id, "R137 renamed source".into()));
        let renamed = first.brush_by_id(id).unwrap();
        send.send((id, source, Some((image, shaded)))).unwrap();
        let (strokes, output) = panel_frame(&mut library, &ctx, &first, &renamed);
        assert!(strokes.is_empty());
        assert!(!library.preview_owners.contains_key(&key));
        assert!(library.preview_retired.iter().any(|p| p.texture.id() == old_texture));
        assert!(!output.free.contains(&old_texture), "frame's old texture retained");
        let (info, source, image, shaded) = actual(&first, id);
        send.send((id, source.clone(), Some((image.clone(), shaded)))).unwrap();
        let (strokes, output) = panel_frame(&mut library, &ctx, &first, &info);
        let first_current = strokes[&key];
        assert_ne!(first_current, old_texture);
        exact_texture(&output, first_current, &image);
        assert!(output.free.contains(&old_texture));

        assert!(first.keep_brushes(path.clone()));
        let next = CanvasSession::new(64, 64);
        next.use_gpu(gpu.clone());
        next.show_in(200, 200);
        assert!(next.open_brushes(path));
        let (next_info, next_source) = next.brush_preview_owner(id).expect("same remembered brush number");
        assert_eq!(next_info, info);
        assert!(next_source == source);
        // The exact same result would pass a brush-only receipt check; canvas identity refuses it.
        send.send((id, source.clone(), Some((image.clone(), shaded)))).unwrap();
        let (card_send, card_recv) = channel();
        library.card_drawing = Some(card_recv);
        card_send.send(((0, 0, 0), None)).unwrap();
        let (strokes, output) = panel_frame(&mut library, &ctx, &next, &next_info);
        assert!(strokes.is_empty());
        assert!(std::ptr::eq(library.preview_session.as_ptr(), Arc::as_ptr(&next)));
        assert!(send.send((id, source, None)).is_err(), "old receiver has no owner");
        assert!(card_send.send(((0, 0, 0), None)).is_err(), "old card receiver detached");
        assert!(library.card_previews.is_empty());
        assert!(!output.free.contains(&first_current));
        assert!(library.preview_retired.iter().any(|p| p.texture.id() == first_current));

        // A real newly admitted worker for the new artwork produces its own native sample.
        // Wait only for this bounded actual batch, not a recreated or arbitrary image.
        let until = Instant::now() + Duration::from_secs(60);
        let mut poll_receipts = Vec::new();
        let (new_texture, output) = loop {
            let (strokes, output) = panel_frame(&mut library, &ctx, &next, &next_info);
            if let Some(&texture) = strokes.get(&key) {
                break (texture, output);
            }
            poll_receipts.push(output);
            assert!(Instant::now() < until, "actual current worker did not publish");
            std::thread::sleep(Duration::from_millis(10));
        };
        assert_ne!(new_texture, first_current);
        let (_, current, expected, shaded) = actual(&next, id);
        exact_texture(&output, new_texture, &expected);
        assert!(poll_receipts.iter().all(|receipt| !receipt.set.contains_key(&new_texture)));
        assert!(
            output.free.contains(&first_current)
                || poll_receipts.iter().any(|receipt| receipt.free.contains(&first_current)),
            "retired canvas texture freed after the retained frame"
        );

        // The ordinary UI's explicit same-session change is also consumed by a plugin-only
        // panel, without ever calling Library::show.
        let (send, recv) = channel();
        library.drawing = Some(recv);
        send.send((id, current.clone(), Some((expected.clone(), shaded)))).unwrap();
        library.library_changed();
        assert!(send.send((id, current.clone(), None)).is_err());
        let (strokes, output) = panel_frame(&mut library, &ctx, &next, &next_info);
        assert!(strokes.is_empty() && !library.stale);
        assert!(!output.free.contains(&new_texture), "frame's old texture retained");
        assert!(library.preview_retired.iter().any(|p| p.texture.id() == new_texture));

        // Closing the canvas, or explicit cache trim, revokes both row and card workers.
        let (row_send, row_recv) = channel();
        let (card_send, card_recv) = channel();
        library.drawing = Some(row_recv);
        library.card_drawing = Some(card_recv);
        library.close_preview_owner(&next);
        assert!(row_send.send((id, current.clone(), None)).is_err());
        assert!(card_send.send(((0, 0, 0), None)).is_err());
        library.prepare_preview_owner(&ctx, &next);
        let (row_send, row_recv) = channel();
        let (card_send, card_recv) = channel();
        library.drawing = Some(row_recv);
        library.card_drawing = Some(card_recv);
        library.let_go_of_previews();
        assert!(row_send.send((id, current, None)).is_err());
        assert!(card_send.send(((0, 0, 0), None)).is_err());
        assert!(library.previews.is_empty() && library.preview_owners.is_empty());
        assert!(library.wanted.is_empty() && library.card_wanted.is_empty());
        assert_eq!(gpu.errors(), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Set up and settle the actual Search field and results, including its slide down.
    fn search_for(f: &mut Finger, query: &str) {
        f.library.query = query.to_owned();
        for _ in 0..16 {
            f.frame(Vec::new());
        }
        assert_eq!(f.library.query, query);
        assert!(f.library.brush_rects.is_empty());
    }

    fn search_tile(f: &Finger, id: u64) -> Pos2 {
        f.library.result_rects.iter().find(|(b, _)| *b == id).expect("actual search tile").1.center()
    }

    #[test]
    fn native_brush_search_press_and_deferred_reveal_follow_stable_moved_brush() {
        let mut f = Finger::new();
        let original = f.session.current_brush().id;
        let set = f.session.new_brush_set() as usize;
        let set_id = f.session.brush_library()[set].id;
        let lower = f.session.new_brush_by_id(set_id).unwrap();
        assert!(f.session.rename_brush_by_id(lower, "R136 search Lower".into()));
        let picked = f.session.new_brush_by_id(set_id).unwrap();
        assert!(f.session.rename_brush_by_id(picked, "R136 search Picked".into()));
        let other_set = f.session.new_brush_set() as usize;
        let other_set_id = f.session.brush_library()[other_set].id;
        let other = f.session.new_brush_by_id(other_set_id).unwrap();
        assert!(f.session.rename_brush_by_id(other, "R136 search Other".into()));
        assert!(f.session.select_brush_by_id(original));
        f.library.library_changed();
        let edits = f.session.edits();
        search_for(&mut f, "R136 search");
        let before = f.session.brush_by_id(picked).unwrap();
        let at = search_tile(&f, picked);
        f.down(at);
        assert_eq!(f.session.current_brush().id, original);

        // A new matching brush now occupies exactly the result's old (set,index). The pressed
        // widget must remain Picked, not the copy the old positional widget ID would activate.
        assert!(f.session.duplicate_brush_by_id(picked));
        let after = f.session.brush_by_id(picked).unwrap();
        assert_eq!((after.set, after.index), (before.set, before.index + 1));
        let copy = number_at(&f.session.brush_library(), (before.set, before.index));
        assert_ne!(copy, picked);
        f.library.library_changed();
        f.library.changed = false;
        f.up(at);
        assert_eq!(f.session.current_brush().id, picked);
        assert!(f.library.changed && f.library.query.is_empty());
        assert!(f.library.studio.is_none());
        assert_eq!(f.library.found, Some(picked));

        // Search has accepted Picked, but the next frame has not yet shown its set. Move that set
        // before the deferred scroll gets to run: the reveal must resolve the same number anew.
        let destination = (after.set + 1) % f.session.brush_library().len() as u32;
        assert_ne!(destination, after.set);
        assert!(f.session.move_brush_set_by_id(set_id, destination));
        f.library.library_changed();
        f.frame(Vec::new());
        f.frame(Vec::new());
        let there = f.session.brush_by_id(picked).unwrap();
        assert_eq!(there.set, destination);
        assert_eq!(f.session.current_brush().id, picked);
        assert_eq!(f.library.shown_set, Some(there.set as usize));
        assert_eq!(f.library.highlighted, Some((there.set, there.index)));
        assert!(f.library.found.is_none());
        assert!(f.library.brush_rects.iter().all(|(key, _)| key.0 == there.set));

        // A set swap itself can put a different brush in the old result's set/index before
        // release, as well as before reveal. A fresh Search press still names Other.
        assert!(f.session.select_brush_by_id(original));
        search_for(&mut f, "R136 search");
        let before = f.session.brush_by_id(other).unwrap();
        let at = search_tile(&f, other);
        f.down(at);
        let destination = (before.set + 1) % f.session.brush_library().len() as u32;
        assert!(f.session.move_brush_set_by_id(other_set_id, destination));
        assert_ne!(number_at(&f.session.brush_library(), (before.set, before.index)), other);
        f.library.library_changed();
        f.library.changed = false;
        f.up(at);
        f.frame(Vec::new());
        f.frame(Vec::new());
        let there = f.session.brush_by_id(other).unwrap();
        assert_eq!(f.session.current_brush().id, other);
        assert_eq!(there.set, destination);
        assert!(f.library.changed && f.library.query.is_empty());
        assert_eq!(f.library.shown_set, Some(there.set as usize));
        assert_eq!(f.library.highlighted, Some((there.set, there.index)));
        assert_eq!(f.session.edits(), edits);
    }

    #[test]
    fn native_brush_search_removed_result_retains_query_and_never_activates_successor() {
        let mut f = Finger::new();
        let original = f.session.current_brush().id;
        let set = f.session.new_brush_set() as usize;
        let set_id = f.session.brush_library()[set].id;
        let successor = f.session.new_brush_by_id(set_id).unwrap();
        assert!(f.session.rename_brush_by_id(successor, "R136 lost Result".into()));
        let deleted = f.session.new_brush_by_id(set_id).unwrap();
        assert!(f.session.rename_brush_by_id(deleted, "R136 lost Result".into()));
        assert!(f.session.select_brush_by_id(original));
        f.library.library_changed();
        search_for(&mut f, "R136 lost");
        let before = f.session.brush_by_id(deleted).unwrap();
        let at = search_tile(&f, deleted);
        f.down(at);
        assert!(f.session.delete_brush_by_id(deleted));
        assert_eq!(number_at(&f.session.brush_library(), (before.set, before.index)), successor);
        assert!(f.session.brush_by_id(deleted).is_none());
        f.library.library_changed();
        f.library.changed = false;
        f.up(at);
        f.frame(Vec::new());
        assert_eq!(f.session.current_brush().id, original);
        assert_eq!(f.library.query, "R136 lost");
        assert!(!f.library.changed && f.library.found.is_none() && f.library.studio.is_none());
        assert_eq!(f.library.result_rects.len(), 1);
        assert_eq!(f.library.result_rects[0].0, successor);

        // A completion with the vanished number after it was admitted for delivery (rather
        // than egui dropping the missing widget) hits the same actual live selection gate.
        let state = (f.library.searching, f.library.search_down, f.library.recent, f.library.shown_set);
        f.library.select_search_result(&f.ctx, &f.session, deleted);
        assert_eq!((f.library.searching, f.library.search_down, f.library.recent, f.library.shown_set), state);
        assert_eq!(f.library.query, "R136 lost");
        assert!(!f.library.changed && f.library.found.is_none());
        assert_eq!(f.session.current_brush().id, original);

        let there = search_tile(&f, successor);
        f.down(there);
        f.up(there);
        f.frame(Vec::new());
        f.frame(Vec::new());
        assert_eq!(f.session.current_brush().id, successor);
        assert!(f.library.changed && f.library.query.is_empty());
    }

    #[test]
    fn native_brush_search_library_copy_with_identical_rows_refuses_old_number() {
        let mut f = Finger::new();
        let dir = std::env::temp_dir().join(format!("menrva-search-library-owner-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        f.session.open_brushes(dir.to_string_lossy().into_owned());
        let original = f.session.new_brush_library().unwrap();
        let original_id = f.session.brush_libraries()[original as usize].id;
        assert!(f.session.open_brush_library_by_id(original_id));
        let set = f.session.new_brush_set() as usize;
        let set_id = f.session.brush_library()[set].id;
        let picked = f.session.new_brush_by_id(set_id).unwrap();
        assert!(f.session.rename_brush_by_id(picked, "R136 same library Tile".into()));
        let other = f.session.new_brush_by_id(set_id).unwrap();
        assert!(f.session.rename_brush_by_id(other, "R136 same library Other".into()));
        let duplicate = f.session.duplicate_brush_library_by_id(original_id).unwrap();
        let duplicate_id = f.session.brush_libraries()[duplicate as usize].id;
        assert_ne!(duplicate_id, original_id);
        f.library.library_changed();
        search_for(&mut f, "R136 same library");
        let old = f.session.brush_by_id(picked).unwrap();
        let at = search_tile(&f, picked);
        f.down(at);

        // Same names and exact positions, but a different actual active library, with separate
        // runtime brush identities. The old Search press cannot select a copy.
        assert!(f.session.open_brush_library_by_id(duplicate_id));
        let current = f.session.current_brush();
        let copy = f.session.brush_library()[old.set as usize].brushes[old.index as usize].clone();
        assert_eq!((copy.set, copy.index, copy.name.as_str()), (old.set, old.index, old.name.as_str()));
        assert_ne!(copy.id, picked);
        assert!(f.session.brush_by_id(picked).is_none());
        assert_ne!(current.id, copy.id);
        f.library.library_changed();
        f.library.changed = false;
        f.up(at);
        f.frame(Vec::new());
        assert_eq!(f.session.current_brush(), current);
        assert_eq!(f.library.query, "R136 same library");
        assert!(!f.library.changed && f.library.found.is_none());
        let there = search_tile(&f, copy.id);
        f.down(there);
        f.up(there);
        f.frame(Vec::new());
        f.frame(Vec::new());
        assert_eq!(f.session.current_brush().id, copy.id);
        assert!(f.library.changed && f.library.query.is_empty());
        assert_eq!(f.library.highlighted, Some((copy.set, copy.index)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Discord (the library's swipes not animating): a brush slid part of the way shows its buttons
    /// only where it has slid off them, never under its name and sample stroke (its row is clear but
    /// for the brush in use's); let go short of a third of the way, it goes back and none show.
    #[test]
    fn a_brush_slid_part_way_shows_its_buttons_only_where_it_slid_off() {
        let mut f = Finger::new();
        let from = f.on_a_brush();
        f.down(from);
        let mut at = from;
        for _ in 0..8 {
            at += vec2(-10.0, 0.0);
            f.to(at);
        }
        let shapes = f.frame_shapes(Vec::new());
        let (key, slide) = f.library.slid.iter().find(|(_, s)| **s < -20.0).map(|(k, s)| (*k, *s)).expect("slid");
        let cell = f.library.brush_rects.iter().find(|(k, _)| *k == key).map(|(_, r)| *r).expect("its row");
        let buttons: Vec<Rect> = shapes
            .iter()
            .filter_map(|c| match &c.shape {
                egui::Shape::Rect(r)
                    if [argb(SWIPE_FILL), argb(SWIPE_DELETE)].contains(&r.fill)
                        && cell.expand(1.0).contains_rect(r.rect) =>
                {
                    Some(c.clip_rect)
                }
                _ => None,
            })
            .collect();
        assert!(!buttons.is_empty(), "no buttons shown, slid {slide}");
        for clip in &buttons {
            assert!(
                clip.left() >= cell.right() + slide - 0.01,
                "a button shown from {} under a row slid to {}",
                clip.left(),
                cell.right() + slide
            );
        }
        f.up(at);
        for _ in 0..30 {
            f.frame(Vec::new());
        }
        assert!(f.library.slid.is_empty() && f.library.swiped.is_none(), "{:?} {:?}", f.library.slid, f.library.swiped);
        let shapes = f.frame_shapes(Vec::new());
        assert!(
            !shapes.iter().any(|c| matches!(&c.shape, egui::Shape::Rect(r) if r.fill == argb(SWIPE_DELETE))),
            "buttons shown under a brush at rest"
        );
    }

    #[test]
    fn a_brush_slid_sideways_or_tapped_leaves_the_list_where_it_is() {
        let mut f = Finger::new();
        let (start, from) = (f.top(), f.on_a_brush());
        f.down(from);
        let mut at = from;
        for k in 0..10 {
            at += vec2(-8.0, if k % 2 == 0 { 1.0 } else { -1.0 });
            f.to(at);
        }
        f.up(at);
        for _ in 0..5 {
            f.frame(Vec::new());
        }
        assert!((f.top() - start).abs() < 3.0, "the list moved {}", f.top() - start);
        assert!(f.library.slid.values().any(|s| *s < 0.0) || f.library.swiped.is_some(), "the brush didn't slide");
    }

    /// Brushes read meanwhile wait while a set is held: a set of theirs put in at the top moved every
    /// place, and the set let go of was another than the one dragged.
    #[test]
    fn brushes_read_while_a_set_is_dragged_wait_until_it_is_let_go() {
        let mut f = Finger::new();
        let (done, importing) = std::sync::mpsc::channel();
        f.library.importing.push((importing, false));
        done.send((Some(Vec::new()), Vec::new())).unwrap();
        let mut rows = f.library.set_rects.iter().map(|(_, r)| r.center());
        let set = rows.find(|c| (150.0..550.0).contains(&c.y)).expect("a set in sight");
        f.down(set);
        std::thread::sleep(HOLD + Duration::from_millis(50));
        f.frame(Vec::new());
        assert!(f.library.set_press.is_some_and(|p| p.lifted), "not lifted");
        assert!(f.library.added(&f.session, false).is_empty(), "added under the drag");
        assert!(f.library.importing(), "they wait");
        f.up(set);
        assert_eq!(f.library.added(&f.session, false).len(), 1);
        assert!(!f.library.importing());
    }
}
