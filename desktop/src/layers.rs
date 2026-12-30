//! The layers panel, as the Android app's (ui/LayersPanel.kt): top layer first, each row its
//! thumbnail, name, blend letter and visibility box; groups with their line and arrow; the
//! background under them. Tap a layer to make it current, the current one for its options (where
//! it is renamed in place), its blend letter for its blend mode and opacity, its box to show or
//! hide it (hold it to show it alone), the plus for a new layer; hold a row and drag it to move it
//! out past the panel's side to lift it out and drop it
//! on the canvas or, through the gallery, into another artwork;
//! slide it left for lock, duplicate and delete, or a little right to pick it. On a model: each
//! texture set's name over its meshes (each its picture and box), the open mesh's layers under it,
//! and under a layer its channels (colour, roughness, metalness), one of which a click paints on.

use menrva_core::tr;

use crate::scroll::{RowDrag, ScrollArea};
use std::collections::{HashMap, HashSet};
use std::time::Instant;

use egui::text::{CCursor, CCursorRange, LayoutJob, TextFormat, TextWrapping};
use egui::{Align2, Color32, Pos2, Rect, Sense, TextureHandle, TextureOptions, Ui, UiBuilder, pos2, vec2};
use menrva_core::{
    BlendModeInfo, CanvasSession, LayerInfo, LayerOption, LayerOptionRow, LayerType, ModelChannelThumbnailSource,
    ModelChannelThumbnailVersion, ModelInfo, ModelSubmeshThumbnailPose, ModelSubmeshThumbnailVersion, NoticeKind,
    RowDragNow, RowDragging, RowDrop, ScrollMotion, ShownRow, ThumbnailImage, blend_centred, blend_coast,
    blend_coast_at, blend_pull_for, blend_pulled, blend_tap, blend_tap_at, scroll_drag_velocity,
};
use resvg::tiny_skia;

use crate::alert::{Alert, Answer};
use crate::colours::Colours;
use crate::icons;
use crate::look::{Look, Themed, Weight, argb, pc, round_rect, text};
use crate::menu::{self, Entry, Menu};
use crate::overlays::ease;
use crate::panel::{self, PANEL_GLYPH, PANEL_TITLE};
use crate::studio_skin::{LayerMark, LayerTreatment, layer_mark, layer_treatment};

pub(crate) const LAYERS_WIDTH: f32 = 384.0;
const HEADER_HEIGHT: f32 = 64.0;
const ROW_HEIGHT: f32 = 69.0;
/// A layer with a mask, and the mask, are a little shorter.
const MASKED_ROW_HEIGHT: f32 = 65.0;
const ROW_GAP: f32 = 1.0;
const LIST_CORNER: f32 = 8.0;
/// A group's row height, and how far in each level of group sits.
const GROUP_HEIGHT: f32 = 44.0;
const GROUP_INDENT: f32 = 21.0;
const GROUP_LINE: u32 = 0xFF4E4E4E;
/// A closed group's row is taller: its line (20 under the row's top and 20 over its bottom) opens
/// into a window 4 in from them, on its layers' rows drawn small; opening or closing, over this
/// long (seconds).
const GROUP_CLOSED_HEIGHT: f32 = 82.0;
const GROUP_LINE_INSET: f32 = 20.0;
const GROUP_WINDOW_INSET: f32 = 4.0;
const GROUP_TURN: f32 = 0.15;
/// A row's thumbnail (a group's line) held over by a dragged row long enough to take it.
const HELD_OUTLINE: Color32 = Color32::WHITE;
const MASK_OWNER_ROW: u32 = 0xFF2C5281;
const PICKED_ROW: u32 = 0xFF2C5281;
const LOCKED_LETTER: u32 = 0xFF808080;
const LAYER_ROW: Themed = Themed(0x0DFFFFFF, 0xFFD8D8D8);
const BACKGROUND_ROW: Themed = Themed(0x0DFFFFFF, 0xFFD8D8D8);
/// How tall a plugin's action's row under the background's is (as that one is).
const ACTION_ROW: f32 = 50.0;
const CHECK_FILL: Themed = Themed(0xFFC7C7C7, 0xFF575757);
pub(crate) const THUMB_BACKGROUND: Themed = Themed(0xFF4F4F4F, 0xFFC8C8C8);
/// A text layer's glyph on its thumbnail.
const TEXT_GLYPH: Themed = Themed(0xFFB8B8B8, 0xFF000000);
const THUMB: (f32, f32) = (93.0, 61.0);
fn name_gap(ctx: &egui::Context) -> f32 {
    if crate::studio_skin::compact_layer_names(ctx) { 22.0 } else { 29.0 }
}
fn thumb_size(ctx: &egui::Context, paired: bool) -> (f32, f32) {
    if crate::studio_skin::compact_layer_names(ctx) { (72.0, if paired { THUMB.1 } else { 48.0 }) } else { THUMB }
}
/// On a model: a texture set's name heading its meshes (16 under the set before it), an open
/// mesh's row, a mesh's picture's tile; a layer's channels under it, each a tile.
const SET_HEADER: f32 = 41.0;
const SET_GAP: f32 = 16.0;
const SUBMESH_OPEN: u32 = 0xFF25344A;
const SUBMESH_TILE: u32 = 0xFF434246;
const TRAY_HEIGHT: f32 = 159.0;
const TRAY_FILL: u32 = 0xFF303032;
const TILE_FILL: u32 = 0xFF3B3B3D;
const CHANNELS: [&str; 3] = ["Color", "Roughness", "Metallic"];
/// Thumbnails are read this many pixels on their longer side, a few a frame.
const THUMB_SIDE: u32 = 192;
const THUMBS_A_FRAME: usize = 4;
const THUMB_RETRY: std::time::Duration = std::time::Duration::from_millis(33);

/// Shared by the ordinary rows, nested group miniatures, mesh and material-channel tiles.
/// One snapshot, at most THUMBS_A_FRAME synchronous read attempts in a presented UI frame.
#[derive(Default)]
struct ThumbnailFrame {
    frame: Option<u64>,
    scope: (u32, u32),
    versions: HashMap<u64, u64>,
    channel_sources: Option<(u32, u64, [ModelChannelThumbnailSource; 3])>,
    ready: bool,
    attempted: usize,
    // Test-only receipts from the actual budget admission, not from the
    // caller's intended work or from the pictures that happened to publish.
    #[cfg(test)]
    admitted: [Option<ThumbKey>; THUMBS_A_FRAME],
    missing: HashMap<ThumbKey, Instant>,
}
// These counters are about the version-map owner, not thumbnail decoding, GPU reads or
// application-wide allocation. The native test can run the former two map expressions
// against the same artwork and row painter in the same desktop artifact.
#[cfg(test)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct VersionMapWork {
    snapshots: usize,
    entries_loaded: usize,
    capacity_before: usize,
    capacity_after: usize,
    growths: usize,
    replacements: usize,
    replacement_capacity: usize,
    clones: usize,
    cloned_entries: usize,
    cloned_capacity: usize,
    row_lookups: usize,
    row_values: usize,
}

// Actual ordinary row relationship work. The former branch scans the
// original snapshot; the indexed branch uses the same production closure.
#[cfg(test)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct MaskMembershipWork {
    indexed_rows: usize,
    owners: usize,
    capacity: usize,
    queries: usize,
    scan_visits: usize,
    index_queries: usize,
    empty_queries: usize,
}

/// Closed group rows borrow the immutable per-show LayerInfo snapshot.
enum ClosedContents<'a> {
    Borrowed(HashMap<u64, Vec<(&'a LayerInfo, u32)>>),
    #[cfg(test)]
    Former(HashMap<u64, Vec<(LayerInfo, u32)>>),
}

#[cfg(test)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct ClosedContentsWork {
    prepared: usize,
    prepared_clones: usize,
    draw_vectors: usize,
    draw_clones: usize,
    cloned_name_bytes: usize,
    painted: usize,
}

#[derive(Clone, Copy, Hash, PartialEq, Eq)]
enum ThumbKey {
    Layer(u64, u64),
    Mesh(usize, ModelSubmeshThumbnailVersion),
    Channel(u32, u64, ModelChannelThumbnailSource),
}
const THUMB_MISSING_COOLDOWN: std::time::Duration = std::time::Duration::from_millis(250);

/// The options sit this far left of the panel's left edge, as wide as this, never higher than this
/// from the window's top.
const OPTIONS_LEFT: f32 = -183.0;
const OPTIONS_WIDTH: f32 = 194.0;
/// Delete on a locked layer's row says this.
const LOCKED_DELETE: &str = menrva_core::message!("A locked layer can\u{2019}t be deleted. Unlock it first.");
const OPTIONS_TOP: f32 = 57.0;
const OPTIONS_CORNER: f32 = 24.0;
/// The blend editor under a row: the opacity and its slider, then the list of modes (nine rows
/// showing, the layer's mode in the middle).
const BLEND_EDITOR_HEIGHT: f32 = 22.0 + 23.0 + 20.0 + 11.0 + BLEND_LIST_HEIGHT + 15.0;
const BLEND_LIST_HEIGHT: f32 = 349.0;
const BLEND_ROW: f32 = 38.8;
const BLEND_GLYPH_INK: u32 = 0xFF808080;
const SLIDER_REST: Themed = Themed(0xFF5A5A5A, 0xFFBEBEBE);
/// Opening, the blend editor grows over this long; closing, it goes faster.
const BLEND_OPEN: f32 = 0.25;
const BLEND_CLOSE: f32 = 0.1;
/// A wheel or trackpad left alone this long (seconds) lets the modes go, to settle on a row.
const BLEND_WHEEL_PAUSE: f64 = 0.12;
/// A row slid left shows its buttons, each this wide, this far apart; slid right this far, it is
/// picked.
const SWIPE_BUTTON: f32 = 82.0;
const SWIPE_GAP: f32 = 2.0;
const SWIPE_FILL: u32 = 0xFF3F3F3F;
const SWIPE_INK: u32 = 0xFFC1C1C1;
const SWIPE_DELETE: u32 = 0xFFFF473D;
const PICK_REACH: f32 = 72.0;
/// A press moved this far (points) slides its row; held still this long, it is a hold.
const SLOP: f32 = 8.0;
const HOLD: std::time::Duration = std::time::Duration::from_millis(400);
/// A dragged row this near an end of the list scrolls it, at most this far a second.
const DRAG_EDGE: f32 = 56.0;
const DRAG_SCROLL: f32 = 480.0;
/// A dragged row this far out past the panel's side is lifted out of it, to drop elsewhere.
const LIFT_REACH: f32 = 24.0;

/// What a press on a row turned out to be.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Way {
    Undecided,
    /// Sideways: the row slides.
    Swipe,
    /// Held: the row is dragged up or down to move it.
    Reorder,
    /// Moved up or down first: drag the list and let it coast at release.
    Scroll,
    /// A row that cannot be reordered was held.
    Ignored,
}

/// A press on a row, followed until let go: whose, where and when it went down, what it became,
/// how far the row was slid as it went down, and whether it is a mouse's (not a finger's).
#[derive(Clone, Copy)]
struct RowPress {
    id: u64,
    origin: Pos2,
    since: Instant,
    way: Way,
    start: f32,
    mouse: bool,
    contact: Option<crate::held_layers::Contact>,
}

/// The blend editor open under a layer's row: how far its modes are scrolled (points, the first
/// in the band at 0; past an end while stretched) and how they are moving.
struct Blend {
    id: u64,
    scroll: f32,
    motion: BlendMotion,
}

/// How a blend editor's modes are moving.
#[derive(Clone, Copy)]
enum BlendMotion {
    /// At rest on a row.
    Resting,
    /// Held, pressed with the list where a pull of `start` (points, unstretched) takes it, and
    /// following the finger from there, last at `y`; `caught` when it was moving as it was
    /// pressed, for letting go without dragging then only to stop it.
    Held { start: f32, caught: bool, y: f32 },
    /// Scrolled by a wheel or trackpad, last at `last` (seconds).
    Wheel { last: f64 },
    /// Let go at `since` (seconds), moving on as `coast` says.
    Coasting { coast: ScrollMotion, since: f64 },
    /// A tapped mode scrolling from `from` to the band at `to` since `since` (seconds): the list
    /// takes no touches and shows no modes on the way.
    Tapped { from: f32, to: f32, since: f64 },
}

impl Blend {
    /// Moving under a finger or a wheel, or by itself after them: each mode reaching the band
    /// shows on the layer, the whole movement one undo step.
    fn moving(&self) -> bool {
        matches!(self.motion, BlendMotion::Held { .. } | BlendMotion::Wheel { .. } | BlendMotion::Coasting { .. })
    }

    /// Where a finger or a wheel has to have taken the list (unstretched) for it to be where it is.
    fn pull(&self, rows: u32) -> f32 {
        blend_pull_for(self.scroll, BLEND_ROW, rows, BLEND_LIST_HEIGHT)
    }

    /// Taken to `pull`: there between the ends, stretched past them.
    fn pull_to(&mut self, pull: f32, rows: u32) {
        self.scroll = blend_pulled(pull, BLEND_ROW, rows, BLEND_LIST_HEIGHT);
    }

    /// Let go at `now` (seconds) going `speed` (points a second, down the list).
    fn let_go(&mut self, speed: f32, now: f64, rows: u32) {
        let end = BLEND_ROW * rows.saturating_sub(1) as f32;
        let speed = scroll_drag_velocity(self.scroll, speed, 0.0, end, BLEND_LIST_HEIGHT);
        self.motion = BlendMotion::Coasting { coast: blend_coast(self.scroll, speed, BLEND_ROW, rows), since: now };
    }

    /// Moves on to `now` (seconds): a wheel left alone lets go, and what moves by itself goes on.
    fn advance(&mut self, now: f64, rows: u32) {
        if let BlendMotion::Wheel { last, .. } = self.motion
            && now - last >= BLEND_WHEEL_PAUSE
        {
            self.let_go(0.0, now, rows);
        }
        let step = match self.motion {
            BlendMotion::Coasting { coast, since } => blend_coast_at(coast, (now - since) as f32),
            BlendMotion::Tapped { from, to, since } => blend_tap_at(from, to, (now - since) as f32),
            _ => return,
        };
        self.scroll = step.position;
        if step.done {
            self.motion = BlendMotion::Resting;
        }
    }
}

#[derive(Default)]
pub struct Layers {
    /// Floating in a window of its own: what its strips had done to them this frame.
    pub chrome: panel::FloatingChrome,
    /// Hanging from its button, whether a plugin lets it float (its grabber then shows), and while
    /// the grabber is dragged, where the press began and where the pointer is (the window's points).
    pub floats: bool,
    pub undock: Option<(egui::Pos2, egui::Pos2)>,
    /// Each layer's thumbnail and the pixels' version it shows.
    thumbnails: HashMap<u64, (u64, TextureHandle)>,
    thumb_frame: ThumbnailFrame,
    #[cfg(test)]
    former_thumbnail_versions: bool,
    #[cfg(test)]
    version_work: VersionMapWork,
    /// The current layer's options: whose (kept while they fade), and their coming and going.
    options: Option<u64>,
    options_menu: Menu,
    /// The title's menu, and Delete's question.
    title_menu: Menu,
    /// The +'s menu, while plugins add kinds of layer: a plain layer or one of each kind.
    add_menu: Menu,
    deleting: Alert,
    /// Asked before a layer the meshes of a texture set share goes, and which.
    deleting_shared: Alert,
    shared_going: Option<u64>,
    /// Delete on a locked layer's row: why not.
    locked: Alert,
    /// A layer renamed in place: which, the name as typed, and whether it has been focused.
    renaming: Option<(u64, String, bool)>,
    blend: Option<Blend>,
    /// A press on a row; how far each row is slid (points, left negative); the row slid open.
    press: Option<RowPress>,
    slid: HashMap<u64, f32>,
    swiped: Option<u64>,
    /// The rows that go with a dragged one (its mask, a group's layers), and where each lay as the
    /// drag began (they are drawn from there, as far as the pointer has gone since: under it,
    /// wherever the list lays them).
    dragged_rows: Vec<u64>,
    drag_starts: HashMap<u64, Rect>,
    /// The drag as the core follows it, and where the rows land if let go now, how far each other
    /// row stands aside to show it, and a row held over (outlined).
    dragging: Option<std::sync::Arc<RowDragging>>,
    drag_now: Option<RowDragNow>,
    /// Where the dragged row was drawn last (for the tests to see it under the pointer).
    #[cfg(test)]
    dragged_drawn: Option<Rect>,
    #[cfg(test)]
    former_mask_membership: bool,
    #[cfg(test)]
    mask_membership_work: MaskMembershipWork,
    #[cfg(test)]
    former_closed_contents: bool,
    #[cfg(test)]
    closed_contents_work: ClosedContentsWork,
    #[cfg(test)]
    miniature_trace: Vec<(u64, u32, Rect, bool, bool, bool)>,
    #[cfg(test)]
    former_model_items: bool,
    #[cfg(test)]
    model_items_work: ModelItemsWork,
    last_rows: HashMap<u64, Rect>,
    list: Option<Rect>,
    list_can_scroll: bool,
    list_drag: Option<RowDrag>,
    /// The panel's box and its rows where the window has them, as last shown: where layers held out
    /// of it drop.
    box_on_window: Option<Rect>,
    drop_layer: Option<egui::LayerId>,
    rows_on_window: HashMap<u64, Rect>,
    /// A row dragged out past the panel's side: its layer, to be lifted out and held (the app takes
    /// it).
    pub(crate) lifted: Option<(u64, crate::held_layers::Contact)>,
    scroll_by: f32,
    /// A press on a row's visibility box: whose, since when, and whether holding it has acted.
    box_press: Option<(u64, Instant, bool)>,
    /// The fingers on a touch screen, two put on two rows being pinched, and two put on one row.
    touches: HashMap<u64, Pos2>,
    pinch: Option<Pinch>,
    twin: Option<Twin>,
    /// What the panel asks of the app: a notice to show, a layer's contents copied, the chosen
    /// layers shared, a text layer's text edited.
    pub notice: Option<(String, bool, menrva_core::NoticeKind)>,
    pub copied: Option<ThumbnailImage>,
    pub share: bool,
    pub edit_text: Option<u64>,
    /// The plugins' actions for the current layer's options, and the one tapped there, to run.
    pub plugin_actions: Vec<menrva_core::PluginAction>,
    /// The plugins' actions for the panel itself: a row each under the background's (interface 12).
    pub panel_actions: Vec<menrva_core::PluginAction>,
    /// The kinds of layer the plugins on add, which the + offers beside a plain layer.
    pub layer_kinds: Vec<menrva_core::PluginKind>,
    /// The filter layers the plugins on offer (interface 17): the + offers a Filter Layer that
    /// lists them; asked to list them, and asked for the current filter layer's settings.
    pub layer_filters: Vec<menrva_core::PluginLayerFilter>,
    pub filter_list: bool,
    pub filter_settings: Option<std::sync::Arc<menrva_core::FilterLayerSettingsRequest>>,
    pub run_action: Option<String>,
    /// Layer Opacity asked for the current layer (two fingers tapped on its row).
    pub layer_opacity: bool,
    /// The background's colour asked for: its row tapped anywhere but on its box.
    pub pick_background: bool,
    /// On a model: the mesh open (its texture set's layers under it), the layer whose channels
    /// show, the channel whose colour shows, each channel's own colour (hue, saturation,
    /// brightness) kept while another is painted, the meshes' and channels' pictures, and the
    /// frame the panel last showed in (the meshes are pictured anew as it opens).
    open_mesh: Option<usize>,
    /// How far each mesh's row is slid (points, left negative), the one slid open, and a press on
    /// one: where along it, and how far it was slid then.
    mesh_slid: HashMap<usize, f32>,
    mesh_swiped: Option<usize>,
    mesh_press: Option<(usize, f32, f32)>,
    /// A material tray belongs to an exact texture set and its layer, not the bare layer ID.
    tray_for: Option<(u32, u64)>,
    channel: u32,
    channel_colours: [Option<[f32; 3]>; 3],
    /// All lazy rows in one opening use the same admitted camera orientation.
    mesh_pose: Option<ModelSubmeshThumbnailPose>,
    /// The isolated row's raw Normal/AO and actually rendered composite owners.
    mesh_pictures: HashMap<usize, (ModelSubmeshThumbnailVersion, TextureHandle)>,
    /// Each tile is labelled by its own actual rendered canvas and layer version.
    channel_pictures: HashMap<(u32, u64), (ModelChannelThumbnailVersion, TextureHandle)>,
    last_frame: u64,
}

/// What the list shows: a layer's row (its corners, how far in it sits, whether its texture set's
/// meshes share it), or on a model a texture set's name or a mesh's row.
enum Item<'a> {
    Set { name: ItemLabel<'a>, first: bool },
    Mesh { index: usize, name: ItemLabel<'a>, open: bool, corners: (f32, f32) },
    Layer { l: &'a LayerInfo, corners: (f32, f32), indent: f32, shared: bool },
}

/// Both model labels belong to the immutable ModelInfo already held by
/// the show pass. Only the native comparison owns the former copies.
enum ItemLabel<'a> {
    Borrowed(&'a str),
    #[cfg(test)]
    Former(String),
}

impl ItemLabel<'_> {
    fn as_str(&self) -> &str {
        match self {
            Self::Borrowed(name) => name,
            #[cfg(test)]
            Self::Former(name) => name.as_str(),
        }
    }
}

#[cfg(test)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct ModelItemsWork {
    mesh_visits: usize,
    filtered_vectors: usize,
    filtered_entries: usize,
    filtered_capacity: usize,
    cloned_names: usize,
    cloned_name_bytes: usize,
}

/// Whether the layers shown are a texture set's that several meshes share.
fn shared_by_meshes(session: &CanvasSession) -> bool {
    let painted = session.texture_set();
    session.model_info().is_some_and(|m| m.submeshes.iter().filter(|s| s.texture_set == painted).count() > 1)
}

/// The list's items in order: the layers (top first), or on a model each texture set's name and
/// meshes, the open mesh's layers under it when its set is the one `painted` on.
fn items<'a>(
    shown: &[&'a LayerInfo],
    model: Option<&'a ModelInfo>,
    open_mesh: Option<usize>,
    painted: u32,
    #[cfg(test)] work: &mut ModelItemsWork,
) -> Vec<Item<'a>> {
    let Some(model) = model else {
        let last = shown.len().saturating_sub(1);
        return shown
            .iter()
            .enumerate()
            .map(|(i, l)| Item::Layer {
                l,
                // the list's ends round; the rows between are square
                corners: (if i == 0 { LIST_CORNER } else { 0.0 }, if i == last { LIST_CORNER } else { 0.0 }),
                indent: 0.0,
                shared: false,
            })
            .collect();
    };
    let mut out = Vec::new();
    for (set, name) in model.texture_sets.iter().enumerate() {
        let mut meshes = model
            .submeshes
            .iter()
            .enumerate()
            .filter(|(_, m)| {
                #[cfg(test)]
                {
                    work.mesh_visits += 1;
                }
                m.texture_set as usize == set
            })
            .peekable();
        if meshes.peek().is_none() {
            continue;
        }
        out.push(Item::Set { name: ItemLabel::Borrowed(name), first: set == 0 });
        let mut first = true;
        while let Some((index, m)) = meshes.next() {
            let last_mesh = meshes.peek().is_none();
            let under = open_mesh == Some(index) && set as u32 == painted && !shown.is_empty();
            let corners = (if first { LIST_CORNER } else { 0.0 }, if last_mesh && !under { LIST_CORNER } else { 0.0 });
            out.push(Item::Mesh { index, name: ItemLabel::Borrowed(&m.name), open: under, corners });
            if under {
                // The filtered set has several meshes exactly when this
                // mesh has a predecessor or a successor in that set.
                let shared = !first || !last_mesh;
                let n = shown.len();
                for (i, l) in shown.iter().enumerate() {
                    let end = last_mesh && i + 1 == n;
                    let corners = (0.0, if end { LIST_CORNER } else { 0.0 });
                    out.push(Item::Layer { l, corners, indent: GROUP_INDENT, shared });
                }
            }
            first = false;
        }
    }
    out
}

/// The former complete filtered vectors and owned strings, retained only
/// for same-artifact measurements through the ordinary item row painter.
#[cfg(test)]
fn former_items<'a>(
    shown: &[&'a LayerInfo],
    model: Option<&'a ModelInfo>,
    open_mesh: Option<usize>,
    painted: u32,
    work: &mut ModelItemsWork,
) -> Vec<Item<'a>> {
    let Some(model) = model else { return items(shown, None, open_mesh, painted, work) };
    let mut out = Vec::new();
    for (set, name) in model.texture_sets.iter().enumerate() {
        let meshes: Vec<(usize, &menrva_core::SubmeshInfo)> = model
            .submeshes
            .iter()
            .enumerate()
            .filter(|(_, m)| {
                work.mesh_visits += 1;
                m.texture_set as usize == set
            })
            .collect();
        work.filtered_vectors += usize::from(meshes.capacity() > 0);
        work.filtered_entries += meshes.len();
        work.filtered_capacity += meshes.capacity();
        if meshes.is_empty() {
            continue;
        }
        work.cloned_names += 1;
        work.cloned_name_bytes += name.len();
        out.push(Item::Set { name: ItemLabel::Former(name.clone()), first: set == 0 });
        let count = meshes.len();
        for (k, (index, m)) in meshes.into_iter().enumerate() {
            let last_mesh = k + 1 == count;
            let under = open_mesh == Some(index) && set as u32 == painted && !shown.is_empty();
            let corners = (if k == 0 { LIST_CORNER } else { 0.0 }, if last_mesh && !under { LIST_CORNER } else { 0.0 });
            work.cloned_names += 1;
            work.cloned_name_bytes += m.name.len();
            out.push(Item::Mesh { index, name: ItemLabel::Former(m.name.clone()), open: under, corners });
            if under {
                let n = shown.len();
                for (i, l) in shown.iter().enumerate() {
                    let end = last_mesh && i + 1 == n;
                    let corners = (0.0, if end { LIST_CORNER } else { 0.0 });
                    out.push(Item::Layer { l, corners, indent: GROUP_INDENT, shared: count > 1 });
                }
            }
        }
    }
    out
}

impl Layers {
    /// Tests: the options of layer `id` open at once.
    #[cfg(test)]
    pub(crate) fn open_options(&mut self, id: u64) {
        self.options = Some(id);
        self.options_menu.open_whole();
    }

    /// Tests: the blend editor of layer `id` open at once.
    #[cfg(test)]
    pub(crate) fn open_blend(&mut self, id: u64) {
        self.blend = Some(Blend { id, scroll: 0.0, motion: BlendMotion::Resting });
    }
}

impl Layers {
    /// Another artwork is shown: its thumbnails are read anew.
    pub fn forget(&mut self) {
        self.thumbnails.clear();
        self.thumb_frame = ThumbnailFrame::default();
        self.options = None;
        self.options_menu.close();
        self.title_menu.close();
        self.add_menu.close();
        self.renaming = None;
        self.blend = None;
        self.press = None;
        self.slid.clear();
        self.swiped = None;
        self.open_mesh = None;
        self.tray_for = None;
        self.channel = 0;
        self.channel_colours = [None; 3];
        self.mesh_pose = None;
        self.mesh_pictures.clear();
        self.channel_pictures.clear();
    }

    /// Scope is the actual selected texture/channel owner, whose distinct canvases can
    /// have equal layer ids and version counters. A different scope never reuses their pictures.
    fn thumbnail_frame(&mut self, ctx: &egui::Context, session: &CanvasSession) {
        let frame = ctx.cumulative_frame_nr();
        let scope = (session.texture_set(), session.model_channel());
        if self.thumb_frame.frame == Some(frame) && self.thumb_frame.scope == scope {
            return;
        }
        // Even if navigation changes its source inside a multi-pass UI frame, do not
        // replenish that frame's read allowance.
        let new_frame = self.thumb_frame.frame != Some(frame);
        if self.thumb_frame.scope != scope {
            self.thumbnails.clear();
            self.channel_pictures.clear();
            self.thumb_frame.missing.clear();
        }
        if new_frame {
            self.thumb_frame.attempted = 0;
            #[cfg(test)]
            self.thumb_frame.admitted.fill(None);
        }
        self.thumb_frame.frame = Some(frame);
        self.thumb_frame.missing.retain(|_, when| when.elapsed() < THUMB_MISSING_COOLDOWN);
        self.thumb_frame.scope = scope;
        self.thumb_frame.ready = new_frame && session.desktop_thumbnail_work_allowed();
        self.thumb_frame.versions.clear();
        self.thumb_frame.channel_sources = None;
        if self.thumb_frame.ready {
            let versions = session.layer_versions().into_iter().map(|v| (v.id, v.version));
            // clear() already kept the map's allocation. Refill that owner instead of
            // discarding it for another freshly collected map every idle frame.
            #[cfg(test)]
            let before = self.thumb_frame.versions.capacity();
            #[cfg(not(test))]
            self.thumb_frame.versions.extend(versions);
            #[cfg(test)]
            {
                if self.former_thumbnail_versions {
                    self.thumb_frame.versions = versions.collect();
                    self.version_work.replacements += 1;
                    self.version_work.replacement_capacity += self.thumb_frame.versions.capacity();
                } else {
                    self.thumb_frame.versions.extend(versions);
                }
                let after = self.thumb_frame.versions.capacity();
                self.version_work.snapshots += 1;
                self.version_work.entries_loaded += self.thumb_frame.versions.len();
                self.version_work.capacity_before = before;
                self.version_work.capacity_after = after;
                self.version_work.growths += usize::from(after > before);
            }
            self.thumbnails.retain(|id, _| self.thumb_frame.versions.contains_key(id));
            if let Some((part, id)) = self.tray_for.filter(|(part, _)| *part == scope.0) {
                self.thumb_frame.channel_sources =
                    session.desktop_channel_thumbnail_sources(part, id).map(|sources| (part, id, sources));
            }
        } else {
            ctx.request_repaint_after(THUMB_RETRY);
        }
    }

    fn admit_thumbnail(&mut self, ctx: &egui::Context, session: &CanvasSession, key: ThumbKey) -> bool {
        // Already attempted this exact missing source recently. Skip it so later
        // visible rows can get the budget. No idle timer merely for an absent map.
        if self.thumb_frame.missing.get(&key).is_some_and(|when| when.elapsed() < THUMB_MISSING_COOLDOWN) {
            return false;
        }
        if !self.thumb_frame.ready
            || self.thumb_frame.scope != (session.texture_set(), session.model_channel())
            || !session.desktop_thumbnail_work_allowed()
        {
            ctx.request_repaint_after(THUMB_RETRY);
            return false;
        }
        if self.thumb_frame.attempted >= THUMBS_A_FRAME {
            ctx.request_repaint();
            return false;
        }
        #[cfg(test)]
        {
            self.thumb_frame.admitted[self.thumb_frame.attempted] = Some(key);
        }
        self.thumb_frame.attempted += 1;
        true
    }

    fn thumbnail_missing(&mut self, key: ThumbKey) {
        // Bounded admission history, no full-image or per-document unbounded cache.
        if self.thumb_frame.missing.len() >= 32
            && let Some(oldest) = self.thumb_frame.missing.iter().min_by_key(|(_, when)| **when).map(|(key, _)| *key)
        {
            self.thumb_frame.missing.remove(&oldest);
        }
        self.thumb_frame.missing.insert(key, Instant::now());
    }

    /// A menu of the panel's is open: a press elsewhere only closes it.
    pub fn modal(&self) -> bool {
        self.options_menu.is_open()
            || self.title_menu.is_open()
            || self.add_menu.is_open()
            || self.deleting.is_open()
            || self.deleting_shared.is_open()
            || self.locked.is_open()
    }

    /// Shows the panel hanging from its button, or floating in a window of its own, as `hang`
    /// says; returns where it is (points).
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        look: &mut Look,
        session: &CanvasSession,
        colours: &mut Colours,
        hang: panel::Hang,
        backdrops: &mut Vec<f32>,
    ) -> Rect {
        let screen = panel::screen(ctx);
        let (left, arrow_x) = match hang {
            panel::Hang::Button(button) => panel::place(ctx, LAYERS_WIDTH, button.center().x),
            panel::Hang::Floating(window) => (window.left(), 0.0),
        };
        // On a model, every lazy mesh row uses the camera from this opening,
        // even if the model turns while a later row is waiting for the read budget.
        // Its paint and lights remain those actually present at each capture.
        let frame = ctx.cumulative_frame_nr();
        let reopening = frame > self.last_frame + 1;
        if reopening {
            self.mesh_pose = None;
            self.channel_pictures.clear();
        }
        let (model, mesh_owner_changed) = session.desktop_model_info_with_submesh_pose(&mut self.mesh_pose);
        let chosen_tile = model.is_some() && session.channel_tile_chosen();
        if reopening || mesh_owner_changed {
            self.mesh_pictures.clear();
            self.thumb_frame.missing.retain(|key, _| !matches!(key, ThumbKey::Mesh(..)));
        }
        self.last_frame = frame;
        let top = screen.top() + pc::BAR_HEIGHT;
        let layers = session.layers();
        self.thumbnail_frame(ctx, session);
        // The version map itself does not change during this drawing pass. Copy a
        // row's value before mutably drawing it, as the group and channel tray already
        // do; the dragged/pinched rows keep that value in their owned RowLook.
        #[cfg(test)]
        let former_versions = self.former_thumbnail_versions.then(|| {
            let copy = self.thumb_frame.versions.clone();
            self.version_work.clones += 1;
            self.version_work.cloned_entries += copy.len();
            self.version_work.cloned_capacity += copy.capacity();
            copy
        });
        let modes = menrva_core::blend_modes();
        // a closed group's layers are left out
        let collapsed: Vec<u64> =
            layers.iter().filter(|l| l.kind == LayerType::Group && l.collapsed).map(|l| l.id).collect();
        // This snapshot already needs a pass to collect parents. Collect
        // actual mask owners in that same pass, without an extra source
        // traversal per row height and RowLook. Documents without masks
        // do not allocate a set, and need no hash lookup to answer false.
        let mut mask_parents = HashSet::new();
        #[cfg(test)]
        let former_mask_membership = self.former_mask_membership;
        #[cfg(test)]
        let mask_work = std::cell::Cell::new(MaskMembershipWork::default());
        let parents: HashMap<u64, Option<u64>> = layers
            .iter()
            .map(|l| {
                #[cfg(test)]
                {
                    if former_mask_membership {
                        return (l.id, l.parent);
                    }
                    let mut work = mask_work.get();
                    work.indexed_rows += 1;
                    mask_work.set(work);
                }
                if l.kind == LayerType::Mask
                    && let Some(owner) = l.parent
                {
                    mask_parents.insert(owner);
                }
                (l.id, l.parent)
            })
            .collect();
        #[cfg(test)]
        {
            let mut work = mask_work.get();
            work.owners = mask_parents.len();
            work.capacity = mask_parents.capacity();
            mask_work.set(work);
        }
        let hidden = |l: &LayerInfo| {
            let mut at = l.parent;
            for _ in 0..64 {
                let Some(p) = at else { return false };
                if collapsed.contains(&p) {
                    return true;
                }
                at = parents.get(&p).copied().flatten();
            }
            false
        };
        let shown: Vec<&LayerInfo> = layers.iter().filter(|l| !hidden(l)).collect();
        // The source snapshot already lives through all ordinary, pinched
        // and dragged row painting. Keep miniature references in this pass
        // only, never cloned LayerInfo rows in the mutable panel owner.
        #[cfg(not(test))]
        let miniatures = ClosedContents::Borrowed(closed_contents(&layers, |l| l));
        #[cfg(test)]
        let miniatures = if self.former_closed_contents {
            ClosedContents::Former(closed_contents(&layers, |l| {
                self.closed_contents_work.prepared += 1;
                self.closed_contents_work.prepared_clones += 1;
                self.closed_contents_work.cloned_name_bytes += l.name.len();
                (*l).clone()
            }))
        } else {
            ClosedContents::Borrowed(closed_contents(&layers, |l| {
                self.closed_contents_work.prepared += 1;
                l
            }))
        };
        let indexed_masked = |l: &LayerInfo| !mask_parents.is_empty() && mask_parents.contains(&l.id);
        #[cfg(not(test))]
        let masked = indexed_masked;
        #[cfg(test)]
        let masked = |l: &LayerInfo| {
            let mut work = mask_work.get();
            work.queries += 1;
            let present = if former_mask_membership {
                // Literal former predicate and its actual short-circuit visits.
                layers.iter().any(|m| {
                    work.scan_visits += 1;
                    m.kind == LayerType::Mask && m.parent == Some(l.id)
                })
            } else {
                work.index_queries += 1;
                work.empty_queries += usize::from(mask_parents.is_empty());
                indexed_masked(l)
            };
            mask_work.set(work);
            present
        };
        // a closed group's row grows as it closes
        let height_of = |l: &LayerInfo| match l.kind {
            LayerType::Group => {
                let closed =
                    ctx.animate_bool_with_time(egui::Id::unique(("group closed", l.id)), l.collapsed, GROUP_TURN);
                GROUP_HEIGHT + (GROUP_CLOSED_HEIGHT - GROUP_HEIGHT) * closed
            }
            LayerType::Mask => MASKED_ROW_HEIGHT,
            LayerType::Paint if masked(l) => MASKED_ROW_HEIGHT,
            LayerType::Paint => ROW_HEIGHT,
        };
        // each row's blend editor, open or opening or closing, and how far
        let open_blend = self.blend.as_ref().map(|b| b.id);
        let blend_shown: HashMap<u64, f32> = shown
            .iter()
            .filter(|l| l.kind != LayerType::Mask)
            .map(|l| {
                let open = open_blend == Some(l.id);
                let id = egui::Id::unique(("blend editor", l.id));
                let k = ctx.animate_bool_with_time(id, open, if open { BLEND_OPEN } else { BLEND_CLOSE });
                (l.id, ease(k))
            })
            .filter(|(_, k)| *k > 0.0)
            .collect();
        let editors: f32 = blend_shown.values().map(|k| k * BLEND_EDITOR_HEIGHT).sum();
        self.settle_slides(ctx, &shown);
        let part = session.texture_set();
        #[cfg(not(test))]
        let items = items(&shown, model.as_ref(), self.open_mesh, part);
        #[cfg(test)]
        let items = {
            let mut work = ModelItemsWork::default();
            let rows = if self.former_model_items {
                former_items(&shown, model.as_ref(), self.open_mesh, part, &mut work)
            } else {
                items(&shown, model.as_ref(), self.open_mesh, part, &mut work)
            };
            self.model_items_work = work;
            rows
        };
        let tray_for = self.tray_for.and_then(|(owner, id)| (model.is_some() && owner == part).then_some(id));
        let item_height = |item: &Item| match item {
            Item::Set { first, .. } => SET_HEADER + if *first { 0.0 } else { SET_GAP },
            Item::Mesh { .. } => ROW_HEIGHT + ROW_GAP,
            Item::Layer { l, .. } => height_of(l) + ROW_GAP + if tray_for == Some(l.id) { TRAY_HEIGHT } else { 0.0 },
        };
        // a model has no background row; the plugins' actions' rows come under it, each as tall
        let below = if model.is_some() {
            12.0
        } else {
            10.0 + 50.0 + self.panel_actions.len() as f32 * (10.0 + ACTION_ROW) + 12.0
        };
        let rows: f32 = items.iter().map(item_height).sum::<f32>() + editors + below;
        // as tall as its rows, up to the window's bottom less a gap
        let most = screen.bottom() - panel::POPOVER_GAP - top;
        let height = (panel::ARROW_HEIGHT + HEADER_HEIGHT + rows).min(most);
        let (rect, area) = match hang {
            panel::Hang::Button(_) => {
                let rect = Rect::from_min_size(pos2(left, top), vec2(LAYERS_WIDTH, height));
                let rect = panel::hung_rect(ctx, rect, panel::ARROW_HEIGHT + HEADER_HEIGHT + rows, panel::POPOVER_GAP);
                (rect, panel::area(ctx, egui::Id::unique("layers panel"), rect))
            }
            // floating, as big as its window, whatever its rows
            panel::Hang::Floating(window) => {
                (panel::floating_rect(window), panel::floating_area(ctx, egui::Id::unique("floating layers"), window))
            }
        };
        let any_picked = layers.iter().any(|l| l.picked);
        let current_mask_parent = layers.iter().find(|l| l.current && l.kind == LayerType::Mask).and_then(|l| l.parent);
        let current = layers.iter().find(|l| l.current).map(|l| l.id);
        // where the rows are, for the options to sit by theirs
        let mut row_rects: HashMap<u64, Rect> = HashMap::new();
        let mut tapped: Option<&LayerInfo> = None;
        let mut blend_tapped: Option<u64> = None;
        let mut title = Rect::NOTHING;
        let mut plus = Rect::NOTHING;
        // the only layer (masks aside) is cleared rather than deleted
        let alone = layers.iter().filter(|l| l.kind != LayerType::Mask).count() == 1;
        // where the pointer is, for rows dragged under it
        let pointer = ctx.input(|i| i.pointer.interact_pos()).map(|p| panel::in_panel(ctx, p));

        self.drop_layer = None;
        area.show(ctx, |ui| {
            self.drop_layer = Some(ui.layer_id());
            match hang {
                panel::Hang::Button(_) => {
                    ui.allocate_rect(rect, Sense::click());
                    panel::frame(ui, look, "layers frame", rect, arrow_x, backdrops);
                    let body = panel::body_in(ui.ctx(), rect);
                    self.undock = if self.floats { panel::undock_grabber(ui, body) } else { None };
                }
                panel::Hang::Floating(window) => {
                    ui.allocate_rect(window, Sense::click());
                    panel::floating_panel_frame(ui, look, "floating layers frame", window, backdrops);
                    self.chrome = panel::floating_chrome(ui, window);
                }
            }
            let body = panel::body_in(ui.ctx(), rect);
            // the chevron turns blue while layers are picked
            let (title_tapped, row) = panel::header_title(ui, look, body, tr("Layers"), 24.0, true, any_picked);
            title = row;
            if title_tapped {
                self.title_menu.open();
            }
            plus = Rect::from_min_size(pos2(body.right() - 18.0 - 40.0, body.top() + 12.0), vec2(40.0, 41.0));
            look.icon(ui, &icons::PLUS_MEDIUM, plus.center(), 41.0, argb(PANEL_GLYPH));
            if ui.interact(plus, ui.scope_id().with("new layer"), Sense::click()).clicked() {
                // with plugins' kinds of layer or filter layers on, it asks which
                if !self.layer_kinds.is_empty() || !self.layer_filters.is_empty() {
                    self.add_menu.open();
                } else if session.add_layer() == 0 {
                    crate::files::no_room(session);
                }
            }
            let list = Rect::from_min_max(
                pos2(body.left() + 12.0, body.top() + HEADER_HEIGHT),
                pos2(body.right() - 12.0, body.bottom()),
            );
            let mut read = 0;
            self.list = Some(list);
            ui.scope_builder(UiBuilder::new().max_rect(list), |ui| {
                let layout = ScrollArea::vertical()
                    .id_salt("layers list")
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                    .row_drag(self.list_drag.take())
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                        // A reordered row held near an edge scrolls the list directly.
                        ui.scroll_with_delta_animation(
                            vec2(0.0, -std::mem::take(&mut self.scroll_by)),
                            egui::style::ScrollAnimation::none(),
                        );
                        let mut dragged = Vec::new();
                        let mut squeezed = Vec::new();
                        for item in &items {
                            let (l, (t, b), indent, shared) = match item {
                                Item::Set { name, first } => {
                                    set_header(ui, name.as_str(), *first);
                                    continue;
                                }
                                Item::Mesh { index, name, open, corners } => {
                                    let appearance_version = model
                                        .as_ref()
                                        .and_then(|m| m.submeshes.get(*index))
                                        .and_then(|m| self.mesh_pose.as_ref()?.appearance_version(m.texture_set));
                                    self.submesh_row(
                                        ui,
                                        look,
                                        session,
                                        colours,
                                        *index,
                                        appearance_version,
                                        name.as_str(),
                                        *open,
                                        *corners,
                                    );
                                    ui.add_space(ROW_GAP);
                                    continue;
                                }
                                Item::Layer { l, corners, indent, shared } => (*l, *corners, *indent, *shared),
                            };
                            let height = height_of(l);
                            let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
                            row_rects.insert(l.id, row);
                            // the current mask's layer, or the current layer's mask
                            let owner = current_mask_parent == Some(l.id)
                                || (l.kind == LayerType::Mask && l.parent.is_some() && l.parent == current);
                            // on a model with a channel's tile chosen, the tile is blue, not the row
                            let chosen = l.current && !chosen_tile;
                            let mark = layer_mark(chosen, l.picked, owner);
                            let quiet = mark.and_then(|m| layer_treatment(ui.ctx(), m));
                            let fill = quiet.map_or_else(
                                || {
                                    if chosen {
                                        argb(pc::ACCENT)
                                    } else if l.picked {
                                        argb(PICKED_ROW)
                                    } else if owner {
                                        argb(MASK_OWNER_ROW)
                                    } else {
                                        argb(LAYER_ROW)
                                    }
                                },
                                |q| q.fill,
                            );
                            #[cfg(not(test))]
                            let version = self.thumb_frame.versions.get(&l.id).copied();
                            #[cfg(test)]
                            let version = {
                                let versions = former_versions.as_ref().unwrap_or(&self.thumb_frame.versions);
                                let version = versions.get(&l.id).copied();
                                self.version_work.row_lookups += 1;
                                self.version_work.row_values += usize::from(version.is_some());
                                version
                            };
                            let looks = RowLook {
                                corners: (t, b),
                                fill,
                                quiet,
                                version,
                                masked: masked(l),
                                indent,
                                shared,
                                cube: (model.is_some() && l.kind != LayerType::Mask)
                                    .then_some(l.current && chosen_tile),
                                chosen,
                                held: self.drag_now.as_ref().is_some_and(|n| n.place == RowDrop::Onto { target: l.id }),
                            };
                            if self.dragged_rows.contains(&l.id) {
                                // held and dragged: drawn where it is dragged to, over the rest
                                dragged.push((l, row, looks));
                            } else if let Some((dy, upper)) = self.pinch.as_ref().and_then(|p| p.moved(l.id)) {
                                // pinched: drawn after the rest, moved part of its finger's way
                                squeezed.push((l, row.translate(vec2(0.0, dy)), looks, upper));
                            } else {
                                let slide = self.slid.get(&l.id).copied().unwrap_or(0.0);
                                let way = self.making_way(l.id);
                                let aside =
                                    ui.ctx().animate_value_with_time(ui.scope_id().with(("aside", l.id)), way, 0.3);
                                let row = row.translate(vec2(0.0, aside));
                                let at = row.translate(vec2(slide, 0.0));
                                if slide < 0.0 {
                                    self.swipe_buttons(ui, session, l, row, slide, alone);
                                }
                                let id = ui.scope_id().with(("row", l.id));
                                let response = ui.interact(at.intersect(row), id, Sense::click_and_drag());
                                if crate::studio_skin::current(ui.ctx()).is_some() {
                                    response.widget_info(|| {
                                        egui::WidgetInfo::selected(
                                            egui::Role::Button,
                                            true,
                                            chosen || l.picked,
                                            &l.name,
                                        )
                                    });
                                    if response.hovered() {
                                        let label = mark.map_or_else(
                                            || l.name.clone(),
                                            |m| format!("{} — {}", l.name, tr(m.label())),
                                        );
                                        let _ = response.clone().on_hover_text(label);
                                    }
                                }
                                if response.is_pointer_button_down_on()
                                    && self.press.is_none()
                                    && let Some(window_origin) = ui.input(|i| i.pointer.interact_pos())
                                {
                                    let origin = panel::in_panel(ctx, window_origin);
                                    let since = Instant::now();
                                    let way = Way::Undecided;
                                    // a tablet's pen moving the mouse pointer goes as a finger
                                    let mouse = !ui.input(|i| i.any_touches()) && crate::pen::mouse_pen().is_none();
                                    self.press = Some(RowPress {
                                        id: l.id,
                                        origin,
                                        since,
                                        way,
                                        start: slide,
                                        mouse,
                                        contact: crate::held_layers::Contact::begin(ctx, window_origin),
                                    });
                                }
                                let mut row_ui = ui.new_child(UiBuilder::new().max_rect(row));
                                row_ui.set_clip_rect(row.intersect(ui.clip_rect()));
                                if self.draw_row(
                                    &mut row_ui,
                                    look,
                                    session,
                                    l,
                                    at,
                                    looks,
                                    &modes,
                                    &miniatures,
                                    &mut read,
                                ) {
                                    blend_tapped = Some(l.id);
                                }
                                // a tap, not a slide or a hold
                                if response.clicked() && self.press.is_none_or(|p| p.way == Way::Undecided) {
                                    tapped = Some(l);
                                    self.swiped = None;
                                }
                            }
                            if tray_for == Some(l.id) {
                                let (tray, _) =
                                    ui.allocate_exact_size(vec2(ui.available_width(), TRAY_HEIGHT), Sense::hover());
                                self.channel_tray(ui, session, colours, l, tray);
                            }
                            ui.add_space(ROW_GAP);
                            // its blend modes and opacity open under it, the panel growing as
                            // they come
                            if let Some(&k) = blend_shown.get(&l.id) {
                                let (space, _) = ui.allocate_exact_size(
                                    vec2(ui.available_width(), k * BLEND_EDITOR_HEIGHT),
                                    Sense::hover(),
                                );
                                let editor = Rect::from_min_size(space.min, vec2(space.width(), BLEND_EDITOR_HEIGHT));
                                let mut ui = ui.new_child(UiBuilder::new().max_rect(editor));
                                ui.set_clip_rect(space.intersect(ui.clip_rect()));
                                ui.multiply_opacity(k);
                                self.blend_editor(&mut ui, look, session, l, editor, &modes);
                            }
                        }
                        if model.is_none() {
                            ui.add_space(10.0);
                            self.pick_background |= background_row(ui, look, session);
                            for action in &self.panel_actions {
                                ui.add_space(10.0);
                                if action_row(ui, &action.label) {
                                    self.run_action = Some(action.key.clone());
                                }
                            }
                        }
                        ui.add_space(12.0);
                        // the pinched rows over the rest, the upper over the lower
                        squeezed.sort_by_key(|s| s.3);
                        for (l, at, looks, _) in squeezed {
                            let mut row_ui = ui.new_child(UiBuilder::new().max_rect(at));
                            self.draw_row(&mut row_ui, look, session, l, at, looks, &modes, &miniatures, &mut read);
                        }
                        // the dragged rows under the pointer, wherever the list lays them
                        let moved = self.press.zip(pointer).map_or(0.0, |(p, at)| at.y - p.origin.y);
                        for (l, row, looks) in dragged {
                            let at = self.drag_starts.get(&l.id).map_or(row, |r| r.translate(vec2(0.0, moved)));
                            #[cfg(test)]
                            if self.press.is_some_and(|p| p.id == l.id) {
                                self.dragged_drawn = Some(at);
                            }
                            let mut row_ui = ui.new_child(UiBuilder::new().max_rect(at));
                            self.draw_row(&mut row_ui, look, session, l, at, looks, &modes, &miniatures, &mut read);
                        }
                    });
                self.list_can_scroll = layout.content_size.y > layout.inner_rect.height();
            });
        });
        self.follow_press(ctx, session, &layers, &row_rects, rect);
        self.last_rows.clone_from(&row_rects);
        let to_window = panel::to_window(ctx);
        self.box_on_window = Some(to_window.mul_rect(rect));
        self.rows_on_window = row_rects.iter().map(|(id, r)| (*id, to_window.mul_rect(*r))).collect();
        self.follow_pinch(ctx, session, &row_rects);
        // a layer tapped: picked layers give way to it; the current one shows its options (or
        // hides them); any other becomes the current one
        if let Some(l) = tapped {
            if chosen_tile && l.kind != LayerType::Group {
                // on a model the row means the layer itself: its colour, no channel's tile
                session.leave_channel_tiles();
                self.follow_channel(session, colours);
                if !l.current {
                    session.select_layer(l.id);
                }
            } else if any_picked || !l.current {
                session.select_layer(l.id);
                self.options_menu.close();
            } else if self.options_menu.is_open() {
                self.options_menu.close();
            } else {
                self.options = Some(l.id);
                self.options_menu.open();
                if self.blend.take().is_some() {
                    session.finish_layer_blend();
                }
            }
        }
        if let Some(id) = blend_tapped {
            self.options_menu.close();
            let open = self.blend.as_ref().is_some_and(|b| b.id == id);
            if self.blend.is_some() {
                session.finish_layer_blend();
            }
            self.blend = (!open).then(|| {
                let at = layers
                    .iter()
                    .find(|l| l.id == id)
                    .map_or(0, |l| modes.iter().position(|m| m.id == l.blend).unwrap_or(0));
                Blend { id, scroll: at as f32 * BLEND_ROW, motion: BlendMotion::Resting }
            });
        }
        if let Some(l) = self.options.and_then(|id| layers.iter().find(|l| l.id == id)) {
            let row_y = row_rects.get(&l.id).map_or(rect.center().y, |r| r.center().y);
            self.layer_options(ctx, look, session, l, rect, row_y, backdrops);
        }
        self.title_menu(ctx, look, session, title, any_picked, backdrops);
        self.add_menu(ctx, look, session, plus, backdrops);
        // the title menu's Delete asks first
        // asked first; then, as measured, a locked one among them stops it, said why
        if self.deleting.show(ctx, look) == Some(Answer::Action) {
            if session.chosen_locked() {
                self.locked.tell(tr("Locked layer selection"), tr(LOCKED_DELETE), Some(&icons::PAGE_LOCKED));
            } else {
                session.delete_picked();
            }
        }
        if self.deleting_shared.show(ctx, look) == Some(Answer::Action)
            && let Some(id) = self.shared_going.take()
            && (session.layer_destructive_locked(id)
                || (!session.delete_layer(id) && session.layer_destructive_locked(id)))
        {
            self.locked.tell(tr("Locked layer selection"), tr(LOCKED_DELETE), Some(&icons::PAGE_LOCKED));
        }
        self.locked.show(ctx, look);
        #[cfg(test)]
        {
            self.mask_membership_work = mask_work.get();
        }
        match hang {
            panel::Hang::Button(_) => rect,
            panel::Hang::Floating(window) => window,
        }
    }

    /// The title's menu, under it: Select All; Group and Merge (with layers picked); Share and
    /// Duplicate; Delete (asking first).
    fn title_menu(
        &mut self,
        ctx: &egui::Context,
        look: &mut Look,
        session: &CanvasSession,
        title: Rect,
        picked: bool,
        backdrops: &mut Vec<f32>,
    ) {
        let ink = menu::INK;
        let mut entries =
            vec![Entry::Item(&icons::MENU_SELECT_ALL, menrva_core::message!("Select All"), ink), menu::DIVIDER];
        if picked {
            entries.push(Entry::Item(&icons::MENU_GROUP, menrva_core::message!("Group"), ink));
            entries.push(Entry::Item(&icons::MENU_MERGE, menrva_core::message!("Merge"), ink));
            entries.push(menu::DIVIDER);
        }
        entries.push(Entry::Item(&icons::MENU_SHARE, menrva_core::message!("Share"), ink));
        entries.push(Entry::Item(&icons::MENU_DUPLICATE, menrva_core::message!("Duplicate"), ink));
        entries.push(menu::DIVIDER);
        entries.push(Entry::Item(&icons::MENU_TRASH, menrva_core::message!("Delete"), menu::DANGER));
        let size = vec2(menu::LIBRARY_WIDTH, menu::entries_height(&entries));
        let screen = panel::screen(ctx);
        let left = (title.center().x - size.x / 2.0).clamp(screen.left(), (screen.right() - size.x).max(screen.left()));
        let rect = Rect::from_min_size(pos2(left, title.bottom().max(screen.top() + OPTIONS_TOP)), size);
        let mut tapped = None;
        self.title_menu.show(
            ctx,
            "layers title menu",
            rect,
            pos2(rect.center().x, rect.top()),
            menu::OVER_A_PANEL,
            backdrops,
            |ui| {
                tapped = menu::entries(ui, look, rect, &entries);
            },
        );
        let Some(Entry::Item(_, label, _)) = tapped.and_then(|i| entries.get(i)) else { return };
        self.title_menu.close();
        match *label {
            "Select All" => _ = session.pick_all_layers(),
            "Group" => _ = session.group_picked(),
            "Merge" => _ = session.merge_picked(),
            "Share" => self.share = true,
            "Duplicate" => {
                if !session.duplicate_picked() {
                    crate::files::no_room(session);
                }
            }
            _ => self.deleting.open(
                tr("Delete these layers?"),
                tr("Undo brings them back."),
                tr("Delete"),
                Some(&icons::TRASH),
            ),
        }
    }

    /// The +'s menu, under it, while plugins add kinds of layer: a plain layer, then one of each
    /// kind, named as its plugin names it.
    fn add_menu(
        &mut self,
        ctx: &egui::Context,
        look: &mut Look,
        session: &CanvasSession,
        plus: Rect,
        backdrops: &mut Vec<f32>,
    ) {
        if self.layer_kinds.is_empty() && self.layer_filters.is_empty() {
            self.add_menu.close();
        }
        let entries = add_entries(&self.layer_kinds, !self.layer_filters.is_empty());
        let size = vec2(menu::LIBRARY_WIDTH, menu::entries_height(&entries));
        let screen = panel::screen(ctx);
        let left = (plus.right() - size.x).clamp(screen.left(), (screen.right() - size.x).max(screen.left()));
        let rect = Rect::from_min_size(pos2(left, plus.bottom().max(screen.top() + OPTIONS_TOP)), size);
        let mut tapped = None;
        self.add_menu.show(
            ctx,
            "layers add menu",
            rect,
            pos2(rect.right(), rect.top()),
            menu::OVER_A_PANEL,
            backdrops,
            |ui| {
                tapped = menu::entries(ui, look, rect, &entries);
            },
        );
        let Some(at) = tapped.filter(|i| *i < entries.len()) else { return };
        self.add_menu.close();
        // the last, with filter layers offered: their list
        if !self.layer_filters.is_empty() && at + 1 == entries.len() {
            self.filter_list = true;
            return;
        }
        let added = match at.checked_sub(1).and_then(|k| self.layer_kinds.get(k)) {
            Some(kind) => session.add_plugin_layer(kind.key.clone()),
            None => session.add_layer(),
        };
        if added == 0 {
            crate::files::no_room(session);
        }
    }

    /// A row's fill and what is on it, at `at` (where it is slid or dragged to); true if its blend
    /// letter was tapped.
    #[allow(clippy::too_many_arguments)]
    fn draw_row(
        &mut self,
        ui: &mut Ui,
        look: &mut Look,
        session: &CanvasSession,
        l: &LayerInfo,
        at: Rect,
        looks: RowLook,
        modes: &[BlendModeInfo],
        miniatures: &ClosedContents<'_>,
        read: &mut usize,
    ) -> bool {
        let (t, b) = looks.corners;
        let corners = egui::CornerRadius { nw: t as u8, ne: t as u8, sw: b as u8, se: b as u8 };
        ui.painter().rect_filled(at, corners, looks.fill);
        if let Some(q) = looks.quiet {
            q.marker(ui.painter(), at, corners);
        }
        // the colour a plugin labels it with, down its left edge
        if let Some(label) = l.label {
            let edge = Rect::from_min_size(at.min, vec2(LABEL_WIDTH, at.height()));
            let corners = egui::CornerRadius { nw: t as u8, sw: b as u8, ..Default::default() };
            ui.painter().rect_filled(edge, corners, labelled(label));
        }
        let ink = looks
            .quiet
            .map_or_else(|| if looks.chosen || l.picked { Color32::WHITE } else { argb(PANEL_TITLE) }, |q| q.ink);
        let box_fill = looks
            .quiet
            .map_or_else(|| if looks.chosen || l.picked { Color32::WHITE } else { argb(CHECK_FILL) }, |q| q.check);
        if l.kind == LayerType::Group {
            self.group_row(
                ui,
                look,
                session,
                l,
                at.translate(vec2(looks.indent, 0.0)),
                ink,
                box_fill,
                looks.held,
                modes,
                miniatures,
            )
        } else {
            self.layer_row(ui, look, session, l, at, ink, box_fill, looks, modes, read)
        }
    }

    /// One of a model's meshes: its picture, its name, the arrow that opens it (its texture set's
    /// layers under it) and its box (shown or hidden). A click anywhere but the box opens or
    /// closes it.
    #[allow(clippy::too_many_arguments)]
    fn submesh_row(
        &mut self,
        ui: &mut Ui,
        look: &mut Look,
        session: &CanvasSession,
        colours: &mut Colours,
        index: usize,
        appearance_version: Option<ModelSubmeshThumbnailVersion>,
        name: &str,
        open: bool,
        (t, b): (f32, f32),
    ) {
        let (place, response) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_HEIGHT), Sense::click_and_drag());
        // slid left it shows Lock (or Unlock); a little right, it joins the meshes picked
        let reach = SWIPE_BUTTON + 6.0;
        let locked = session.submeshes_locked().get(index).copied().unwrap_or(false);
        let swiped = self.mesh_swiped == Some(index);
        let mut slide = self.mesh_slid.get(&index).copied().unwrap_or(if swiped { -reach } else { 0.0 });
        let pressed = ui.input(|i| i.pointer.press_origin().filter(|_| i.pointer.primary_down()));
        let pressed = pressed.map(|p| panel::in_panel(ui.ctx(), p));
        if let Some(origin) = pressed.filter(|p| self.mesh_press.is_none() && place.contains(*p)) {
            self.mesh_press = Some((index, origin.x, slide));
        }
        let mut let_go = false;
        if let Some((_, origin, start)) = self.mesh_press.filter(|p| p.0 == index) {
            let (down, at) = ui.input(|i| (i.pointer.primary_down(), i.pointer.interact_pos()));
            if let Some(at) = at.filter(|_| down).map(|p| panel::in_panel(ui.ctx(), p)) {
                slide = (start + at.x - origin).clamp(-reach, if swiped { 0.0 } else { PICK_REACH });
            }
            let_go = !down;
        }
        if let_go {
            self.mesh_press = None;
            if slide > PICK_REACH / 2.0 {
                if !session.pick_more_submeshes(index as u32) {
                    self.notice =
                        Some((tr("Those meshes aren't in the same texture set").to_owned(), true, NoticeKind::Problem));
                }
                self.mesh_swiped = None;
            } else {
                self.mesh_swiped = (slide < -reach / 2.0).then_some(index);
            }
            slide = if self.mesh_swiped == Some(index) { -reach } else { 0.0 };
        }
        self.mesh_slid.insert(index, slide);
        if slide < 0.0 {
            let rect = Rect::from_min_max(pos2(place.right() - SWIPE_BUTTON, place.top()), place.max);
            let label = if locked { "Unlock" } else { tr("Lock") };
            ui.painter().rect_filled(rect, 8, argb(SWIPE_FILL));
            text(ui.painter(), rect.center(), Align2::CENTER_CENTER, label, 15.0, Weight::Medium, argb(SWIPE_INK));
            if ui.interact(rect, ui.scope_id().with(("mesh lock", index)), Sense::click()).clicked() {
                session.set_submesh_locked(index as u32, !locked);
                self.notice = Some((
                    if locked { tr("Unlock mesh") } else { tr("Lock mesh") }.to_owned(),
                    false,
                    NoticeKind::Done,
                ));
                self.mesh_swiped = None;
                self.mesh_slid.remove(&index);
            }
        }
        let row = place.translate(vec2(slide, 0.0));
        // slid, it stops at the list's edge
        let clip = ui.clip_rect();
        ui.set_clip_rect(clip.intersect(place));
        let corners = egui::CornerRadius { nw: t as u8, ne: t as u8, sw: b as u8, se: b as u8 };
        let picked = session.active_submeshes().contains(&(index as u32));
        let quiet = layer_mark(false, picked, open).and_then(|m| layer_treatment(ui.ctx(), m));
        ui.painter().rect_filled(
            row,
            corners,
            quiet.map_or_else(|| if open || picked { argb(SUBMESH_OPEN) } else { argb(LAYER_ROW) }, |q| q.fill),
        );
        if let Some(q) = quiet {
            q.marker(ui.painter(), row, corners);
        }
        let (tw, th) = thumb_size(ui.ctx(), false);
        let tile = Rect::from_center_size(pos2(row.left() + 4.0 + tw / 2.0, row.center().y), vec2(tw, th));
        ui.painter().rect_filled(tile, 4, argb(SUBMESH_TILE));
        if self.mesh_pictures.get(&index).is_some_and(|(kept, _)| Some(*kept) != appearance_version) {
            self.mesh_pictures.remove(&index);
        }
        if let Some(revision) = appearance_version
            && !self.mesh_pictures.contains_key(&index)
            && ui.is_rect_visible(tile)
            && self.admit_thumbnail(ui.ctx(), session, ThumbKey::Mesh(index, revision))
        {
            let pose = self.mesh_pose.as_ref();
            if let Some(t) = pose.and_then(|pose| session.desktop_submesh_thumbnail(index as u32, THUMB_SIDE, pose)) {
                let image = egui::ColorImage::from_rgba_premultiplied([t.width as usize, t.height as usize], &t.rgba);
                let texture = ui.ctx().load_texture(format!("mesh {index}"), image, TextureOptions::LINEAR);
                self.mesh_pictures.insert(index, (revision, texture));
            } else {
                self.thumbnail_missing(ThumbKey::Mesh(index, revision));
            }
        }
        if let Some((_, texture)) = self.mesh_pictures.get(&index) {
            fit_picture(ui, texture, tile.shrink(4.0));
        }
        let ink = quiet.map_or_else(|| argb(PANEL_TITLE), |q| q.ink);
        let visibility = Rect::from_min_size(pos2(row.right() - 8.0 - 44.0, row.center().y - 23.5), vec2(44.0, 47.0));
        let arrow = Rect::from_min_size(pos2(visibility.left() - 44.0 + 8.0, row.center().y - 25.5), vec2(44.0, 51.0));
        let left = tile.right() + name_gap(ui.ctx());
        let g = galley(ui, name, 17.0, Weight::Regular, ink, arrow.left() - 6.0 - left);
        crate::look::draw_layout(ui.painter(), pos2(left, row.center().y - g.size().y / 2.0), g, ink);
        look.icon(ui, if open { &icons::CHEVRON_DOWN } else { &icons::CHEVRON_RIGHT }, arrow.center(), 16.0, ink);
        if locked {
            look.icon(ui, &icons::PAGE_LOCKED, pos2(arrow.left() - 4.0, row.center().y), 16.0, ink);
        }
        let hidden = session.submeshes_hidden().get(index).copied().unwrap_or(false);
        check_box(ui, look, visibility.center(), !hidden, quiet.map_or_else(|| argb(CHECK_FILL), |q| q.check));
        if ui.interact(visibility, ui.scope_id().with(("mesh box", index)), Sense::click()).clicked() {
            session.set_submesh_hidden(index as u32, !hidden);
            self.notice = Some((
                if hidden { tr("Show Submesh") } else { tr("Hide Submesh") }.to_owned(),
                false,
                NoticeKind::Done,
            ));
        } else if response.clicked() {
            self.open_mesh(session, colours, index);
        }
        ui.set_clip_rect(clip);
    }

    /// Layer `id`'s content in `channel` replaced by a picture chosen now.
    fn replace_map(&mut self, session: &CanvasSession, colours: &mut Colours, part: u32, id: u64, channel: u32) {
        let Some(path) = crate::files::dialog().set_title(tr("Replace Material Map Content")).pick_file() else {
            return;
        };
        let Ok(picture) = menrva_core::open_upright(&path) else {
            self.notice = Some((tr("This picture can't be opened.").to_owned(), true, NoticeKind::Problem));
            return;
        };
        let rgba = picture.to_rgba8();
        let image = ThumbnailImage { width: rgba.width(), height: rgba.height(), rgba: rgba.into_raw() };
        if session.texture_set() == part && session.replace_material_map(id, channel, image) {
            self.notice = Some((tr("Replace Material Map Content").to_owned(), false, NoticeKind::Done));
            self.channel_pictures.retain(|(_, l), _| *l != id);
            self.follow_channel(session, colours);
        }
    }

    /// The exact mesh picked on the model is the one open here. The core can have
    /// switched texture set *and* material channel through viewport selection, or
    /// restored a saved mesh on opening, without the panel's choose-channel route.
    pub fn follow_picked_mesh(&mut self, session: &CanvasSession, colours: &mut Colours) {
        self.open_mesh = session.active_submeshes().first().map(|&i| i as usize);
        let part = session.texture_set();
        if self.tray_for.is_some_and(|(owner, _)| owner != part) {
            self.tray_for = None;
            self.channel_pictures.clear();
        }
        self.follow_channel(session, colours);
    }

    #[cfg(test)]
    pub(crate) fn model_focus(&self) -> Option<usize> {
        self.open_mesh
    }

    /// Opens mesh `index` (its texture set's layers under it, that set painted on), or closes it.
    fn open_mesh(&mut self, session: &CanvasSession, colours: &mut Colours, index: usize) {
        if self.open_mesh == Some(index) {
            self.open_mesh = None;
            return;
        }
        let set = session.model_info().and_then(|m| m.submeshes.get(index).map(|s| s.texture_set));
        let Some(set) = set else { return };
        self.open_mesh = Some(index);
        if set != session.texture_set() {
            // a texture set is opened on its colour, no tile chosen
            self.choose_channel(session, colours, 0);
            self.tray_for = None;
            session.choose_texture_set(set);
        }
        session.pick_submesh(index as u32);
    }

    /// Paints on `channel` of the texture set from now on (its layers stay the layers), with that
    /// channel's own colour.
    fn choose_channel(&mut self, session: &CanvasSession, colours: &mut Colours, channel: u32) {
        if channel == session.model_channel() || channel > 2 {
            return;
        }
        session.set_model_channel(channel);
        self.follow_channel(session, colours);
    }

    /// The channel painted on as the session has it now (a tile chosen, or its choice undone or
    /// redone), shown with its own colour: roughness and metalness start black.
    pub fn follow_channel(&mut self, session: &CanvasSession, colours: &mut Colours) {
        let now = session.model_channel();
        if now == self.channel {
            return;
        }
        if let Some(slot) = self.channel_colours.get_mut(self.channel as usize) {
            *slot = Some(colours.hsv);
        }
        self.channel = now;
        let kept = self.channel_colours.get(now as usize).copied().flatten();
        if let Some(hsv) = kept.or((now != 0).then_some([0.0, 0.0, 0.0])) {
            colours.hsv = hsv;
            colours.send(session);
        }
    }

    /// Shows layer `id`'s channels under it (or hides them), pictured afresh.
    fn toggle_tray(&mut self, part: u32, id: u64) {
        let owner = (part, id);
        self.tray_for = if self.tray_for == Some(owner) { None } else { Some(owner) };
        self.channel_pictures.retain(|(_, l), _| *l != id);
    }

    /// A model's layer's channels in `tray`: Color, Roughness and Metallic, each its picture of
    /// the layer; the one painted on (of the current layer) blue. A click paints on it.
    fn channel_tray(&mut self, ui: &Ui, session: &CanvasSession, colours: &mut Colours, l: &LayerInfo, tray: Rect) {
        // A mesh row earlier in the same pass may already have switched the actual
        // texture owner; a tray from the old row inventory must not act on that part.
        let part = session.texture_set();
        if self.tray_for != Some((part, l.id)) {
            return;
        }
        let skin = crate::studio_skin::current(ui.ctx()).filter(|s| s.quiet_layers);
        ui.painter().rect_filled(tray, 0, skin.map_or_else(|| argb(TRAY_FILL), |s| s.group));
        let inner = tray.shrink(4.0);
        let w = (inner.width() - 12.0) / 3.0;
        let painted = session.model_channel();
        let tile_chosen = session.channel_tile_chosen();
        let sources = self
            .thumb_frame
            .channel_sources
            .filter(|(owner, id, _)| (*owner, *id) == (part, l.id))
            .map(|(_, _, sources)| sources);
        if sources.is_none() {
            // The tray may have opened after this frame's snapshot, or the actual
            // owner was busy. Keep an old picture as such, without asking for new work.
            ui.ctx().request_repaint_after(THUMB_RETRY);
        }
        for (c, label) in CHANNELS.iter().enumerate() {
            let c = c as u32;
            let tile =
                Rect::from_min_size(pos2(inner.left() + (w + 6.0) * c as f32, inner.top()), vec2(w, inner.height()));
            let chosen = l.current && tile_chosen && painted == c;
            let quiet = chosen.then(|| layer_treatment(ui.ctx(), LayerMark::Current)).flatten();
            ui.painter().rect_filled(
                tile,
                6,
                quiet.map_or_else(
                    || if chosen { argb(pc::ACCENT) } else { skin.map_or_else(|| argb(TILE_FILL), |s| s.panel) },
                    |q| q.fill,
                ),
            );
            if let Some(q) = quiet {
                q.marker(ui.painter(), tile, 6u8.into());
            }
            let picture = Rect::from_min_size(tile.min + vec2(6.0, 6.0), vec2(w - 12.0, 102.0));
            ui.painter().rect_filled(picture, 3, argb(THUMB_BACKGROUND));
            if let Some(source) = sources.and_then(|s| s.get(c as usize).copied()) {
                use ModelChannelThumbnailSource as Source;
                let stale = match source {
                    Source::Missing => {
                        self.channel_pictures.remove(&(c, l.id));
                        false
                    }
                    Source::Pending(_) => true,
                    Source::Rendered(version) => {
                        self.channel_pictures.get(&(c, l.id)).is_none_or(|(at, _)| *at != version)
                    }
                };
                let key = ThumbKey::Channel(c, l.id, source);
                if stale && ui.is_rect_visible(picture) && self.admit_thumbnail(ui.ctx(), session, key) {
                    if let Some((version, t)) =
                        session.desktop_channel_layer_thumbnail(part, c, l.id, THUMB_SIDE, source)
                    {
                        // The core returned the actual rendered owner, never the pending
                        // observation or an assumed version of another channel.
                        if session.texture_set() != part {
                            return;
                        }
                        let image =
                            egui::ColorImage::from_rgba_premultiplied([t.width as usize, t.height as usize], &t.rgba);
                        let texture =
                            ui.ctx().load_texture(format!("channel {c} {}", l.id), image, TextureOptions::LINEAR);
                        self.channel_pictures.insert((c, l.id), (version, texture));
                        // A later layout pass in this same presented frame sees
                        // the actual receipt, not the now-resolved Pending observation.
                        if let Some((owner, row, sources)) = self.thumb_frame.channel_sources.as_mut()
                            && (*owner, *row) == (part, l.id)
                            && let Some(slot) = sources.get_mut(c as usize)
                        {
                            *slot = Source::Rendered(version);
                        }
                    } else {
                        self.thumbnail_missing(key);
                        // Unlike a genuinely absent channel, a failed/deferred read still
                        // has an owner to retry; do not mark its old image as new.
                        ui.ctx().request_repaint_after(THUMB_MISSING_COOLDOWN);
                    }
                }
            }
            if let Some((_, texture)) = self.channel_pictures.get(&(c, l.id)) {
                fit_picture(ui, texture, picture);
            }
            let ink = quiet.map_or_else(
                || if chosen { Color32::WHITE } else { skin.map_or_else(|| argb(PANEL_TITLE), |s| s.text) },
                |q| q.ink,
            );
            text(
                ui.painter(),
                pos2(picture.left() + 2.0, picture.bottom() + 9.0),
                Align2::LEFT_TOP,
                label,
                15.0,
                Weight::Regular,
                ink,
            );
            let pressed = ui.interact(tile, ui.scope_id().with(("channel tile", part, c, l.id)), Sense::click());
            if pressed.clicked() && session.texture_set() == part {
                if !l.current {
                    session.select_layer(l.id);
                }
                session.choose_channel_tile(c);
                self.follow_channel(session, colours);
            }
            // the other button: a picture replaces what the channel holds
            if pressed.secondary_clicked() && session.texture_set() == part {
                self.replace_map(session, colours, part, l.id, c);
            }
        }
    }

    /// The buttons a row slid left shows behind it: Lock (or Unlock), Duplicate (not for a mask)
    /// and Delete (Clear for the only layer).
    /// The buttons under a row slid `slide` (points, left negative): only where it has slid off
    /// them, revealed from the right (they showed whole through its clear row, Delete first, as
    /// soon as it moved).
    fn swipe_buttons(&mut self, ui: &Ui, session: &CanvasSession, l: &LayerInfo, row: Rect, slide: f32, alone: bool) {
        use menrva_core::message;

        let shown = Rect::from_min_max(pos2(row.right() + slide.min(0.0), row.top()), row.max);
        let painter = ui.painter().with_clip_rect(shown.intersect(ui.clip_rect()));
        let mut buttons = vec![(
            if l.locked { menrva_core::message!("Unlock") } else { menrva_core::message!("Lock") },
            SWIPE_FILL,
            SWIPE_INK,
        )];
        if l.kind != LayerType::Mask {
            buttons.push((message!("Duplicate"), SWIPE_FILL, SWIPE_INK));
        }
        // The last ordinary paint source stays; masks and other data-backed layers are deletable.
        let alone = last_clearable_paint(l, alone);
        buttons.push((if alone { message!("Clear") } else { message!("Delete") }, SWIPE_DELETE, 0xFFFFFFFF));
        let mut right = row.right();
        for (label, fill, ink) in buttons.into_iter().rev() {
            let rect = Rect::from_min_max(pos2(right - SWIPE_BUTTON, row.top()), pos2(right, row.bottom()));
            right -= SWIPE_BUTTON + SWIPE_GAP;
            painter.rect_filled(rect, 8, argb(fill));
            let room = SWIPE_BUTTON - 8.0;
            crate::look::text_in(
                &painter,
                rect.center(),
                Align2::CENTER_CENTER,
                tr(label),
                15.0,
                Weight::Medium,
                argb(ink),
                room,
            );
            let seen = rect.intersect(shown);
            if seen.is_positive()
                && ui.interact(seen, ui.scope_id().with(("swipe", l.id, label)), Sense::click()).clicked()
            {
                match label {
                    "Lock" | "Unlock" => {
                        let said = session.lock_said(l.id, !l.locked);
                        if session.set_layer_locked(l.id, !l.locked) {
                            self.notice = Some((said, false, NoticeKind::Done));
                        }
                    }
                    "Duplicate" => _ = session.duplicate_layer(l.id),
                    "Clear" if l.locked => {
                        self.locked.tell(tr("Locked layer selection"), tr(LOCKED_DELETE), Some(&icons::PAGE_LOCKED))
                    }
                    "Clear" => {
                        clear_row(session, l.id);
                    }
                    // as measured, a locked one is told about, not deleted
                    _ if l.locked || session.layer_destructive_locked(l.id) => {
                        self.locked.tell(tr("Locked layer selection"), tr(LOCKED_DELETE), Some(&icons::PAGE_LOCKED))
                    }
                    _ if shared_by_meshes(session) => {
                        self.shared_going = Some(l.id);
                        let on_all = menrva_core::trf(
                            "\u{201c}{0}\u{201d} is on every mesh of this texture set.",
                            &[("0", &l.name)],
                        );
                        self.deleting_shared.open(
                            tr("Delete shared layer?"),
                            &on_all,
                            tr("Delete"),
                            Some(&icons::TRASH),
                        );
                    }
                    _ => {
                        if !session.delete_layer(l.id) && session.layer_destructive_locked(l.id) {
                            self.locked.tell(
                                tr("Locked layer selection"),
                                tr(LOCKED_DELETE),
                                Some(&icons::PAGE_LOCKED),
                            );
                        }
                    }
                }
                self.swiped = None;
            }
        }
    }

    /// Two fingers put on two rows and pinched together to [`PINCH_MERGE`] of how far apart they
    /// were: as a finger lets go, those layers and every one between merge (as on the tablet).
    fn follow_pinch(&mut self, ctx: &egui::Context, session: &CanvasSession, rows: &HashMap<u64, Rect>) {
        let touches: Vec<(egui::TouchId, egui::TouchPhase, Pos2)> = ctx.input(|i| {
            i.events
                .iter()
                .filter_map(|e| match e {
                    egui::Event::Touch { id, phase, pos, .. } => Some((*id, *phase, *pos)),
                    _ => None,
                })
                .collect()
        });
        for (id, phase, pos) in touches {
            match phase {
                egui::TouchPhase::Start | egui::TouchPhase::Move => {
                    self.touches.insert(id.0, pos);
                }
                egui::TouchPhase::End | egui::TouchPhase::Cancel => {
                    self.touches.remove(&id.0);
                    if let Some(p) = self.pinch.take()
                        && p.pinched
                        && phase == egui::TouchPhase::End
                    {
                        session.merge_between(p.upper, p.lower);
                    }
                }
            }
        }
        let mut fingers: Vec<(u64, Pos2)> = self.touches.iter().map(|(id, p)| (*id, *p)).collect();
        fingers.sort_by(|a, b| a.1.y.total_cmp(&b.1.y));
        let [(top_id, top), (bottom_id, bottom)] = fingers[..] else {
            // let go: two fingers that tapped a row, still and quick, ask for its Layer Opacity
            if let Some(t) = self.twin.take()
                && !t.done
                && !t.moved
                && t.since.elapsed().as_secs_f32() <= TWIN_TAP_S
            {
                session.select_layer(t.id);
                self.layer_opacity = true;
            }
            return;
        };
        let row_at = |p: Pos2| rows.iter().find(|(_, r)| r.contains(p)).map(|(id, _)| *id);
        let middle = pos2((top.x + bottom.x) / 2.0, (top.y + bottom.y) / 2.0);
        if self.pinch.is_none() {
            match &mut self.twin {
                None => {
                    // both on one paint layer's row
                    if let (Some(a), Some(b)) = (row_at(top), row_at(bottom))
                        && a == b
                        && session.layers().iter().any(|l| l.id == a && l.kind == LayerType::Paint)
                    {
                        self.twin =
                            Some(Twin { id: a, since: Instant::now(), from: middle, moved: false, done: false });
                        // not a one-finger press on it any more
                        self.press = None;
                    }
                }
                Some(t) => {
                    let d = middle - t.from;
                    if d.length() > TWIN_SLOP {
                        t.moved = true;
                    }
                    if !t.done && d.x > TWIN_SWIPE && d.x > 2.0 * d.y.abs() {
                        // swiped right: its Alpha Lock on or off
                        t.done = true;
                        if let Some(l) = session.layers().into_iter().find(|l| l.id == t.id) {
                            session.set_layer_alpha_lock(l.id, !l.alpha_lock);
                        }
                    } else if !t.done && !t.moved && t.since.elapsed().as_secs_f32() >= TWIN_HOLD_S {
                        // held: its contents selected
                        t.done = true;
                        session.select_layer_contents(t.id);
                    }
                    if !t.done {
                        ctx.request_repaint_after(std::time::Duration::from_millis(50));
                    }
                }
            }
            if self.twin.is_some() {
                return;
            }
        }
        match &mut self.pinch {
            None => {
                if let (Some(upper), Some(lower)) = (row_at(top), row_at(bottom))
                    && upper != lower
                {
                    self.pinch = Some(Pinch {
                        upper,
                        lower,
                        fingers: (top_id, bottom_id),
                        starts: (top.y, bottom.y),
                        by: (0.0, 0.0),
                        pinched: false,
                    });
                }
            }
            Some(p) => {
                let at = |id: u64, start: f32| self.touches.get(&id).map_or(start, |q| q.y);
                let (upper, lower) = (at(p.fingers.0, p.starts.0), at(p.fingers.1, p.starts.1));
                p.by = (upper - p.starts.0, lower - p.starts.1);
                if (lower - upper).abs() <= (p.starts.1 - p.starts.0) * PINCH_MERGE {
                    p.pinched = true;
                }
                ctx.request_repaint();
            }
        }
    }

    /// The rows not being slid go back, or open to their buttons, as they were left.
    fn settle_slides(&mut self, ctx: &egui::Context, shown: &[&LayerInfo]) {
        let dt = ctx.input(|i| i.stable_dt).min(0.05);
        for l in shown {
            if self.press.is_some_and(|p| p.id == l.id && p.way == Way::Swipe) {
                continue;
            }
            let to = if self.swiped == Some(l.id) { -swipe_reach(l) } else { 0.0 };
            let Some(v) = self.slid.get_mut(&l.id) else {
                if to != 0.0 {
                    self.slid.insert(l.id, 0.0);
                    ctx.request_repaint();
                }
                continue;
            };
            *v += (to - *v) * (dt * 14.0).min(1.0);
            if (to - *v).abs() < 0.5 {
                *v = to;
            } else {
                ctx.request_repaint();
            }
            if *v == 0.0 {
                self.slid.remove(&l.id);
            }
        }
    }

    /// No rows are dragged now.
    fn end_drag(&mut self) {
        self.dragged_rows.clear();
        self.drag_starts.clear();
        self.dragging = None;
        self.drag_now = None;
    }

    /// How far row `id` stands aside for the rows being dragged: between where they were and where
    /// they land it takes the room they left, so the gap shows where they will land (the core's).
    fn making_way(&self, id: u64) -> f32 {
        let Some(now) = self.drag_now.as_ref().filter(|_| self.press.is_some()) else { return 0.0 };
        now.aside.iter().find(|a| a.id == id).map_or(0.0, |a| a.by)
    }

    /// A drop may target only this frame's actual visible Layers owner, not
    /// a cached panel rectangle behind another popover or dialog.
    pub(crate) fn owns_drop_at(&self, ctx: &egui::Context, at: Pos2) -> bool {
        self.last_frame == ctx.cumulative_frame_nr()
            && self.box_on_window.is_some_and(|rect| rect.contains(at))
            && self.drop_layer.is_some_and(|layer| ctx.layer_id_at(at) == Some(layer))
    }

    /// Where layers let go at window point `at` land by the panel's rows (`layer`: the one of
    /// them held, back among its own rows): none off the panel, or with it closed.
    pub fn drop_at(&self, session: &CanvasSession, layer: Option<u64>, at: Pos2) -> Option<RowDrop> {
        if !self.box_on_window.is_some_and(|b| b.contains(at)) {
            return None;
        }
        Some(session.row_drop(layer, shown_rows(&self.rows_on_window), at.y, None))
    }

    /// Layer `id`'s thumbnail as the panel shows it, if it has been read, and its row on the window.
    pub fn row_look(&self, id: u64) -> (Option<TextureHandle>, Option<Rect>) {
        (self.thumbnails.get(&id).map(|(_, t)| t.clone()), self.rows_on_window.get(&id).copied())
    }

    /// The panel closed: no rows to drop on.
    pub fn closed(&mut self, session: &CanvasSession) {
        // a name still being typed is the layer's: its field goes before it can say it let go
        if let Some((id, name, true)) = self.renaming.take() {
            session.rename_layer(id, name);
        }
        if let Some(blend) = self.blend.as_mut().filter(|b| b.moving()) {
            blend.motion = BlendMotion::Resting;
            session.finish_layer_blend();
        }
        self.box_on_window = None;
        self.drop_layer = None;
        self.rows_on_window.clear();
    }

    /// Follows the press on a row: moved sideways it slides the row (let go past half its buttons,
    /// it stays open; slid right past half the way, it picks the layer). A vertical drag scrolls
    /// an overflowing list. Holding the row first lets the drag reorder it.
    fn follow_press(
        &mut self,
        ctx: &egui::Context,
        session: &CanvasSession,
        layers: &[LayerInfo],
        rows: &HashMap<u64, Rect>,
        panel_box: Rect,
    ) {
        let Some(mut p) = self.press else { return };
        let contact = p.contact.as_mut().map(|contact| contact.sample(ctx));
        let (at, down) = ctx.input(|i| (i.pointer.interact_pos(), i.pointer.primary_down()));
        let d = at.map_or(p.origin, |at| panel::in_panel(ctx, at)) - p.origin;
        let l = layers.iter().find(|l| l.id == p.id);
        let reach = l.map_or(0.0, swipe_reach);
        let open = self.swiped == Some(p.id);
        if down {
            match p.way {
                Way::Undecided => {
                    let sideways = d.x.abs() > d.y.abs();
                    if d.length() > SLOP && (sideways || self.list_can_scroll || !p.mouse) {
                        p.way = if sideways { Way::Swipe } else { Way::Scroll };
                        if !sideways && self.list_can_scroll {
                            self.list_drag = Some(RowDrag::Move(-d.y));
                            ctx.request_repaint();
                        }
                    } else if p.since.elapsed() >= HOLD || d.length() > SLOP {
                        // a mask stays with its layer
                        if l.is_some_and(|l| l.kind != LayerType::Mask) {
                            p.way = Way::Reorder;
                            self.swiped = None;
                            self.dragged_rows = session.moving_with(p.id);
                            if !self.dragged_rows.contains(&p.id) {
                                self.dragged_rows.push(p.id);
                            }
                            self.drag_starts =
                                self.dragged_rows.iter().filter_map(|id| Some((*id, *rows.get(id)?))).collect();
                            self.dragging = Some(session.drag_rows(Some(p.id)));
                        } else {
                            p.way = Way::Ignored;
                        }
                    } else {
                        ctx.request_repaint_after(HOLD.saturating_sub(p.since.elapsed()));
                    }
                }
                Way::Swipe => {
                    // closed, it goes right as far as picking takes
                    let most = if open { 0.0 } else { PICK_REACH };
                    self.slid.insert(p.id, (p.start + d.x).clamp(-reach, most));
                    ctx.request_repaint();
                }
                Way::Reorder => {
                    // out past the panel's side, the row (with what goes with it) is lifted out,
                    // held by the pointer from then on wherever it goes
                    let outside = |x: f32| x < panel_box.left() - LIFT_REACH || x > panel_box.right() + LIFT_REACH;
                    let x = at.map_or(p.origin.x, |at| panel::in_panel(ctx, at).x);
                    let owner_outside = matches!(contact, Some(crate::held_layers::PointerFrame::Holding { at: Some(owned), .. })
                        if outside(panel::in_panel(ctx, owned).x));
                    if outside(x) || owner_outside {
                        // An unrelated synthetic pointer cannot lift a row.
                        if owner_outside {
                            self.lifted = p.contact.map(|contact| (p.id, contact));
                        }
                        self.press = None;
                        self.end_drag();
                        return;
                    }
                    // its middle under the pointer, wherever the list lays it
                    let middle = self.drag_starts.get(&p.id).map(|r| r.center().y + d.y);
                    // held near an end of the list it scrolls, faster the nearer
                    if let (Some(list), Some(y)) = (self.list, middle) {
                        let towards = if y < list.top() + DRAG_EDGE {
                            (y - list.top() - DRAG_EDGE) / DRAG_EDGE
                        } else if y > list.bottom() - DRAG_EDGE {
                            (y - list.bottom() + DRAG_EDGE) / DRAG_EDGE
                        } else {
                            0.0
                        };
                        self.scroll_by = towards.clamp(-1.0, 1.0) * DRAG_SCROLL * ctx.input(|i| i.stable_dt);
                    }
                    // where it lands if let go now: the gap opens there, or a row held over is outlined
                    if let (Some(drag), Some(y)) = (&self.dragging, middle) {
                        let now = drag.moved(shown_rows(rows), ROW_GAP, y, ctx.input(|i| i.time));
                        self.drag_now = Some(now);
                    }
                    ctx.request_repaint();
                }
                Way::Scroll if self.list_can_scroll => {
                    let delta = panel::in_panel_by(ctx, ctx.input(|i| i.pointer.delta())).y;
                    self.list_drag = Some(RowDrag::Move(-delta));
                    ctx.request_repaint();
                }
                Way::Scroll | Way::Ignored => {}
            }
            self.press = Some(p);
            return;
        }
        self.press = None;
        let dragging = self.dragging.take();
        let middle = self.drag_starts.get(&p.id).map(|r| r.center().y + d.y);
        self.end_drag();
        match p.way {
            Way::Swipe => {
                let slide = self.slid.get(&p.id).copied().unwrap_or(0.0);
                if slide > PICK_REACH / 2.0 {
                    session.pick_layer(p.id);
                } else {
                    let opened = menrva_core::layer_row_opens(slide - p.start, open);
                    if opened != open {
                        self.swiped = opened.then_some(p.id);
                    }
                }
            }
            Way::Reorder => {
                // dropped where its middle came to rest, placed as the core places it
                let (Some(drag), Some(y)) = (dragging, middle) else { return };
                let place = drag.moved(shown_rows(rows), ROW_GAP, y, ctx.input(|i| i.time)).place;
                session.drop_row(p.id, place);
            }
            Way::Scroll => {
                let velocity = panel::in_panel_by(ctx, ctx.input(|i| i.pointer.velocity())).y;
                self.list_drag = Some(RowDrag::Release(-velocity));
                ctx.request_repaint();
            }
            Way::Undecided | Way::Ignored => {}
        }
    }

    /// A row's visibility box at `rect`: tapped, the layer shows or hides (or, with a layer shown
    /// alone, every layer shows again); held, it shows alone (or, alone already, every layer shows
    /// again), a notice saying which.
    fn visibility_touch(&mut self, ui: &Ui, session: &CanvasSession, l: &LayerInfo, rect: Rect) {
        let response = ui.interact(rect, ui.scope_id().with(("visible", l.id)), Sense::click_and_drag());
        if response.is_pointer_button_down_on() {
            let (id, since, done) = self.box_press.get_or_insert((l.id, Instant::now(), false));
            if *id == l.id && !*done {
                let held = since.elapsed();
                if held >= HOLD {
                    *done = true;
                    if let Some(said) = session.hold_visibility(l.id) {
                        self.notice = Some((said, false, NoticeKind::Done));
                    }
                } else {
                    ui.ctx().request_repaint_after(HOLD - held);
                }
            }
        }
        let held = self.box_press.is_some_and(|(id, _, done)| id == l.id && done);
        // as measured, the notice band says so
        if response.clicked()
            && !held
            && let Some(said) = session.tap_visibility(l.id)
        {
            self.notice = Some((said, false, NoticeKind::Done));
        }
        if !response.is_pointer_button_down_on() && self.box_press.is_some_and(|(id, _, _)| id == l.id) {
            self.box_press = None;
        }
    }

    /// The current layer's options, left of the panel and centred on its row (kept below the top
    /// bar): what doesn't apply to it is left out; lock, duplicate and delete are on the row's
    /// swipe.
    #[allow(clippy::too_many_arguments)]
    fn layer_options(
        &mut self,
        ctx: &egui::Context,
        look: &mut Look,
        session: &CanvasSession,
        l: &LayerInfo,
        panel: Rect,
        row_y: f32,
        backdrops: &mut Vec<f32>,
    ) {
        let rows: Vec<LayerOptionRow> = session.layer_options(l.id);
        // a plugin's actions for the layer, after the app's own
        let actions = std::mem::take(&mut self.plugin_actions);
        let count = rows.len() + actions.len();
        // as measured, an empty one (a locked group's or mask's) is a pill 64 tall
        let height = (7.0 * 2.0 + menu::OPTION_HEIGHT * count as f32).max(64.0);
        let screen = panel::screen(ctx);
        let lowest = (screen.bottom() - height).max(screen.top() + OPTIONS_TOP);
        let top = (row_y - height / 2.0).clamp(screen.top() + OPTIONS_TOP, lowest);
        let rect = Rect::from_min_size(pos2(panel.left() + OPTIONS_LEFT, top), vec2(OPTIONS_WIDTH, height));
        let mut chosen = None;
        let mut action = None;
        self.options_menu.show(
            ctx,
            "layer options",
            rect,
            pos2(rect.right(), rect.center().y),
            // empty, as measured, the frost alone, untinted
            menu::Glass {
                corner: OPTIONS_CORNER,
                fill: if count == 0 { Themed(0, 0) } else { menu::FROSTED.fill },
                ..menu::FROSTED
            },
            backdrops,
            |ui| {
                let places: Vec<_> = menu::option_rows(rect.left(), rect.top() + 7.0, rect.width(), count).collect();
                for (&row, r) in places.iter().zip(&rows) {
                    if menu::option(ui, look, row, &r.label, r.switch_on.unwrap_or(false), r.enabled, false) {
                        chosen = Some(r.option);
                    }
                }
                for (&row, a) in places.iter().skip(rows.len()).zip(&actions) {
                    if menu::option(ui, look, row, &a.label, false, true, false) {
                        action = Some(a.key.clone());
                    }
                }
            },
        );
        if let Some(key) = action {
            self.options_menu.close();
            self.run_action = Some(key);
            return;
        }
        // every row closes the menu, a switch's too (it shows ticked next time)
        let Some(does) = chosen else { return };
        self.options_menu.close();
        match does {
            LayerOption::Rename => self.renaming = Some((l.id, l.name.clone(), false)),
            LayerOption::Ungroup => _ = session.ungroup(l.id),
            LayerOption::Flatten => {
                if session.flatten_group(l.id).is_none() && session.layer_destructive_locked(l.id) {
                    self.notice = Some((
                        tr("Unlock the locked layers in this group before flattening.").to_owned(),
                        true,
                        NoticeKind::Problem,
                    ));
                }
            }
            LayerOption::Select => _ = session.select_layer_contents(l.id),
            LayerOption::Copy => {
                if let Some(copied) = session.copy_layer_contents(l.id) {
                    self.copied = Some(copied);
                    if let Some(notice) = session.raster_clipboard_notice(Some(l.id), false, false) {
                        self.notice = Some((notice, false, NoticeKind::Problem));
                    }
                }
            }
            LayerOption::Fill => _ = session.fill_layer(l.id),
            LayerOption::Clear => {
                clear_row(session, l.id);
            }
            LayerOption::Invert => _ = session.invert_layer(l.id),
            LayerOption::AlphaLock => _ = session.set_layer_alpha_lock(l.id, !l.alpha_lock),
            LayerOption::Mask => _ = session.add_mask(l.id),
            LayerOption::ClippingMask => _ = session.set_layer_clipped(l.id, !l.clipped),
            LayerOption::DrawingAssist => _ = session.set_guide_assisted(!l.assisted),
            LayerOption::Reference => _ = session.set_layer_reference(l.id, !l.reference),
            LayerOption::EditText => self.edit_text = Some(l.id),
            LayerOption::FilterSettings => {
                self.filter_settings = session.capture_filter_layer_settings(Some(l.id), true);
            }
            LayerOption::Rasterize => {
                session.rasterize_layer(l.id);
                self.notice = Some((
                    if l.text { tr("Text rasterized") } else { tr("Layer rasterized") }.into(),
                    true,
                    NoticeKind::Done,
                ));
            }
            // a plugin's layer: its strokes recoloured, or given the paint brush, as strokes
            LayerOption::Recolour | LayerOption::ApplyBrush => {
                let colour = does == LayerOption::Recolour;
                session.select_layer(l.id);
                session.restyle_plugin_items(colour, !colour, !colour, !colour);
            }
            LayerOption::MergeDown => _ = session.merge_down(l.id),
            LayerOption::CombineDown => _ = session.combine_down(l.id),
            LayerOption::MergeMask => _ = session.merge_mask(l.id),
        }
    }

    /// The blend editor under a layer's row: its opacity, read and slid, then its blend modes, the
    /// layer's in the middle; scrolled, the mode settling in the middle becomes the layer's, and a
    /// tap on one scrolls it there.
    fn blend_editor(
        &mut self,
        ui: &mut Ui,
        look: &mut Look,
        session: &CanvasSession,
        l: &LayerInfo,
        rect: Rect,
        modes: &[BlendModeInfo],
    ) {
        let ink = argb(PANEL_TITLE);
        let left = rect.left() + 13.0;
        let right = rect.right() - 13.0;
        let y = rect.top() + 22.0 + 23.0 / 2.0;
        text(ui.painter(), pos2(left, y), Align2::LEFT_CENTER, tr("Opacity"), 17.0, Weight::Regular, ink);
        let reading =
            if l.opacity >= 0.995 { "Max".to_owned() } else { format!("{}%", (l.opacity * 100.0).round() as i32) };
        text(ui.painter(), pos2(right, y), Align2::RIGHT_CENTER, &reading, 17.0, Weight::Regular, ink);
        // a thin blue slider with a white knob, set by dragging anywhere along it
        let slider = Rect::from_min_max(
            pos2(left, rect.top() + 22.0 + 23.0 + 2.0),
            pos2(right, rect.top() + 22.0 + 23.0 + 18.0),
        );
        let response = ui.interact(slider, ui.scope_id().with(("opacity", l.id)), Sense::click_and_drag());
        let held = response.is_pointer_button_down_on();
        if let Some(p) = response.interact_pointer_pos().filter(|_| held || response.clicked()) {
            if let Some(blend) = self.blend.as_mut().filter(|b| b.id == l.id && b.moving()) {
                blend.motion = BlendMotion::Resting;
                session.finish_layer_blend();
            }
            let v = ((p.x - slider.left()) / slider.width()).clamp(0.0, 1.0);
            session.set_layer_opacity(l.id, v, !held);
        } else if response.drag_stopped() {
            session.set_layer_opacity(l.id, l.opacity, true);
        }
        let (cy, h) = (slider.center().y, 3.0);
        let track = Rect::from_min_max(pos2(slider.left(), cy - h / 2.0), pos2(slider.right(), cy + h / 2.0));
        ui.painter().rect_filled(track, h / 2.0, argb(SLIDER_REST));
        ui.painter().rect_filled(
            Rect::from_min_size(track.min, vec2(track.width() * l.opacity, h)),
            h / 2.0,
            layer_treatment(ui.ctx(), LayerMark::Current).map_or_else(|| argb(pc::ACCENT), |q| q.ink),
        );
        let knob = vec2(26.0, 15.0);
        let x = crate::panel::within(
            slider.left() + slider.width() * l.opacity,
            slider.left() + knob.x / 2.0,
            slider.right() - knob.x / 2.0,
        );
        ui.painter().rect_filled(Rect::from_center_size(pos2(x, cy), knob), knob.y / 2.0, Color32::WHITE);

        // the modes: a picker scrolled to put one in the middle
        let list =
            Rect::from_min_size(pos2(rect.left(), slider.bottom() + 2.0 + 11.0), vec2(rect.width(), BLEND_LIST_HEIGHT));
        ui.painter().rect_filled(list, 12, argb(LAYER_ROW));
        let Some(b) = self.blend.as_mut().filter(|b| b.id == l.id) else {
            // closing: as it was
            let at = modes.iter().position(|m| m.id == l.blend).unwrap_or(0) as f32 * BLEND_ROW;
            blend_rows(ui, look, list, modes, at);
            return;
        };
        let rows = modes.len() as u32;
        let was_moving = b.moving();
        let pad = (BLEND_LIST_HEIGHT - BLEND_ROW) / 2.0;
        let response = ui.interact(list, ui.scope_id().with(("modes", l.id)), Sense::click_and_drag());
        let now = ui.input(|i| i.time);
        let wheel = if response.hovered() {
            // The picker owns the wheel here, inside the scrollable Layers panel.
            ui.input_mut(|i| std::mem::take(&mut i.smooth_scroll_delta.y))
        } else {
            0.0
        };

        if matches!(b.motion, BlendMotion::Tapped { .. }) {
            // a tapped mode on its way to the band: touches and the wheel do nothing meanwhile
        } else if response.is_pointer_button_down_on() {
            // it follows the finger from where it was pressed
            let origin = ui.input(|i| i.pointer.press_origin());
            let (start, caught, mut y) = match b.motion {
                BlendMotion::Held { start, caught, y } => (start, caught, y),
                _ => (b.pull(rows), b.moving(), origin.map_or(list.center().y, |o| o.y)),
            };
            if let Some((o, p)) = origin.zip(response.interact_pointer_pos()) {
                b.pull_to(start + o.y - p.y, rows);
                y = p.y;
            }
            b.motion = BlendMotion::Held { start, caught, y };
        } else if wheel != 0.0 {
            b.pull_to(b.pull(rows) - wheel, rows);
            b.motion = BlendMotion::Wheel { last: now };
        } else if let BlendMotion::Held { caught, y, .. } = b.motion {
            // let go: a tap on a row away from the band makes it the mode at once and scrolls it
            // there; else the list moves on as it was going (a tap on a moving list only stops it)
            let row = ((y - list.top() - pad + b.scroll) / BLEND_ROW).floor();
            let tapped = (response.clicked() && !caught && row >= 0.0)
                .then(|| Some((row as usize, blend_tap(row as u32, b.scroll, BLEND_ROW, rows)?)))
                .flatten();
            if let Some((i, to)) = tapped {
                if let Some(m) = modes.get(i) {
                    session.set_layer_blend(l.id, m.id);
                }
                b.motion = BlendMotion::Tapped { from: b.scroll, to, since: now };
            } else {
                let scale = ui.ctx().layer_transform_from_global(ui.layer_id()).map_or(1.0, |t| t.scaling);
                let speed = if response.clicked() { 0.0 } else { ui.input(|i| -i.pointer.velocity().y) * scale };
                b.let_go(speed, now, rows);
            }
        } else if matches!(b.motion, BlendMotion::Resting) {
            // Undo or redo can change the applied mode while the picker is open.
            b.scroll = modes.iter().position(|m| m.id == l.blend).unwrap_or(0) as f32 * BLEND_ROW;
        }

        b.advance(now, rows);
        // while it moves (and as it stops), the mode in the band shows on the layer
        let tapped = matches!(b.motion, BlendMotion::Tapped { .. });
        if (was_moving || b.moving()) && !tapped {
            let centred = blend_centred(b.scroll, BLEND_ROW, rows) as usize;
            if let Some(m) = modes.get(centred).filter(|m| m.id != l.blend) {
                session.preview_layer_blend(l.id, m.id);
                ui.ctx().request_repaint();
            }
        }
        if was_moving && !b.moving() {
            session.finish_layer_blend();
        }
        if !matches!(b.motion, BlendMotion::Resting | BlendMotion::Held { .. }) {
            ui.ctx().request_repaint();
        }
        blend_rows(ui, look, list, modes, b.scroll);
    }

    /// A layer's row: its thumbnail, its name (a padlock before it when locked, what it is under it),
    /// its blend letter and its visibility box.
    #[allow(clippy::too_many_arguments)]
    fn layer_row(
        &mut self,
        ui: &mut Ui,
        look: &mut Look,
        session: &CanvasSession,
        l: &LayerInfo,
        row: Rect,
        ink: Color32,
        box_fill: Color32,
        looks: RowLook,
        modes: &[BlendModeInfo],
        read: &mut usize,
    ) -> bool {
        let (version, masked) = (looks.version, looks.masked);
        let mask = l.kind == LayerType::Mask;
        let mut blend_tapped = false;
        let mut x = row.left() + looks.indent + GROUP_INDENT * l.depth as f32;
        if l.clipped {
            look.icon(ui, &icons::CLIP, pos2(x + 8.0, row.center().y), 16.0, ink);
            x += 18.0;
        }
        // a mask's thumbnail and its layer's join into one
        let shift = if mask {
            2.0
        } else if masked {
            -2.0
        } else {
            0.0
        };
        let (tw, th) = thumb_size(ui.ctx(), mask || masked);
        let thumb = Rect::from_center_size(pos2(x + 4.0 + tw / 2.0, row.center().y + shift), vec2(tw, th));
        self.thumbnail(ui, look, session, l, thumb, version, read);
        if looks.held {
            ui.painter().rect_stroke(thumb, 4, egui::Stroke::new(2.0, HELD_OUTLINE), egui::StrokeKind::Inside);
        }
        let name_left = thumb.right();
        let blend =
            Rect::from_min_size(pos2(row.right() - 8.0 - 44.0 - 44.0 + 8.0, row.center().y - 23.5), vec2(44.0, 47.0));
        let visibility = Rect::from_min_size(pos2(row.right() - 8.0 - 44.0, row.center().y - 23.5), vec2(44.0, 47.0));
        // a model's layer: the button that shows its channels, blue while one of them is painted;
        // laid out narrower than it is touched, so the name keeps its room up to the icon
        let cube = looks
            .cube
            .map(|lit| (Rect::from_center_size(pos2(blend.left() - 8.0 - 6.0, row.center().y), vec2(44.0, 47.0)), lit));
        let name_right = match cube {
            Some((c, _)) => c.center().x - 6.0 - 10.0,
            None if mask => visibility.left() - 36.0,
            None => blend.left() - 8.0,
        };
        // what the layer is, under its name (which stays in the middle): a reference layer, one
        // drawing assist is on for, a private one, a model's layer its texture set's meshes share
        let tag = if l.reference && l.assisted {
            Some(tr("Assisted Reference"))
        } else if l.reference && looks.shared {
            Some(tr("Shared Reference"))
        } else if l.reference {
            Some(tr("Reference layer"))
        } else if looks.shared {
            Some(tr("Shared"))
        } else if l.assisted {
            Some(tr("Assisted"))
        } else if l.private {
            Some(tr("Private"))
        } else {
            None
        };
        self.name(ui, look, session, l, pos2(name_left, row.center().y), name_right, ink);
        if let Some(tag) = tag {
            let gap = name_gap(ui.ctx());
            let g = galley(ui, tag, 13.0, Weight::Regular, ink, name_right - name_left - gap);
            crate::look::draw_layout(
                ui.painter(),
                pos2(name_left + gap, row.center().y + 17.5 - g.size().y / 2.0),
                g,
                ink,
            );
        }
        if let Some((c, lit)) = cube {
            // The row loses its current-layer highlight while a material tile
            // owns the active channel. Retain an independent structural cue
            // on the cube even when both glyphs would have identical ink.
            let icon_ink = if lit {
                if layer_treatment(ui.ctx(), LayerMark::Current).is_some() {
                    crate::studio_skin::control(ui, c, true).unwrap_or(ink)
                } else {
                    argb(pc::ACCENT)
                }
            } else {
                ink
            };
            look.icon(ui, &icons::TAB3_D, c.center(), 48.0, icon_ink);
            let part = self.thumb_frame.scope.0;
            if session.texture_set() == part
                && ui.interact(c, ui.scope_id().with(("channels", part, l.id)), Sense::click()).clicked()
            {
                self.toggle_tray(part, l.id);
            }
        }
        if !mask {
            // a locked layer's mode is greyed
            let letter = if l.locked && !l.current && !l.picked { argb(LOCKED_LETTER) } else { ink };
            let code = blend_code(modes, l.blend);
            crate::look::text(
                ui.painter(),
                blend.center(),
                Align2::CENTER_CENTER,
                &code,
                14.0,
                Weight::SemiBold,
                letter,
            );
            // it takes drags too, so a press on it is never the row's
            blend_tapped = ui.interact(blend, ui.scope_id().with(("blend", l.id)), Sense::click_and_drag()).clicked();
        }
        check_box(ui, look, visibility.center(), l.visible && !l.soloed_out, box_fill);
        self.visibility_touch(ui, session, l, visibility);
        blend_tapped
    }

    /// A row's name (see [`locked_name`]), or, being renamed, a field for it with the name chosen;
    /// let go of, the name is kept.
    #[allow(clippy::too_many_arguments)]
    fn name(
        &mut self,
        ui: &mut Ui,
        look: &mut Look,
        session: &CanvasSession,
        l: &LayerInfo,
        at: Pos2,
        right: f32,
        ink: Color32,
    ) {
        let Some((id, typed, focused)) = self.renaming.as_mut().filter(|(id, _, _)| *id == l.id) else {
            locked_name(ui, look, l, at, right, ink);
            return;
        };
        if l.locked {
            look.icon(ui, &icons::LOCK_ROW, pos2(at.x + 3.0 + 8.5, at.y), 17.0, ink);
        }
        let field = Rect::from_min_max(pos2(at.x + name_gap(ui.ctx()), at.y - 12.0), pos2(right - 6.0, at.y + 12.0));
        let mut output = egui::TextEdit::singleline(typed)
            .font(Weight::Regular.font(17.0))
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
            self.renaming = None;
            session.rename_layer(id, name);
        }
    }

    /// A group's row: where a thumbnail would be, a line while it is open or, closed (the row
    /// taller), a window on its layers' rows drawn small; its name, its open or closed arrow and
    /// its box. Held over by a dragged row long enough to take it, the line or window is outlined.
    #[allow(clippy::too_many_arguments)]
    fn group_row(
        &mut self,
        ui: &mut Ui,
        look: &mut Look,
        session: &CanvasSession,
        l: &LayerInfo,
        row: Rect,
        ink: Color32,
        box_fill: Color32,
        held: bool,
        modes: &[BlendModeInfo],
        miniatures: &ClosedContents<'_>,
    ) -> bool {
        let x = row.left() + GROUP_INDENT * l.depth as f32;
        // 0 open, 1 closed: the line's 20 above and below become 4, the line the window between
        let closed = ((row.height() - GROUP_HEIGHT) / (GROUP_CLOSED_HEIGHT - GROUP_HEIGHT)).clamp(0.0, 1.0);
        let inset = GROUP_LINE_INSET + (GROUP_WINDOW_INSET - GROUP_LINE_INSET) * closed;
        let corner = 2.0 + 2.0 * closed;
        let line = Rect::from_min_max(pos2(x + 4.0, row.top() + inset), pos2(x + 4.0 + THUMB.0, row.bottom() - inset));
        ui.painter().rect_filled(line, corner, argb(GROUP_LINE));
        if closed > 0.0 {
            match miniatures {
                ClosedContents::Borrowed(contents) => {
                    if let Some(rows) = contents.get(&l.id) {
                        self.group_contents(ui, look, session, rows, line);
                    }
                }
                #[cfg(test)]
                ClosedContents::Former(contents) => {
                    // Literal former second deep clone, before clipping any
                    // miniature rows. Only the comparison path does this.
                    if let Some(rows) = contents.get(&l.id).cloned() {
                        self.closed_contents_work.draw_vectors += 1;
                        self.closed_contents_work.draw_clones += rows.len();
                        self.closed_contents_work.cloned_name_bytes +=
                            rows.iter().map(|(l, _)| l.name.len()).sum::<usize>();
                        self.group_contents(ui, look, session, &rows, line);
                    }
                }
            }
        }
        if held {
            ui.painter().rect_stroke(line, corner, egui::Stroke::new(2.0, HELD_OUTLINE), egui::StrokeKind::Inside);
        }
        let visibility = Rect::from_min_size(
            pos2(row.right() - 8.0 - 44.0, row.center().y - GROUP_HEIGHT / 2.0),
            vec2(44.0, GROUP_HEIGHT),
        );
        let arrow =
            Rect::from_min_size(pos2(visibility.left() - 44.0 + 8.0, visibility.top()), vec2(44.0, GROUP_HEIGHT));
        let blend = group_blend_rect(row);
        self.name(ui, look, session, l, pos2(line.right(), row.center().y), blend.left() - 5.0, ink);
        let label =
            if l.opacity >= 0.995 { "100%".to_owned() } else { format!("{}%", (l.opacity * 100.0).round() as i32) };
        let code = blend_code(modes, l.blend);
        let letter = if l.locked && !l.current && !l.picked { argb(LOCKED_LETTER) } else { ink };
        text(
            ui.painter(),
            blend.center() - vec2(0.0, 7.0),
            Align2::CENTER_CENTER,
            &code,
            14.0,
            Weight::SemiBold,
            letter,
        );
        text(
            ui.painter(),
            blend.center() + vec2(0.0, 8.0),
            Align2::CENTER_CENTER,
            &label,
            11.0,
            Weight::Regular,
            letter,
        );
        let response = ui.interact(blend, ui.scope_id().with(("group blend", l.id)), Sense::click_and_drag());
        response
            .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tr("Group opacity and blend mode")));
        let clicked = response.clicked();
        let _ = response.on_hover_text(tr("Group opacity and blend mode"));
        let icon = if l.collapsed { &icons::CHEVRON_RIGHT } else { &icons::CHEVRON_DOWN };
        look.icon(ui, icon, arrow.center(), 16.0, ink);
        if ui.interact(arrow, ui.scope_id().with(("fold", l.id)), Sense::click()).clicked() {
            session.set_group_collapsed(l.id, !l.collapsed);
        }
        check_box(ui, look, visibility.center(), l.visible && !l.soloed_out, box_fill);
        self.visibility_touch(ui, session, l, visibility);
        clicked
    }

    /// A closed group's layers' rows in its `window`, drawn small to fit its width less 1 on each
    /// side, from its top: their fills, thumbnails, names, blend letters and boxes, as their rows
    /// look in the list.
    fn group_contents<R: std::borrow::Borrow<LayerInfo>>(
        &mut self,
        ui: &mut Ui,
        look: &mut Look,
        session: &CanvasSession,
        rows: &[(R, u32)],
        window: Rect,
    ) {
        let mut mini = ui.new_child(UiBuilder::new().max_rect(window));
        mini.set_clip_rect(window.intersect(ui.clip_rect()));
        let width = self.list.map_or(LAYERS_WIDTH - 24.0, |l| l.width());
        let scale = (window.width() - 2.0) / width;
        let modes = menrva_core::blend_modes();
        let masked = |l: &LayerInfo| {
            rows.iter().any(|(m, _)| {
                let m: &LayerInfo = m.borrow();
                m.kind == LayerType::Mask && m.parent == Some(l.id)
            })
        };
        let mut y = window.top() + 1.0;
        let mut read = 0;
        for (l, depth) in rows {
            let l: &LayerInfo = l.borrow();
            let group = l.kind == LayerType::Group;
            let mask = l.kind == LayerType::Mask;
            let full = if group {
                GROUP_HEIGHT
            } else if mask || masked(l) {
                MASKED_ROW_HEIGHT
            } else {
                ROW_HEIGHT
            };
            let row = Rect::from_min_size(pos2(window.left() + 1.0, y), vec2(width, full) * scale);
            y += (full + ROW_GAP) * scale;
            if row.top() > window.bottom() {
                break;
            }
            #[cfg(test)]
            {
                self.closed_contents_work.painted += 1;
                self.miniature_trace.push((l.id, *depth, row, l.current, l.picked, l.visible && !l.soloed_out));
            }
            let quiet = layer_mark(l.current, l.picked, false).and_then(|m| layer_treatment(mini.ctx(), m));
            let fill = quiet.map_or_else(
                || {
                    if l.current {
                        argb(pc::ACCENT)
                    } else if l.picked {
                        argb(PICKED_ROW)
                    } else {
                        argb(LAYER_ROW)
                    }
                },
                |q| q.fill,
            );
            mini.painter().rect_filled(row, 0, fill);
            if let Some(q) = quiet {
                q.marker(mini.painter(), row, 0u8.into());
            }
            if let Some(label) = l.label {
                let edge = Rect::from_min_size(row.min, vec2(LABEL_WIDTH * scale, row.height()));
                mini.painter().rect_filled(edge, 0, labelled(label));
            }
            let ink =
                quiet.map_or_else(|| if l.current || l.picked { Color32::WHITE } else { argb(PANEL_TITLE) }, |q| q.ink);
            let left = row.left() + (GROUP_INDENT * *depth as f32 + 4.0) * scale;
            let name_left = left + THUMB.0 * scale;
            if group {
                let line = Rect::from_center_size(
                    pos2(left + THUMB.0 * scale / 2.0, row.center().y),
                    vec2(THUMB.0, 4.0) * scale,
                );
                mini.painter().rect_filled(line, 2.0 * scale, argb(GROUP_LINE));
            } else {
                let shift = if mask {
                    2.0
                } else if masked(l) {
                    -2.0
                } else {
                    0.0
                };
                let thumb = Rect::from_center_size(
                    pos2(left + THUMB.0 * scale / 2.0, row.center().y + shift * scale),
                    vec2(THUMB.0, THUMB.1) * scale,
                );
                let version = self.thumb_frame.versions.get(&l.id).copied();
                self.thumbnail(&mini, look, session, l, thumb, version, &mut read);
            }
            let name = galley(
                &mini,
                &l.name,
                17.0 * scale,
                Weight::Regular,
                ink,
                (row.right() - 96.0 * scale - name_left).max(1.0),
            );
            crate::look::draw_layout(
                mini.painter(),
                pos2(name_left + 29.0 * scale, row.center().y - name.size().y / 2.0),
                name,
                ink,
            );
            let right = row.right() - 8.0 * scale;
            if !group && !mask {
                let code = blend_code(&modes, l.blend);
                let letter = if l.locked && !l.current && !l.picked { argb(LOCKED_LETTER) } else { ink };
                let at = pos2(right - 44.0 * scale - 22.0 * scale + 8.0 * scale, row.center().y);
                text(mini.painter(), at, Align2::CENTER_CENTER, &code, 14.0 * scale, Weight::SemiBold, letter);
            }
            let box_at = pos2(right - 22.0 * scale, row.center().y);
            let box_fill = quiet
                .map_or_else(|| if l.current || l.picked { Color32::WHITE } else { argb(CHECK_FILL) }, |q| q.check);
            let check = Rect::from_center_size(box_at, vec2(18.0, 18.0) * scale);
            if l.visible && !l.soloed_out {
                mini.painter().rect_filled(check, 5.0 * scale, box_fill);
            } else {
                mini.painter().rect_stroke(
                    check,
                    5.0 * scale,
                    egui::Stroke::new(1.5 * scale, box_fill),
                    egui::StrokeKind::Inside,
                );
            }
        }
    }

    /// A layer's thumbnail, read again when its pixels' version is new: what is drawn, fitted on
    /// its grey (a mask's on white, an alpha-locked layer's on a checkerboard); a text layer's is
    /// its glyph.
    #[allow(clippy::too_many_arguments)]
    fn thumbnail(
        &mut self,
        ui: &Ui,
        look: &mut Look,
        session: &CanvasSession,
        l: &LayerInfo,
        rect: Rect,
        version: Option<u64>,
        read: &mut usize,
    ) {
        let painter = ui.painter_at(rect);
        let corner = 4u8;
        if l.alpha_lock {
            painter.rect_filled(rect, corner, Color32::WHITE);
            let cell = 6.0;
            let (cols, rows) = ((rect.width() / cell).ceil() as i32, (rect.height() / cell).ceil() as i32);
            for y in 0..rows {
                for x in 0..cols {
                    if (x + y) % 2 == 1 {
                        let r =
                            Rect::from_min_size(rect.min + vec2(x as f32 * cell, y as f32 * cell), vec2(cell, cell));
                        painter.rect_filled(r.intersect(rect), 0, Color32::from_gray(0xD6));
                    }
                }
            }
        } else if l.kind == LayerType::Mask {
            painter.rect_filled(rect, corner, Color32::WHITE);
        } else {
            painter.rect_filled(rect, corner, argb(THUMB_BACKGROUND));
        }
        if l.text {
            look.icon_in(ui, &icons::TEXT_LAYER, rect, argb(TEXT_GLYPH));
            return;
        }
        let stale = version.is_some_and(|v| self.thumbnails.get(&l.id).is_none_or(|(at, _)| *at != v));
        if stale
            && ui.is_rect_visible(rect)
            && let Some(v) = version
            && self.admit_thumbnail(ui.ctx(), session, ThumbKey::Layer(l.id, v))
        {
            *read += 1;
            if let Some(t) = session.layer_thumbnail(l.id, THUMB_SIDE) {
                let image = egui::ColorImage::from_rgba_premultiplied([t.width as usize, t.height as usize], &t.rgba);
                // small drawings show their pixels
                let texture = ui.ctx().load_texture(format!("layer {}", l.id), image, TextureOptions::NEAREST);
                self.thumbnails.insert(l.id, (v, texture));
            } else {
                self.thumbnail_missing(ThumbKey::Layer(l.id, v));
            }
        }
        if let Some((_, t)) = self.thumbnails.get(&l.id) {
            let size = t.size_vec2();
            let fit = (rect.width() / size.x.max(1.0)).min(rect.height() / size.y.max(1.0));
            let shown = Rect::from_center_size(rect.center(), size * fit);
            painter.image(t.id(), shown, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
        // a plugin's layer: its kind's badge in its corner, as its manifest draws it
        if let Some(badge) = &l.plugin_badge {
            plugin_badge(&painter, rect, badge);
        }
    }
}

/// The +'s menu's rows: a plain layer, then each kind of layer, named as its plugin names it, beside
/// its badge (or a plug, when it draws none).
fn add_entries(kinds: &[menrva_core::PluginKind], filters: bool) -> Vec<Entry<'_>> {
    let mut entries = vec![Entry::Item(&icons::MENU_NEW_LAYER, menrva_core::message!("Layer"), menu::INK)];
    let badged = |k: &menrva_core::PluginKind| menrva_core::plugin_kind_badge(k.clone());
    entries.extend(kinds.iter().map(|k| Entry::Badge(badged(k), k.label.as_str(), menu::INK)));
    // the filter layers the plugins offer, in a list of their own
    if filters {
        entries.push(Entry::Badge(
            menrva_core::PluginBadge::filter(),
            menrva_core::message!("Filter Layer"),
            menu::INK,
        ));
    }
    entries
}

/// How wide the colour a plugin labels a layer with shows, down the left edge of its row.
const LABEL_WIDTH: f32 = 5.0;

/// A label's colour (0xRRGGBB) to draw.
fn labelled(label: u32) -> Color32 {
    let [_, r, g, b] = label.to_be_bytes();
    Color32::from_rgb(r, g, b)
}

/// A plugin's layer's badge (its drawing in white over a dark rounded box) in the bottom right
/// corner of its thumbnail's `rect`.
fn plugin_badge(painter: &egui::Painter, rect: Rect, badge: &menrva_core::PluginBadge) {
    let area = Rect::from_min_size(rect.right_bottom() - vec2(3.0 + 18.0, 3.0 + 14.0), vec2(18.0, 14.0));
    painter.rect_filled(area, 4u8, Color32::from_black_alpha(0x99));
    badge_drawing(painter, area, badge, Color32::WHITE, 1.5);
}

/// A plugin's badge's lines and dots in `ink` over `area` (its box, 0 to 1 across and down): its
/// lines `width` thick, its dots squares twice that across.
pub fn badge_drawing(painter: &egui::Painter, area: Rect, badge: &menrva_core::PluginBadge, ink: Color32, width: f32) {
    let at = |x: f32, y: f32| pos2(area.left() + area.width() * x, area.top() + area.height() * y);
    let stroke = egui::Stroke::new(width, ink);
    for line in &badge.lines {
        let points: Vec<Pos2> = line.points.as_chunks::<2>().0.iter().map(|&[x, y]| at(x, y)).collect();
        if points.len() < 2 {
            continue;
        }
        if line.curved {
            for piece in points.windows(4).step_by(3) {
                let &[a, b, c, d] = piece else { continue };
                let curve = egui::epaint::CubicBezierShape::from_points_stroke(
                    [a, b, c, d],
                    false,
                    Color32::TRANSPARENT,
                    stroke,
                );
                painter.add(curve);
            }
        } else {
            painter.add(egui::Shape::line(points, stroke));
        }
    }
    for &[x, y] in badge.dots.as_chunks::<2>().0 {
        painter.rect_filled(Rect::from_center_size(at(x, y), vec2(width * 2.0, width * 2.0)), 0u8, ink);
    }
}

/// A model's texture set's name, heading its meshes: 41 tall, 16 under the set before it.
fn set_header(ui: &mut Ui, name: &str, first: bool) {
    if !first {
        ui.add_space(SET_GAP);
    }
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), SET_HEADER), Sense::hover());
    let ink = argb(PANEL_TITLE);
    let g = galley(ui, name, 14.0, Weight::SemiBold, ink, row.width() - 32.0);
    crate::look::draw_layout(ui.painter(), row.min + vec2(16.0, 12.0), g, ink);
}

/// `texture` fitted in `rect`, centred.
fn fit_picture(ui: &Ui, texture: &TextureHandle, rect: Rect) {
    let size = texture.size_vec2();
    let fit = (rect.width() / size.x.max(1.0)).min(rect.height() / size.y.max(1.0));
    let shown = Rect::from_center_size(rect.center(), size * fit);
    ui.painter().image(texture.id(), shown, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
}

/// A row's name, where it always is: 29 in from `at`, ending by `right`; a small padlock in the gap
/// before it when locked.
/// Group blend chip fits entirely to the left of the existing fold and visibility hit boxes.
fn last_clearable_paint(l: &LayerInfo, alone: bool) -> bool {
    alone && l.kind == LayerType::Paint && !l.text && l.filter.is_none() && l.plugin_kind.is_none()
}
/// A stale/deleted row must never clear the previously current layer.
fn clear_row(session: &CanvasSession, id: u64) {
    if session.select_layer(id) {
        session.clear_layer();
    }
}

fn group_blend_rect(row: Rect) -> Rect {
    let right = row.right() - 8.0 - 44.0 - 44.0 + 8.0 - 4.0;
    Rect::from_min_size(pos2(right - 40.0, row.center().y - GROUP_HEIGHT / 2.0), vec2(40.0, GROUP_HEIGHT))
}

fn locked_name(ui: &Ui, look: &mut Look, l: &LayerInfo, at: Pos2, right: f32, ink: Color32) {
    if l.locked {
        look.icon(ui, &icons::LOCK_ROW, pos2(at.x + 3.0 + 8.5, at.y), 17.0, ink);
    }
    let gap = name_gap(ui.ctx());
    let g = galley(ui, &l.name, 17.0, Weight::Regular, ink, (right - at.x - gap - 6.0).max(10.0));
    crate::look::draw_layout(ui.painter(), pos2(at.x + gap, at.y - g.size().y / 2.0), g, ink);
}

/// How a row looks: its corners (top, bottom), its fill, its thumbnail's version and whether its
/// layer has a mask.
#[derive(Clone, Copy)]
struct RowLook {
    corners: (f32, f32),
    fill: Color32,
    quiet: Option<LayerTreatment>,
    version: Option<u64>,
    masked: bool,
    /// On a model: how far in it sits under its mesh, whether its texture set's meshes share it,
    /// and its channels' button (lit while one of them is painted). Whether it shows as chosen.
    indent: f32,
    shared: bool,
    cube: Option<bool>,
    chosen: bool,
    /// Held over by a dragged row long enough to take it: its thumbnail (a group's line) outlined.
    held: bool,
}

/// The panel's rows where they are laid out, as the core places a drop by them.
fn shown_rows(rows: &HashMap<u64, Rect>) -> Vec<ShownRow> {
    rows.iter().map(|(id, r)| ShownRow { id: *id, top: r.top(), bottom: r.bottom() }).collect()
}

/// Each closed group's layers as the list would show them open (a group closed inside it keeps
/// its own out), top first, each with how many groups in it sits under the closed one.
fn closed_contents<'a, R>(
    layers: &'a [LayerInfo],
    mut record: impl FnMut(&'a LayerInfo) -> R,
) -> HashMap<u64, Vec<(R, u32)>> {
    let parent = |id: u64| layers.iter().find(|l| l.id == id).and_then(|l| l.parent);
    // the groups `l` is in, innermost first (a mask by its layer's)
    let groups = |l: &LayerInfo| {
        let mut out = Vec::new();
        let mut at = if l.kind == LayerType::Mask { l.parent.and_then(parent) } else { l.parent };
        while let Some(g) = at {
            if out.contains(&g) || out.len() > layers.len() {
                break;
            }
            out.push(g);
            at = parent(g);
        }
        out
    };
    let closed = |id: u64| layers.iter().any(|g| g.id == id && g.kind == LayerType::Group && g.collapsed);
    let mut contents: HashMap<u64, Vec<(R, u32)>> = HashMap::new();
    for l in layers {
        let around = groups(l);
        for (k, g) in around.iter().enumerate() {
            if !closed(*g) {
                continue;
            }
            // shown in the window only if no group between it and this one is closed
            if around.iter().take(k).all(|inner| !closed(*inner)) {
                contents.entry(*g).or_default().push((record(l), k as u32));
            }
        }
    }
    contents
}

/// How far a row slides left to show its buttons: 6 past them.
fn swipe_reach(l: &LayerInfo) -> f32 {
    let buttons = if l.kind == LayerType::Mask { 2.0 } else { 3.0 };
    SWIPE_BUTTON * buttons + SWIPE_GAP * (buttons - 1.0) + 6.0
}

/// The modes in `list`, scrolled `scroll` from the first in the band: the band fixed in the
/// middle and the rows sliding under it, each name and glyph white where the band covers it and
/// grey elsewhere (a row half in it half and half).
fn blend_rows(ui: &Ui, look: &mut Look, list: Rect, modes: &[BlendModeInfo], scroll: f32) {
    let pad = (BLEND_LIST_HEIGHT - BLEND_ROW) / 2.0;
    let band = Rect::from_min_size(list.min + vec2(0.0, pad), vec2(list.width(), BLEND_ROW));
    let quiet = layer_treatment(ui.ctx(), LayerMark::Current);
    let painter = ui.painter_at(list);
    painter.rect_filled(band, 0, quiet.map_or_else(|| argb(pc::ACCENT), |q| q.fill));
    if let Some(q) = quiet {
        q.marker(&painter, band, 0u8.into());
    }
    let above = Rect::from_min_max(list.min, pos2(list.right(), band.top()));
    let below = Rect::from_min_max(pos2(list.left(), band.bottom()), list.max);
    for (i, m) in modes.iter().enumerate() {
        let top = band.top() + i as f32 * BLEND_ROW - scroll;
        let row = Rect::from_min_size(pos2(list.left(), top), vec2(list.width(), BLEND_ROW));
        let glyph = icons::BLEND_GLYPHS.iter().find(|(name, _)| *name == m.name).map(|(_, glyph)| glyph);
        for (part, on) in [(above, false), (band, true), (below, false)] {
            // (a sliver of a hundredth of a point, from rounding, is nothing to draw)
            let shown = row.intersect(part);
            if shown.width() <= 0.0 || shown.height() < 0.01 {
                continue;
            }
            let painter = ui.painter_at(shown);
            let (ink, tint) = if on {
                let ink = quiet.map_or(Color32::WHITE, |q| q.ink);
                (ink, ink)
            } else {
                (argb(PANEL_TITLE), argb(BLEND_GLYPH_INK))
            };
            text(
                &painter,
                pos2(row.left() + 12.0, row.center().y),
                Align2::LEFT_CENTER,
                &m.label,
                17.0,
                Weight::Regular,
                ink,
            );
            if let Some(glyph) = glyph {
                look.icon_on(ui, &painter, glyph, pos2(row.right() - 31.5, row.center().y), 26.0, tint);
            }
        }
    }
}

/// The background: its colour and whether it shows. True when the row is tapped anywhere but on its
/// box, for its colour to be picked.
fn background_row(ui: &mut Ui, look: &mut Look, session: &CanvasSession) -> bool {
    let background = session.background();
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 50.0), Sense::hover());
    ui.painter().rect_filled(row, 17, argb(BACKGROUND_ROW));
    let swatch = Rect::from_min_size(pos2(row.left() + 4.0, row.center().y - 21.0), vec2(92.0, 42.0));
    let colour = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    // hidden, the swatch shows no colour: a faint white over the row
    let fill = if background.visible {
        Color32::from_rgb(colour(background.r), colour(background.g), colour(background.b))
    } else {
        Color32::from_white_alpha(15)
    };
    ui.painter().rect_filled(swatch, 14, fill);
    let ink = argb(PANEL_TITLE);
    let visibility = Rect::from_min_size(pos2(row.right() - 8.0 - 44.0, row.center().y - 20.5), vec2(44.0, 41.0));
    let g = galley(ui, tr("Background color"), 17.0, Weight::Regular, ink, visibility.left() - swatch.right() - 14.0);
    crate::look::draw_layout(ui.painter(), pos2(swatch.right() + 14.0, row.center().y - g.size().y / 2.0), g, ink);
    check_box(ui, look, visibility.center(), background.visible, argb(CHECK_FILL));
    if ui.interact(visibility, ui.scope_id().with("background visible"), Sense::click()).clicked() {
        session.set_background_visible(!background.visible);
        return false;
    }
    let rest = Rect::from_min_max(row.min, pos2(visibility.left(), row.max.y));
    ui.interact(rest, ui.scope_id().with("background colour"), Sense::click()).clicked()
}

/// A row of a plugin's action under the background's, drawn as that is, its label alone: true when
/// tapped.
fn action_row(ui: &mut Ui, label: &str) -> bool {
    let (row, response) = ui.allocate_exact_size(vec2(ui.available_width(), ACTION_ROW), Sense::click());
    ui.painter().rect_filled(row, 17, argb(BACKGROUND_ROW));
    let ink = argb(PANEL_TITLE);
    let g = galley(ui, label, 17.0, Weight::Regular, ink, row.width() - 36.0);
    crate::look::draw_layout(ui.painter(), pos2(row.left() + 18.0, row.center().y - g.size().y / 2.0), g, ink);
    response.clicked()
}

/// A visibility box: filled with a check cut out of it when shown, an outline when hidden.
fn check_box(ui: &Ui, look: &mut Look, centre: Pos2, checked: bool, fill: Color32) {
    let rect = Rect::from_center_size(centre, vec2(18.0, 18.0));
    let slot = match (checked, fill == Color32::WHITE) {
        (true, true) => "check on white",
        (true, false) => "check on grey",
        (false, true) => "check off white",
        (false, false) => "check off grey",
    };
    look.shape(ui, slot, fill.to_array(), rect, |pixmap, t| {
        let mut paint = tiny_skia::Paint::default();
        let [r, g, b, a] = fill.to_srgba_unmultiplied();
        paint.set_color_rgba8(r, g, b, a);
        paint.anti_alias = true;
        let mut pb = tiny_skia::PathBuilder::new();
        if checked {
            round_rect(&mut pb, Rect::from_min_size(Pos2::ZERO, vec2(18.0, 18.0)), [5.0; 4]);
            if let Some(p) = pb.finish() {
                pixmap.fill_path(&p, &paint, tiny_skia::FillRule::Winding, t, None);
            }
            // the tick is cut out of the box: the row shows through it (a 24 frame shown 14 across)
            let k = 14.0 / 24.0;
            let mut tick = tiny_skia::PathBuilder::new();
            tick.move_to(5.5, 12.5);
            tick.line_to(9.5, 16.5);
            tick.line_to(18.5, 7.5);
            if let Some(p) = tick.finish() {
                let cut = tiny_skia::Paint {
                    blend_mode: tiny_skia::BlendMode::Clear,
                    anti_alias: true,
                    ..Default::default()
                };
                let stroke = tiny_skia::Stroke {
                    width: 3.2,
                    line_cap: tiny_skia::LineCap::Round,
                    line_join: tiny_skia::LineJoin::Round,
                    ..Default::default()
                };
                let at = t.pre_translate(2.0, 2.0).pre_scale(k, k);
                pixmap.stroke_path(&p, &cut, &stroke, at, None);
            }
        } else {
            round_rect(&mut pb, Rect::from_min_size(pos2(0.75, 0.75), vec2(16.5, 16.5)), [4.25; 4]);
            if let Some(p) = pb.finish() {
                let stroke = tiny_skia::Stroke { width: 1.5, ..Default::default() };
                pixmap.stroke_path(&p, &paint, &stroke, t, None);
            }
        }
    });
}

/// The letters on a layer's row for its mode: a two-word name's initials (the second small), a
/// one-word name's first letter, or its first two where one letter is already taken.
fn blend_code(modes: &[BlendModeInfo], blend: u32) -> String {
    const TWO_LETTERS: [&str; 6] = ["Darken", "Shade", "Lighten", "Subtract", "Divide", "Saturation"];
    let Some(name) = modes.iter().find(|m| m.id == blend).map(|m| m.name.as_str()) else { return "N".into() };
    if TWO_LETTERS.contains(&name) {
        return name.chars().take(2).collect();
    }
    let mut words = name.split(' ');
    match (words.next(), words.next()) {
        (Some(a), Some(b)) => a.chars().take(1).chain(b.chars().take(1).flat_map(char::to_lowercase)).collect(),
        (Some(a), None) => a.chars().take(1).collect(),
        _ => "N".into(),
    }
}

/// Text on one line, cut short with an ellipsis past `max_width`.
fn galley(ui: &Ui, text: &str, size: f32, weight: Weight, colour: Color32, max_width: f32) -> crate::look::TextLayout {
    let mut job = LayoutJob::default();
    let format = TextFormat {
        font_id: weight.font(size),
        color: colour,
        extra_letter_spacing: -0.045 * size,
        ..Default::default()
    };
    job.append(text, 0.0, format);
    job.wrap = TextWrapping { max_width, max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
    crate::look::layout_job(ui.painter(), job)
}

/// Two rows pinched to this share of how far apart they were merge (a pinch a third closed merges,
/// opened again or not).
const PINCH_MERGE: f32 = 0.65;
/// How much of its finger's way a pinched row moves (as measured, about a quarter to a third).
const SQUEEZE_FOLLOW: f32 = 0.3;

/// Two fingers on one row tap it within this long (seconds), hold it from this long still, move
/// past this to be no tap or hold, and swipe it this far right (points).
const TWIN_TAP_S: f32 = 0.4;
const TWIN_HOLD_S: f32 = 0.5;
const TWIN_SLOP: f32 = 8.0;
const TWIN_SWIPE: f32 = 40.0;

/// Two fingers put on one row: its layer, since when, where their middle started, whether they
/// have moved, and whether they have done what they do.
struct Twin {
    id: u64,
    since: Instant,
    from: Pos2,
    moved: bool,
    done: bool,
}

/// Two fingers put on two rows: those rows' layers (the upper and the lower), the fingers' ids and
/// where they went down, how far each has gone since, and whether they came close enough that,
/// let go, the rows merge.
struct Pinch {
    upper: u64,
    lower: u64,
    fingers: (u64, u64),
    starts: (f32, f32),
    by: (f32, f32),
    pinched: bool,
}

impl Pinch {
    /// How far row `id` is moved, if it is one of the two, and whether it is the upper.
    fn moved(&self, id: u64) -> Option<(f32, bool)> {
        if id == self.upper {
            Some((self.by.0 * SQUEEZE_FOLLOW, true))
        } else if id == self.lower {
            Some((self.by.1 * SQUEEZE_FOLLOW, false))
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Modifiers, PointerButton, RawInput};

    /// Discord (a layer's swipe), as measured on the iPad: a slight swipe opens a shut row's buttons
    /// all the way (21.5 points opened it, 20 sprang back), and any swipe back shuts an open one;
    /// what the row slid is told from where it lay (before, a quarter of the buttons' reach).
    #[test]
    fn a_slight_swipe_opens_and_shuts_a_layer_s_buttons() {
        let reach = 3.0 * SWIPE_BUTTON + 2.0 * SWIPE_GAP + 6.0;
        let opens = |slide: f32, start: f32| menrva_core::layer_row_opens(slide - start, start < 0.0);
        assert!(opens(-23.0, 0.0), "a slight swipe left");
        assert!(!opens(-20.0, 0.0));
        assert!(!opens(-reach + 4.0, -reach), "four points back");
        assert!(opens(-reach, -reach));
    }

    #[test]
    fn blend_highlight_stays_centered_while_rows_move() {
        let (ctx, mut look) = (egui::Context::default(), Look::default());
        crate::look::install_fonts(&ctx);
        let modes = menrva_core::blend_modes();
        let list = Rect::from_min_size(pos2(12.0, 12.0), vec2(360.0, BLEND_LIST_HEIGHT));
        for scroll in [0.0, 2.4 * BLEND_ROW, 5.0 * BLEND_ROW] {
            let mut output = ctx.clone().run_ui(RawInput::default(), |ui| {
                blend_rows(ui, &mut look, list, &modes, scroll);
            });
            output.textures_delta.clear();
            let mut highlights = output.shapes.iter().filter_map(|shape| match &shape.shape {
                egui::Shape::Rect(rect) if rect.fill == argb(pc::ACCENT) => Some(rect.rect),
                _ => None,
            });
            let highlight = highlights.next().expect("the center highlight is drawn");
            assert!((highlight.center().y - list.center().y).abs() < 0.01);
            assert!((highlight.height() - BLEND_ROW).abs() < 0.01);
            assert!(highlights.next().is_none());
        }
    }

    /// A mode's name is white where the band covers it and grey elsewhere: a row half in the band
    /// is drawn half white, half grey, split at the band's edge.
    #[test]
    fn a_blend_name_half_in_the_band_is_white_only_where_the_band_covers_it() {
        let (ctx, mut look) = (egui::Context::default(), Look::default());
        crate::look::install_fonts(&ctx);
        let modes = menrva_core::blend_modes();
        let list = Rect::from_min_size(pos2(12.0, 12.0), vec2(360.0, BLEND_LIST_HEIGHT));
        let pad = (BLEND_LIST_HEIGHT - BLEND_ROW) / 2.0;
        let band = Rect::from_min_size(list.min + vec2(0.0, pad), vec2(list.width(), BLEND_ROW));
        for scroll in [2.5 * BLEND_ROW, 2.25 * BLEND_ROW, 3.0 * BLEND_ROW, -20.0] {
            let mut output = ctx.clone().run_ui(RawInput::default(), |ui| {
                blend_rows(ui, &mut look, list, &modes, scroll);
            });
            output.textures_delta.clear();
            let mut split = 0;
            for (i, m) in modes.iter().enumerate() {
                let row = Rect::from_min_size(
                    pos2(list.left(), band.top() + i as f32 * BLEND_ROW - scroll),
                    vec2(list.width(), BLEND_ROW),
                );
                // the name's pieces: where each is drawn, and in which colour
                let pieces: Vec<(Rect, Color32)> = output
                    .shapes
                    .iter()
                    .filter_map(|c| match &c.shape {
                        egui::Shape::Text(t) if t.galley.text() == m.name => Some((c.clip_rect, t.fallback_color)),
                        _ => None,
                    })
                    .collect();
                let white: Vec<Rect> = pieces.iter().filter(|(_, c)| *c == Color32::WHITE).map(|(r, _)| *r).collect();
                let grey: Vec<Rect> = pieces.iter().filter(|(_, c)| *c == argb(PANEL_TITLE)).map(|(r, _)| *r).collect();
                assert_eq!(white.len() + grey.len(), pieces.len(), "{}: {pieces:?}", m.name);
                // white just where the band covers the row, grey over the rest of it shown
                let covered = row.intersect(band);
                if covered.height() >= 0.01 {
                    assert_eq!(white, vec![covered], "{} at {scroll}", m.name);
                } else {
                    assert!(white.is_empty(), "{} at {scroll}: {white:?}", m.name);
                }
                assert!(grey.iter().all(|r| r.intersect(band).height() < 0.01), "{} at {scroll}: {grey:?}", m.name);
                let shown = row.intersect(list).height().max(0.0);
                let drawn = grey.iter().chain(&white).map(|r| r.height()).sum::<f32>();
                assert!((drawn - shown).abs() < 0.02, "{} at {scroll}: {drawn} of {shown}", m.name);
                if !white.is_empty() && !grey.is_empty() {
                    split += 1;
                }
            }
            // between two rows both are split, on a row none, stretched past the top the first
            let expected = match scroll {
                s if s < 0.0 => 1,
                s if (s / BLEND_ROW - (s / BLEND_ROW).round()).abs() < 1e-4 => 0,
                _ => 2,
            };
            assert_eq!(split, expected, "at {scroll}");
        }
    }

    /// A blend editor open on a new artwork's first layer, drawn a frame at a time, 1/60 s apart.
    struct BlendEditorRun {
        ctx: egui::Context,
        look: Look,
        session: std::sync::Arc<CanvasSession>,
        layers: Layers,
        modes: Vec<BlendModeInfo>,
        id: u64,
        frame: u32,
    }

    impl BlendEditorRun {
        /// Opened on the first mode in the list.
        fn new(session: std::sync::Arc<CanvasSession>) -> BlendEditorRun {
            let (ctx, look) = (egui::Context::default(), Look::default());
            crate::look::install_fonts(&ctx);
            let id = session.layers()[0].id;
            let modes = menrva_core::blend_modes();
            let mut run = BlendEditorRun { ctx, look, session, layers: Layers::default(), modes, id, frame: 0 };
            run.put(0);
            // a frame first, for the editor's parts to be there to touch
            run.frame(Vec::new());
            run
        }

        /// The layer's mode the list's `index`th, there in the band.
        fn put(&mut self, index: usize) {
            self.session.set_layer_blend(self.id, self.modes[index].id);
            let scroll = index as f32 * BLEND_ROW;
            self.layers.blend = Some(Blend { id: self.id, scroll, motion: BlendMotion::Resting });
        }

        /// The middle of the band, `rows` rows down from it.
        fn row(&self, rows: f32) -> Pos2 {
            // the list's top: under the opacity line and slider, 11 points down
            pos2(150.0, 22.0 + 23.0 + 18.0 + 2.0 + 11.0 + BLEND_LIST_HEIGHT / 2.0 + rows * BLEND_ROW)
        }

        /// One frame with `events`: then the layer's mode, and how far the list is scrolled.
        fn frame(&mut self, events: Vec<Event>) -> (u32, f32) {
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 640.0))),
                time: Some(f64::from(self.frame) / 60.0),
                events,
                ..RawInput::default()
            };
            self.frame += 1;
            let l = self.session.layers().into_iter().find(|l| l.id == self.id).unwrap();
            let rect = Rect::from_min_size(Pos2::ZERO, vec2(384.0, BLEND_EDITOR_HEIGHT));
            let (layers, look, session, modes) = (&mut self.layers, &mut self.look, &self.session, &self.modes);
            let mut output = self.ctx.clone().run_ui(raw, |ui| layers.blend_editor(ui, look, session, &l, rect, modes));
            output.textures_delta.clear();
            (self.mode(), self.layers.blend.as_ref().unwrap().scroll)
        }

        fn mode(&self) -> u32 {
            self.session.layers().into_iter().find(|l| l.id == self.id).unwrap().blend
        }

        fn resting(&self) -> bool {
            matches!(self.layers.blend.as_ref().unwrap().motion, BlendMotion::Resting)
        }

        fn press(at: Pos2, pressed: bool) -> Event {
            Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE }
        }

        /// A press at `from`, moved `by` points down in `steps` steps a frame apart, held still
        /// `still` frames, then let go: each frame's mode and scroll, the last after letting go.
        fn drag(&mut self, from: Pos2, by: f32, steps: u32, still: u32) -> Vec<(u32, f32)> {
            let mut seen = vec![self.frame(vec![Event::PointerMoved(from), Self::press(from, true)])];
            let mut at = from;
            for _ in 0..steps {
                at.y += by / steps as f32;
                seen.push(self.frame(vec![Event::PointerMoved(at)]));
            }
            for _ in 0..still {
                seen.push(self.frame(Vec::new()));
            }
            seen.push(self.frame(vec![Self::press(at, false)]));
            seen
        }

        /// Frames with nothing done until the list rests (at most `most` of them): each frame's
        /// mode and scroll.
        fn settle(&mut self, most: usize) -> Vec<(u32, f32)> {
            let mut seen = Vec::new();
            while !self.resting() {
                assert!(seen.len() < most, "still moving after {most} frames");
                seen.push(self.frame(Vec::new()));
            }
            seen
        }

        /// A click at `at`: the mode and scroll after it.
        fn click(&mut self, at: Pos2) -> (u32, f32) {
            self.frame(vec![Event::PointerMoved(at), Self::press(at, true)]);
            self.frame(vec![Self::press(at, false)])
        }
    }

    /// Flicked at 1000 points a second, the modes coast about 500 points, slowing straight onto a
    /// row: each frame they move less than the last (the last about a quarter point onto the row
    /// at most), never turning, with no second move to centre them.
    #[test]
    fn a_flicked_blend_list_coasts_about_500_points_straight_onto_a_row() {
        let rows = menrva_core::blend_modes().len() as u32;
        let mut blend = Blend { id: 1, scroll: 0.0, motion: BlendMotion::Resting };
        blend.let_go(1000.0, 0.0, rows);
        let (mut last, mut last_moved, mut frames) = (0.0f32, f32::MAX, 0);
        while blend.moving() {
            frames += 1;
            assert!(frames < 120 * 10, "still coasting after 10 s");
            blend.advance(f64::from(frames) / 120.0, rows);
            let moved = blend.scroll - last;
            let most = if blend.moving() { last_moved + 5e-4 } else { 0.3 };
            assert!((0.0..=most).contains(&moved), "sped up or turned at frame {frames}: {moved} after {last_moved}");
            (last, last_moved) = (blend.scroll, moved);
        }
        assert!((blend.scroll - 500.0).abs() <= 50.0, "coasted {} points", blend.scroll);
        assert_eq!(blend.scroll, (blend.scroll / BLEND_ROW).round() * BLEND_ROW, "between rows");
        eprintln!("flicked at 1000 pt/s: {} pt, at rest after {:.2} s", blend.scroll, frames as f32 / 120.0);
    }

    /// Pulled past either end the modes stretch, about 48 points for a 100 point pull and 84 for
    /// 200 (no hard stop), the end mode staying the layer's; let go, they spring back.
    #[test]
    fn the_blend_list_stretches_past_either_end_and_springs_back() {
        let mut run = BlendEditorRun::new(CanvasSession::new(64, 64));
        let first = run.mode();
        // the first mode in the band, pulled down past the top: 100 points, then 100 more
        let seen = run.drag(run.row(0.0), 100.0, 25, 0);
        let at_100 = -seen[seen.len() - 2].1;
        assert!((at_100 - 48.0).abs() < 2.0, "100 points stretched {at_100}");
        run.settle(120);
        let seen = run.drag(run.row(0.0), 200.0, 50, 0);
        let at_200 = -seen[seen.len() - 2].1;
        assert!((at_200 - 84.0).abs() < 2.5, "200 points stretched {at_200}");
        assert!(seen.iter().all(|(mode, _)| *mode == first), "the first mode stays");
        assert_eq!(run.settle(120).last().unwrap().1, 0.0);
        eprintln!("stretched: 100 pt {at_100:.1} pt, 200 pt {at_200:.1} pt");
        // the last mode in the band, pulled up past the bottom
        let last = (run.modes.len() - 1) as f32 * BLEND_ROW;
        run.put(run.modes.len() - 1);
        let seen = run.drag(run.row(0.0), -100.0, 25, 0);
        let stretched = seen[seen.len() - 2].1 - last;
        assert!((stretched - 48.0).abs() < 2.0, "100 points stretched {stretched}");
        assert_eq!(run.settle(120).last().unwrap().1, last);
    }

    /// Dragged slowly through the modes, each shows on the layer as it reaches the band, in turn;
    /// let go, the list rests on a row and its mode is the layer's.
    #[test]
    fn a_dragged_blend_list_shows_each_mode_reaching_the_band() {
        let mut run = BlendEditorRun::new(CanvasSession::new(64, 64));
        let mut seen = run.drag(run.row(0.0), -3.3 * BLEND_ROW, 64, 20);
        seen.extend(run.settle(600));
        let mut shown: Vec<u32> = Vec::new();
        for (mode, _) in &seen {
            if shown.last() != Some(mode) {
                shown.push(*mode);
            }
        }
        let (mode, scroll) = *seen.last().unwrap();
        let row = (scroll / BLEND_ROW).round();
        assert_eq!(scroll, row * BLEND_ROW, "rests between rows");
        assert!(row >= 3.0, "dragged 3.3 rows, rests on row {row}");
        let expected: Vec<u32> = run.modes[..=row as usize].iter().map(|m| m.id).collect();
        assert_eq!(shown, expected, "each mode in turn");
        assert_eq!(mode, run.modes[row as usize].id);
    }

    /// A tap on a mode below the band makes it the layer's at once, with none between shown on
    /// the way; the list takes 0.3 s to bring it to the band, ignoring presses meanwhile. A tap on
    /// the band's own mode does nothing.
    #[test]
    fn a_tapped_blend_mode_applies_at_once_with_none_between_shown() {
        let mut run = BlendEditorRun::new(CanvasSession::new(64, 64));
        let target = run.modes[3].id;
        let (mode, scroll) = run.click(run.row(3.0));
        assert_eq!((mode, scroll), (target, 0.0), "the mode at once, the list not yet moved");
        let mut seen = vec![(mode, scroll)];
        // a drag meanwhile does nothing
        seen.extend(run.drag(run.row(0.0), 60.0, 6, 0));
        seen.extend(run.settle(60));
        let names: Vec<String> =
            seen.iter().map(|(m, _)| run.modes.iter().find(|i| i.id == *m).unwrap().name.clone()).collect();
        assert!(seen.iter().all(|(mode, _)| *mode == target), "modes shown: {names:?}");
        assert_eq!(seen.last().unwrap().1, 3.0 * BLEND_ROW);
        // 0.3 s: 18 frames after the tap's
        let arrived = seen.iter().position(|(_, scroll)| *scroll == 3.0 * BLEND_ROW).unwrap();
        assert!((17..=19).contains(&arrived), "arrived after {arrived} frames");
        // the band's own mode: nothing
        assert_eq!(run.click(run.row(0.0)), (target, 3.0 * BLEND_ROW));
        assert!(run.resting());
        eprintln!("tapped 3 rows down: shown {:?}, in the band after {arrived} frames", names.first());
    }

    /// A movement through the modes is one undo step, "blend mode", and a tap after it another.
    #[test]
    fn a_blend_movement_is_one_undo_step_and_a_tap_another() {
        let Ok(gpu) = menrva_gpu::Gpu::headless() else { return eprintln!("skipped: no GPU") };
        // the first mode put before there are steps to undo
        let mut run = BlendEditorRun::new(CanvasSession::new(64, 64));
        run.session.use_gpu(gpu);
        run.session.show_in(200, 200);
        let first = run.mode();
        run.drag(run.row(0.0), -2.2 * BLEND_ROW, 40, 20);
        let (moved, _) = *run.settle(600).last().unwrap();
        assert_ne!(moved, first);
        let (tapped, _) = run.click(run.row(2.0));
        run.settle(60);
        assert_ne!(tapped, moved);
        assert_eq!(run.session.undo().as_deref(), Some("blend mode"));
        assert_eq!(run.mode(), moved);
        assert_eq!(run.session.undo().as_deref(), Some("blend mode"));
        assert_eq!(run.mode(), first);
        // no third step
        run.session.undo();
        assert_eq!(run.mode(), first);
    }

    /// A tap on the background's row, on its box or left of it: whether the row asked for its
    /// colour, and whether the background shows after.
    fn tap_background_row(on_box: bool) -> (bool, bool) {
        let (ctx, mut look) = (egui::Context::default(), Look::default());
        crate::look::install_fonts(&ctx);
        let session = CanvasSession::new(64, 64);
        let (mut row, mut asked) = (Rect::NOTHING, false);
        let press = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        for step in 0..6 {
            // the box's middle 8 + 22 in from the row's right; the name half way along the row
            let at = if on_box { pos2(row.right() - 30.0, row.center().y) } else { row.center() };
            let events = match step {
                2 => vec![Event::PointerMoved(at)],
                3 => vec![press(at, true)],
                4 => vec![press(at, false)],
                _ => Vec::new(),
            };
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(384.0, 200.0))),
                time: Some(f64::from(step) / 60.0),
                events,
                ..RawInput::default()
            };
            let mut output = ctx.clone().run_ui(raw, |ui| {
                row = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), 50.0));
                asked |= background_row(ui, &mut look, &session);
            });
            output.textures_delta.clear();
        }
        (asked, session.background().visible)
    }

    /// A quick 180 point drag on a row of a long list, by touch or mouse.
    fn drag_up_a_row(touch_input: bool) -> (f32, f32) {
        let (ctx, mut look) = (egui::Context::default(), Look::default());
        crate::look::install_fonts(&ctx);
        let session = CanvasSession::new(64, 64);
        for _ in 0..24 {
            session.add_layer();
        }
        let (mut layers, mut colours) = (Layers::default(), Colours::default());
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 800.0));
        let button = Rect::from_min_size(pos2(1000.0, 10.0), vec2(40.0, 40.0));
        let mut step = 0;
        let mut frame = |layers: &mut Layers, events: Vec<Event>| {
            let raw = RawInput {
                screen_rect: Some(screen),
                time: Some(f64::from(step) / 60.0),
                events,
                ..RawInput::default()
            };
            step += 1;
            let mut output = ctx.clone().run_ui(raw, |ui| {
                layers.show(
                    ui.ctx(),
                    &mut look,
                    &session,
                    &mut colours,
                    crate::panel::Hang::Button(button),
                    &mut Vec::new(),
                );
            });
            output.textures_delta.clear();
        };
        for _ in 0..4 {
            frame(&mut layers, Vec::new());
        }
        // a row half way down the list as shown
        let list = layers.list.unwrap();
        let mut rows: Vec<(u64, Rect)> =
            layers.last_rows.iter().filter(|(_, r)| list.contains(r.center())).map(|(id, r)| (*id, *r)).collect();
        rows.sort_by(|a, b| a.1.top().total_cmp(&b.1.top()));
        let (id, row) = rows[rows.len() / 2];
        let touch = |phase, pos| Event::Touch {
            device_id: egui::TouchDeviceId(1),
            id: egui::TouchId(1),
            phase,
            pos,
            force: None,
        };
        let button_at = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let touch_event = |phase, pos| touch_input.then(|| touch(phase, pos));
        // egui-winit delivers a touch together with the pointer it moves.
        let mut at = row.center();
        let mut events = vec![Event::PointerMoved(at), button_at(at, true)];
        events.extend(touch_event(egui::TouchPhase::Start, at));
        frame(&mut layers, events);
        for _ in 0..15 {
            at.y -= 12.0;
            let mut events = vec![Event::PointerMoved(at)];
            events.extend(touch_event(egui::TouchPhase::Move, at));
            frame(&mut layers, events);
        }
        let distance = |layers: &Layers| layers.last_rows.get(&id).map_or(0.0, |after| row.top() - after.top());
        let dragged = distance(&layers);
        let mut events = vec![button_at(at, false)];
        if let Some(end) = touch_event(egui::TouchPhase::End, at) {
            events.extend([end, Event::PointerGone]);
        }
        frame(&mut layers, events);
        for _ in 0..12 {
            frame(&mut layers, Vec::new());
        }
        (dragged, distance(&layers))
    }

    #[test]
    fn a_finger_dragged_up_a_row_scrolls_the_list() {
        let (_, moved) = drag_up_a_row(true);
        assert!(moved > 120.0, "the row moved {moved} points up");
    }

    #[test]
    fn mouse_drag_on_a_layer_row_scrolls_and_coasts_after_release() {
        let (dragged, released) = drag_up_a_row(false);
        assert!(dragged > 120.0, "the list only moved {dragged} points while dragging");
        assert!(released - dragged > 40.0, "the list moved from {dragged} to {released} after release");
    }

    #[test]
    fn the_plus_menu_offers_a_new_layer_then_each_kind_of_layer_beside_its_badge() {
        let curve = menrva_core::BadgeLine { points: vec![0.2, 0.7, 0.4, 0.1, 0.6, 0.9, 0.8, 0.3], curved: true };
        let badge = menrva_core::PluginBadge { lines: vec![curve], dots: vec![0.2, 0.7, 0.8, 0.3] };
        let kind = |key: &str, label: &str, badge| menrva_core::PluginKind {
            key: key.to_owned(),
            label: label.to_owned(),
            badge,
            exports: Vec::new(),
        };
        let kinds = [
            kind("org.example.curves.curve", "Curves", Some(badge.clone())),
            kind("org.example.plain.plain", "Plain", None),
        ];
        // with filter layers offered, Filter Layer last, beside the filter badge
        let with_filters = add_entries(&kinds, true);
        let filter = menrva_core::PluginBadge::filter();
        assert!(
            matches!(with_filters.last(), Some(Entry::Badge(b, menrva_core::message!("Filter Layer"), _)) if *b == filter)
        );
        let entries = add_entries(&kinds, false);
        assert_eq!(entries.len(), 3);
        let first =
            matches!(&entries[0], Entry::Item(icon, menrva_core::message!("Layer"), _) if icon.name == "menunewlayer");
        assert!(first, "a plain layer first, beside the new layer glyph");
        assert!(
            matches!(&entries[1], Entry::Badge(b, menrva_core::message!("Curves"), _) if *b == badge),
            "a kind beside its badge"
        );
        let plug = menrva_core::PluginBadge::plug();
        assert!(
            matches!(&entries[2], Entry::Badge(b, menrva_core::message!("Plain"), _) if *b == plug),
            "a plug when a kind draws none"
        );
        // drawn, a click on the last row picks it
        let (ctx, mut look) = (egui::Context::default(), Look::default());
        crate::look::install_fonts(&ctx);
        let rect = Rect::from_min_size(pos2(20.0, 20.0), vec2(menu::LIBRARY_WIDTH, menu::entries_height(&entries)));
        let at = pos2(rect.center().x, rect.top() + menu::entry_top(&entries, 2) + menu::ITEM_HEIGHT / 2.0);
        let press = |pressed| Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let mut tapped = None;
        for step in 0..6 {
            let events = match step {
                2 => vec![Event::PointerMoved(at)],
                3 => vec![press(true)],
                4 => vec![press(false)],
                _ => Vec::new(),
            };
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 300.0))),
                time: Some(f64::from(step) / 60.0),
                events,
                ..RawInput::default()
            };
            let mut output = ctx.clone().run_ui(raw, |ui| {
                tapped = tapped.or(menu::entries(ui, &mut look, rect, &entries));
            });
            output.textures_delta.clear();
        }
        assert_eq!(tapped, Some(2), "the plain kind's row");
    }

    /// The plugins' actions for the Layers panel are rows under the background's, as on the tablet:
    /// the panel grows to show them (not left below its bottom, to be found only by scrolling), and
    /// a tap on one runs it.
    #[test]
    fn the_plugins_rows_under_the_background_show_in_the_panel_and_run_when_tapped() {
        let (ctx, mut look) = (egui::Context::default(), Look::default());
        crate::look::install_fonts(&ctx);
        let session = CanvasSession::new(64, 64);
        let (mut layers, mut colours) = (Layers::default(), Colours::default());
        let action = |key: &str, label: &str| menrva_core::PluginAction {
            key: key.to_owned(),
            label: label.to_owned(),
            place: menrva_core::PluginPlace::Layers,
        };
        layers.panel_actions = vec![action("p.settings", "Paper"), action("p.views", "Layer view")];
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 800.0));
        let button = Rect::from_min_size(pos2(1000.0, 10.0), vec2(40.0, 40.0));
        let mut step = 0;
        let mut frame = |layers: &mut Layers, events: Vec<Event>| {
            let raw = RawInput {
                screen_rect: Some(screen),
                time: Some(f64::from(step) / 60.0),
                events,
                ..RawInput::default()
            };
            step += 1;
            let mut output = ctx.clone().run_ui(raw, |ui| {
                layers.show(
                    ui.ctx(),
                    &mut look,
                    &session,
                    &mut colours,
                    crate::panel::Hang::Button(button),
                    &mut Vec::new(),
                );
            });
            output.textures_delta.clear();
            output.shapes
        };
        let mut shapes = Vec::new();
        for _ in 0..30 {
            shapes = frame(&mut layers, Vec::new());
        }
        let panel = layers.box_on_window.expect("the panel shows");
        // each row's label drawn whole inside the panel, and not clipped away
        let shown = |label: &str| {
            shapes.iter().find_map(|c| match &c.shape {
                egui::Shape::Text(t) if t.galley.text() == label => {
                    let at = Rect::from_min_size(t.pos, t.galley.size());
                    Some((at, c.clip_rect.contains_rect(at)))
                }
                _ => None,
            })
        };
        let mut middles = Vec::new();
        for label in ["Background color", "Paper", "Layer view"] {
            let (at, whole) = shown(label).unwrap_or_else(|| panic!("{label} drawn"));
            assert!(
                whole && panel.contains_rect(at),
                "{label} at {at:?}, in the panel {panel:?}, not clipped: {whole}"
            );
            middles.push(at.center());
        }
        assert!(middles[0].y < middles[1].y && middles[1].y < middles[2].y, "under the background, in order");
        // Layer view's row tapped: its action runs
        let press = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let at = middles[2];
        frame(&mut layers, vec![Event::PointerMoved(at)]);
        frame(&mut layers, vec![press(at, true)]);
        frame(&mut layers, vec![press(at, false)]);
        assert_eq!(layers.run_action.as_deref(), Some("p.views"));
    }

    #[test]
    fn the_background_row_tapped_asks_for_its_colour_and_its_box_tapped_hides_it() {
        assert_eq!(tap_background_row(false), (true, true), "the row: its colour, still shown");
        assert_eq!(tap_background_row(true), (false, false), "the box: hidden, no colour asked");
    }

    /// The layers panel hung from a button in a 1200 x 800 window, shown a frame at a time, 60 a
    /// second, with the mouse.
    struct PanelRun {
        ctx: egui::Context,
        look: Look,
        session: std::sync::Arc<CanvasSession>,
        layers: Layers,
        colours: Colours,
        step: u32,
    }

    impl PanelRun {
        fn unshown(session: std::sync::Arc<CanvasSession>) -> PanelRun {
            let (ctx, look) = (egui::Context::default(), Look::default());
            crate::look::install_fonts(&ctx);
            let (layers, colours) = (Layers::default(), Colours::default());
            PanelRun { ctx, look, session, layers, colours, step: 0 }
        }

        fn new(session: std::sync::Arc<CanvasSession>) -> PanelRun {
            let mut run = Self::unshown(session);
            for _ in 0..12 {
                run.frame(Vec::new());
            }
            run
        }

        fn frame_output(&mut self, events: Vec<Event>) -> egui::FullOutput {
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 800.0))),
                time: Some(f64::from(self.step) / 60.0),
                events,
                ..RawInput::default()
            };
            self.step += 1;
            let PanelRun { ctx, look, session, layers, colours, .. } = self;
            let button = Rect::from_min_size(pos2(1000.0, 10.0), vec2(40.0, 40.0));
            ctx.clone().run_ui(raw, |ui| {
                layers.show(ui.ctx(), look, session, colours, crate::panel::Hang::Button(button), &mut Vec::new());
            })
        }

        fn frame(&mut self, events: Vec<Event>) {
            let mut output = self.frame_output(events);
            output.textures_delta.clear();
        }

        /// The mouse's button pressed, or let go, at `at`.
        fn button(&mut self, at: Pos2, pressed: bool) {
            let button = PointerButton::Primary;
            self.frame(vec![
                Event::PointerMoved(at),
                Event::PointerButton { pos: at, button, pressed, modifiers: Modifiers::NONE },
            ]);
        }

        /// The mouse moved to `at`, `frames` frames running (held still after the first).
        fn hold(&mut self, at: Pos2, frames: u32) {
            for _ in 0..frames {
                self.frame(vec![Event::PointerMoved(at)]);
            }
        }

        /// A click at `at`, and two frames after it.
        fn tap(&mut self, at: Pos2) {
            self.button(at, true);
            self.button(at, false);
            self.hold(at, 2);
        }

        fn row(&self, id: u64) -> Rect {
            self.layers.last_rows.get(&id).copied().unwrap_or(Rect::NOTHING)
        }

        /// The ids top down, and each one's group.
        fn stack(&self) -> Vec<(u64, Option<u64>)> {
            self.session.layers().iter().map(|l| (l.id, l.parent)).collect()
        }

        fn place(&self) -> Option<RowDrop> {
            self.layers.drag_now.as_ref().map(|n| n.place)
        }
    }

    #[test]
    fn native_model_item_rows_borrow_exact_labels_and_stream_each_set_without_filtered_vectors() {
        use std::fmt::Write;
        // Actual imported sets with distinct identity and duplicate human
        // mesh labels across the sets. Multiple real meshes share each
        // owner; the names deliberately make the former copies substantial.
        let (sets, per_set) = (4, 4);
        let mesh_count = (sets - 1) * per_set + 1;
        let mut obj = String::new();
        for i in 0..mesh_count {
            let x = i * 2;
            writeln!(obj, "v {x} 0 0\nv {} 0 0\nv {x} 1 0", x + 1).unwrap();
        }
        obj.push_str("vt 0 0\nvt 1 0\nvt 0 1\n");
        for i in 0..mesh_count {
            let n = i * 3 + 1;
            writeln!(
                obj,
                "o Shared object name for atlas portion {}\nusemtl Material owner number {}\nf {n}/1 {}/2 {}/3",
                i % per_set,
                i / per_set,
                n + 1,
                n + 2
            )
            .unwrap();
        }
        let session = CanvasSession::open_model(
            obj.into_bytes(),
            "multiple-items.obj".into(),
            Vec::new(),
            "Multiple material owners".into(),
            64,
        )
        .unwrap();
        let model = session.model_info().unwrap();
        assert_eq!(model.texture_sets.len(), sets);
        assert_eq!(model.submeshes.len(), mesh_count);
        for set in 0..sets {
            let expected = if set + 1 == sets { 1 } else { per_set };
            assert_eq!(model.submeshes.iter().filter(|mesh| mesh.texture_set as usize == set).count(), expected);
        }
        assert_eq!(model.submeshes[0].name, model.submeshes[per_set].name);
        session.pick_submesh(0);
        assert_ne!(session.add_layer(), 0);
        let layers = session.layers();
        let shown = layers.iter().collect::<Vec<_>>();

        #[derive(Debug, PartialEq)]
        enum Trace<'a> {
            Set(&'a str, bool),
            Mesh(usize, &'a str, bool, (f32, f32)),
            Layer(u64, (f32, f32), f32, bool),
        }
        fn trace<'a>(items: &'a [Item<'_>]) -> Vec<Trace<'a>> {
            items
                .iter()
                .map(|item| match item {
                    Item::Set { name, first } => Trace::Set(name.as_str(), *first),
                    Item::Mesh { index, name, open, corners } => Trace::Mesh(*index, name.as_str(), *open, *corners),
                    Item::Layer { l, corners, indent, shared } => Trace::Layer(l.id, *corners, *indent, *shared),
                })
                .collect()
        }
        let check_work = |old: ModelItemsWork, new: ModelItemsWork, model: &ModelInfo| {
            let mesh_count = model.submeshes.len();
            let represented = (0..model.texture_sets.len())
                .filter(|&set| model.submeshes.iter().any(|m| m.texture_set as usize == set))
                .count();
            assert_eq!(old.mesh_visits, model.texture_sets.len() * mesh_count);
            assert_eq!(new.mesh_visits, old.mesh_visits);
            assert_eq!(old.filtered_vectors, represented);
            assert_eq!(old.filtered_entries, mesh_count);
            assert!(old.filtered_capacity >= old.filtered_entries);
            assert_eq!(old.cloned_names, represented + mesh_count);
            assert!(old.cloned_name_bytes > old.cloned_names);
            assert_eq!(
                (
                    new.filtered_vectors,
                    new.filtered_entries,
                    new.filtered_capacity,
                    new.cloned_names,
                    new.cloned_name_bytes
                ),
                (0, 0, 0, 0, 0)
            );
        };
        // Empty leading/trailing sets are a metadata-only control; the
        // real imported model remains untouched. Keep the original header
        // "first" flag by actual set position, even if set zero is empty.
        let mut with_empty = model.clone();
        with_empty.texture_sets.insert(0, "Empty first".into());
        with_empty.texture_sets.push("Empty last".into());
        for mesh in &mut with_empty.submeshes {
            mesh.texture_set += 1;
        }
        for info in [&model, &with_empty] {
            for open in std::iter::once(None).chain((0..=info.submeshes.len()).map(Some)) {
                for painted in 0..=info.texture_sets.len() as u32 {
                    for shown in [&shown[..], &shown[..0]] {
                        let mut old_work = ModelItemsWork::default();
                        let mut new_work = ModelItemsWork::default();
                        let old = former_items(shown, Some(info), open, painted, &mut old_work);
                        let new = items(shown, Some(info), open, painted, &mut new_work);
                        assert_eq!(trace(&old), trace(&new));
                        check_work(old_work, new_work, info);
                        for item in &new {
                            match item {
                                Item::Set { name: ItemLabel::Borrowed(name), .. } => {
                                    assert!(info.texture_sets.iter().any(|source| std::ptr::eq(source.as_str(), *name)))
                                }
                                Item::Mesh { index, name: ItemLabel::Borrowed(name), .. } => {
                                    assert!(std::ptr::eq(info.submeshes[*index].name.as_str(), *name))
                                }
                                Item::Layer { l, .. } => assert!(shown.iter().any(|source| std::ptr::eq(*source, *l))),
                                _ => panic!("new painter copied a model label"),
                            }
                        }
                    }
                }
            }
        }
        // Ordinary 2-D rows use the unchanged nonmodel order/shape.
        let mut a = ModelItemsWork::default();
        let mut b = ModelItemsWork::default();
        let former_2d = former_items(&shown, None, Some(0), 0, &mut a);
        let current_2d = items(&shown, None, Some(0), 0, &mut b);
        assert_eq!(trace(&former_2d), trace(&current_2d));
        assert_eq!(a, b);
        assert_eq!(b, ModelItemsWork::default());

        // Compare both exact item builders inside the same native row
        // painter with real current model/part changes, not screenshots
        // synthesized from metadata. Names and rectangles come from actual
        // painted shapes; mesh geometry is compared independently of its
        // context-local texture ID.
        #[derive(Debug, PartialEq)]
        enum Paint {
            Text(Rect, Pos2, String, Vec<String>, egui::Vec2, Color32, Option<Color32>, f32, f32, egui::Stroke),
            Mesh(Rect, Vec<([u32; 2], [u32; 2], [u8; 4])>, Vec<u32>),
            Other(Rect, egui::Shape),
        }
        fn paint(out: &egui::FullOutput) -> Vec<Paint> {
            fn visit(clip: Rect, shape: &egui::Shape, out: &mut Vec<Paint>) {
                match shape {
                    egui::Shape::Vec(shapes) => {
                        for shape in shapes {
                            visit(clip, shape, out);
                        }
                    }
                    egui::Shape::Text(text) => out.push(Paint::Text(
                        clip,
                        text.pos,
                        text.galley.text().to_owned(),
                        text.galley.rows.iter().map(|row| row.row.text()).collect(),
                        text.galley.size(),
                        text.fallback_color,
                        text.override_text_color,
                        text.opacity_factor,
                        text.angle,
                        text.underline,
                    )),
                    egui::Shape::Mesh(mesh) => out.push(Paint::Mesh(
                        clip,
                        mesh.vertices
                            .iter()
                            .map(|v| {
                                (
                                    [v.pos.x.to_bits(), v.pos.y.to_bits()],
                                    [v.uv.x.to_bits(), v.uv.y.to_bits()],
                                    v.color.to_array(),
                                )
                            })
                            .collect(),
                        mesh.indices.clone(),
                    )),
                    shape => out.push(Paint::Other(clip, shape.clone())),
                }
            }
            let mut shapes = Vec::new();
            for item in &out.shapes {
                visit(item.clip_rect, &item.shape, &mut shapes);
            }
            shapes
        }
        let mut former = PanelRun::unshown(std::sync::Arc::clone(&session));
        former.layers.former_model_items = true;
        let mut borrowed = PanelRun::unshown(std::sync::Arc::clone(&session));
        for index in [0, per_set - 1, per_set, 2 * per_set, model.submeshes.len() - 1] {
            session.pick_submesh(index as u32);
            assert_eq!(session.texture_set(), model.submeshes[index].texture_set);
            former.layers.follow_picked_mesh(&session, &mut former.colours);
            borrowed.layers.follow_picked_mesh(&session, &mut borrowed.colours);
            assert_eq!(former.layers.open_mesh, Some(index));
            assert_eq!(borrowed.layers.open_mesh, Some(index));
            let originals = session.layers();
            let edits = session.edits();
            for _ in 0..12 {
                former.frame(Vec::new());
                borrowed.frame(Vec::new());
            }
            for _ in 0..2 {
                let mut old = former.frame_output(Vec::new());
                let mut new = borrowed.frame_output(Vec::new());
                check_work(former.layers.model_items_work, borrowed.layers.model_items_work, &model);
                assert_eq!(former.layers.last_rows, borrowed.layers.last_rows);
                assert_eq!(paint(&old), paint(&new));
                assert!(originals.iter().any(|l| borrowed.row(l.id).is_positive()));
                old.textures_delta.clear();
                new.textures_delta.clear();
            }
            assert_eq!(session.layers(), originals);
            assert_eq!(session.edits(), edits);
            assert_eq!(session.model_info().unwrap(), model);
        }
        // Back to the first visible owner; click an actual second mesh's
        // painted name, not a synthetic row ID or a duplicate name in
        // another texture set.
        session.pick_submesh(0);
        borrowed.layers.follow_picked_mesh(&session, &mut borrowed.colours);
        for _ in 0..8 {
            borrowed.frame(Vec::new());
        }
        let mut out = borrowed.frame_output(Vec::new());
        let name = &model.submeshes[1].name;
        fn visible_name(shape: &egui::Shape, clip: Rect, name: &str) -> Option<Pos2> {
            match shape {
                egui::Shape::Vec(shapes) => shapes.iter().find_map(|s| visible_name(s, clip, name)),
                egui::Shape::Text(text) if text.galley.text() == name => {
                    let at = text.pos + vec2(2.0, text.galley.size().y / 2.0);
                    clip.contains(at).then_some(at)
                }
                _ => None,
            }
        }
        let at = out
            .shapes
            .iter()
            .find_map(|s| visible_name(&s.shape, s.clip_rect, name))
            .expect("actual first-set mesh name");
        out.textures_delta.clear();
        borrowed.tap(at);
        assert_eq!(session.active_submeshes(), [1]);
        assert_eq!(session.texture_set(), 0);
        assert_eq!(borrowed.layers.open_mesh, Some(1));
    }

    #[test]
    fn native_model_material_tray_follows_exact_part_not_duplicate_name_or_layer_id() {
        // Distinct texture-set identities with the same human-readable mesh name
        // and a second mesh in the first texture set sharing its actual layers.
        let obj = b"v -3 -1 0\nv -1 -1 0\nv -2 1 0\n\
                    v -1 -1 0\nv 1 -1 0\nv 0 1 0\n\
                    v 1 -1 0\nv 3 -1 0\nv 2 1 0\n\
                    vt 0 0\nvt 1 0\nvt 0 1\n\
                    o Twin\nusemtl First\nf 1/1 2/2 3/3\n\
                    o Companion\nf 4/1 5/2 6/3\n\
                    o Twin\nusemtl Second\nf 7/1 8/2 9/3\n";
        let s = CanvasSession::open_model(obj.to_vec(), "twins.obj".into(), Vec::new(), "Twins".into(), 64).unwrap();
        let info = s.model_info().unwrap();
        assert_eq!(info.texture_sets, ["First", "Second"]);
        assert_eq!(
            info.submeshes.iter().map(|m| (m.name.as_str(), m.texture_set)).collect::<Vec<_>>(),
            [("Twin", 0), ("Companion", 0), ("Twin", 1)]
        );
        s.pick_submesh(0);
        let base = s.layers().iter().find(|l| l.current).unwrap().id;
        let mut run = PanelRun::new(s);
        run.layers.follow_picked_mesh(&run.session, &mut run.colours);
        assert_eq!(run.layers.open_mesh, Some(0));
        let colour = [0.71, 0.84, 0.63];
        run.colours.hsv = colour;
        run.colours.send(&run.session);
        let rgb = run.session.color();
        run.layers.choose_channel(&run.session, &mut run.colours, 1);
        assert_eq!(run.session.model_channel(), 1);
        let gray = [0.0, 0.0, 0.38];
        run.colours.hsv = gray;
        run.colours.send(&run.session);
        let gray_rgb = run.session.color();
        run.layers.toggle_tray(0, base);
        run.frame(Vec::new());
        assert_eq!(run.layers.tray_for, Some((0, base)));
        assert!(run.row(base).is_positive());

        // A different mesh sharing the same texture owner is not a different layer.
        run.session.pick_submesh(1);
        run.layers.follow_picked_mesh(&run.session, &mut run.colours);
        assert_eq!(run.layers.open_mesh, Some(1));
        assert_eq!(run.layers.tray_for, Some((0, base)));
        assert_eq!(run.session.model_channel(), 1);
        assert_eq!(run.session.color(), gray_rgb);
        assert_eq!(run.colours.hsv, gray);
        run.frame(Vec::new());
        assert!(run.row(base).is_positive());

        // The other "Twin" really has the SAME numeric layer ID in a distinct part.
        // Native viewport selection goes through this core mesh transition before
        // the panel follows it; no old tray or gray brush may be carried across.
        run.session.pick_submesh(2);
        assert_eq!(run.session.active_submeshes(), [2]);
        assert_eq!(run.session.texture_set(), 1);
        assert_eq!(run.session.model_channel(), 0);
        assert_eq!(run.session.layers().iter().find(|l| l.current).unwrap().id, base);
        run.layers.follow_picked_mesh(&run.session, &mut run.colours);
        assert_eq!(run.layers.open_mesh, Some(2));
        assert_eq!(run.layers.tray_for, None);
        assert_eq!(run.colours.hsv, colour);
        assert_eq!(run.session.color(), rgb);
        run.frame(Vec::new());
        assert!(run.row(base).is_positive());
        run.layers.toggle_tray(1, base);
        run.layers.choose_channel(&run.session, &mut run.colours, 1);
        assert_eq!(run.colours.hsv, gray, "ordinary per-channel color memory is retained");
        assert_eq!(run.session.color(), gray_rgb);
        run.session.pick_submesh(0);
        run.layers.follow_picked_mesh(&run.session, &mut run.colours);
        assert_eq!(run.layers.open_mesh, Some(0));
        assert!(run.layers.tray_for.is_none(), "returning does not revive another part's tray");
        assert_eq!(run.colours.hsv, colour);
        assert_eq!(run.session.color(), rgb);
    }

    #[test]
    fn native_quiet_model_row_preserves_channel_owner_marker_and_light_tray() {
        use crate::studio_skin::{self, AppearancePrefs};
        // An actual imported texture-set owner with UVs. The panel needs no
        // GPU raster to demonstrate its state-bearing interface geometry.
        let obj = b"v 0 0 0\nv 1 0 0\nv 0 1 0\nvt 0 0\nvt 1 0\nvt 0 1\nf 1/1 2/2 3/3\n";
        let session =
            CanvasSession::open_model(obj.to_vec(), "sheet.obj".into(), Vec::new(), "Sheet".into(), 64).unwrap();
        let id = session.layers().iter().find(|l| l.current).unwrap().id;
        assert!(session.model_info().is_some());
        session.pick_submesh(0);
        assert_eq!(session.active_submeshes(), vec![0]);
        let mut run = PanelRun::new(session);
        run.layers.follow_picked_mesh(&run.session, &mut run.colours);
        assert!(run.layers.open_mesh.is_some());
        run.layers.toggle_tray(run.session.texture_set(), id);
        fn capture(run: &mut PanelRun) -> Vec<egui::epaint::ClippedShape> {
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200., 800.))),
                time: Some(f64::from(run.step) / 60.),
                ..Default::default()
            };
            run.step += 1;
            let PanelRun { ctx, look, session, layers, colours, .. } = run;
            let button = Rect::from_min_size(pos2(1000., 10.), vec2(40., 40.));
            let mut out = ctx.clone().run_ui(raw, |ui| {
                layers.show(ui.ctx(), look, session, colours, crate::panel::Hang::Button(button), &mut Vec::new());
            });
            out.textures_delta.clear();
            out.shapes
        }
        fn filled(shapes: &[egui::epaint::ClippedShape], rect: Rect, color: Color32) -> bool {
            fn contains(shape: &egui::Shape, rect: Rect, color: Color32) -> bool {
                match shape {
                    egui::Shape::Vec(v) => v.iter().any(|s| contains(s, rect, color)),
                    egui::Shape::Rect(r) => {
                        r.fill == color
                            && (r.rect.min - rect.min).length() < 0.5
                            && (r.rect.max - rect.max).length() < 0.5
                    }
                    _ => false,
                }
            }
            shapes.iter().any(|s| contains(&s.shape, rect, color))
        }
        studio_skin::configure_appearance(&run.ctx, true, true, "3D Texture", None, true, AppearancePrefs::default());
        let skin = studio_skin::current(&run.ctx).unwrap();
        assert!(!run.session.channel_tile_chosen());
        let off = capture(&mut run);
        let row = run.row(id);
        assert!(row.is_positive());
        let cube = Rect::from_center_size(pos2(row.right() - 102., row.center().y), vec2(44., 47.));
        let inner = cube.shrink(3.);
        let marker = Rect::from_center_size(pos2(inner.center().x, inner.bottom() - 2.), vec2(15., 1.5));
        assert!(!filled(&off, marker, skin.accent), "inactive channel cube has no active mark");
        // Actual session owner chooses Color tile (same channel; distinct
        // native selection). Presentation must not turn that choice into a
        // row selection, alter any texture, or erase the active cube state.
        run.session.choose_channel_tile(0);
        assert!(run.session.channel_tile_chosen());
        assert_eq!(run.session.model_channel(), 0);
        let before = run.session.layers();
        let edits = run.session.edits();
        let on = capture(&mut run);
        assert_eq!(run.row(id), row);
        assert!(filled(&on, marker, skin.accent), "actual active material-tile owner keeps its row cue");
        assert_eq!(skin.text, Color32::from_rgb(32, 32, 32));
        let tray = Rect::from_min_size(pos2(row.left(), row.bottom()), vec2(row.width(), TRAY_HEIGHT));
        let inside = tray.shrink(4.);
        let w = (inside.width() - 12.) / 3.;
        let first = Rect::from_min_size(inside.min, vec2(w, inside.height()));
        let second = first.translate(vec2(w + 6., 0.));
        assert!(filled(&on, first, skin.group));
        assert!(
            filled(&on, second, skin.panel),
            "actual unselected tile no longer has dark legacy fill under light text"
        );
        assert!(!filled(&on, second, argb(TILE_FILL)));
        assert_eq!(run.session.layers(), before);
        assert_eq!(run.session.edits(), edits);
        studio_skin::configure_appearance(
            &run.ctx,
            true,
            true,
            "3D Texture",
            None,
            true,
            AppearancePrefs { quiet_layers: false, ..Default::default() },
        );
        let classic = capture(&mut run);
        assert!(!filled(&classic, marker, skin.accent));
        assert!(filled(&classic, first, argb(pc::ACCENT)) && filled(&classic, second, argb(TILE_FILL)));
        assert_eq!(run.session.layers(), before);
        assert_eq!(run.session.edits(), edits);
    }

    #[test]
    fn native_quiet_layer_rows_real_current_picked_mask_and_name_space() {
        use crate::studio_skin::{self, AppearancePrefs, LayerMark};
        let session = CanvasSession::new(64, 64);
        let picked = session.layers().first().unwrap().id;
        assert!(session.rename_layer(picked, "Water and foreground detail".to_owned()));
        let owner = session.add_layer();
        assert_ne!(owner, 0);
        assert!(session.rename_layer(owner, "Distant forms".to_owned()));
        let mask = session.add_mask(owner).unwrap();
        assert!(session.pick_layer(picked));
        let original = session.layers();
        let edits = session.edits();
        assert!(original.iter().any(|l| l.id == mask && l.current && l.parent == Some(owner)));
        assert!(original.iter().any(|l| l.id == picked && l.picked));
        let mut run = PanelRun::new(session);
        fn capture(run: &mut PanelRun) -> Vec<egui::epaint::ClippedShape> {
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200., 800.))),
                time: Some(f64::from(run.step) / 60.),
                ..Default::default()
            };
            run.step += 1;
            let PanelRun { ctx, look, session, layers, colours, .. } = run;
            let button = Rect::from_min_size(pos2(1000., 10.), vec2(40., 40.));
            let mut out = ctx.clone().run_ui(raw, |ui| {
                layers.show(ui.ctx(), look, session, colours, crate::panel::Hang::Button(button), &mut Vec::new());
            });
            out.textures_delta.clear();
            out.shapes
        }
        fn count(shapes: &[egui::epaint::ClippedShape], test: &impl Fn(&egui::Shape) -> bool) -> usize {
            fn visit(s: &egui::Shape, test: &impl Fn(&egui::Shape) -> bool) -> usize {
                match s {
                    egui::Shape::Vec(v) => v.iter().map(|s| visit(s, test)).sum(),
                    _ => usize::from(test(s)),
                }
            }
            shapes.iter().map(|s| visit(&s.shape, test)).sum()
        }
        fn filled(shapes: &[egui::epaint::ClippedShape], row: Rect, ink: Color32) -> bool {
            count(
                shapes,
                &|s| matches!(s,egui::Shape::Rect(r) if r.fill==ink&&(r.rect.min-row.min).length()<0.5&&(r.rect.max-row.max).length()<0.5),
            ) > 0
        }
        fn thumb(shapes: &[egui::epaint::ClippedShape], row: Rect, w: f32, h: f32) -> bool {
            count(
                shapes,
                &|s| matches!(s,egui::Shape::Rect(r) if (r.rect.width()-w).abs()<0.5&&(r.rect.height()-h).abs()<0.5&&row.expand(0.5).contains_rect(r.rect)),
            ) > 0
        }
        let before = capture(&mut run);
        let positions = [run.row(mask), run.row(owner), run.row(picked)];
        assert!(filled(&before, positions[0], argb(pc::ACCENT)));
        assert!(thumb(&before, positions[2], 93., 61.));
        studio_skin::configure_appearance(&run.ctx, true, false, "Studio", None, true, AppearancePrefs::default());
        let active = capture(&mut run);
        for (i, mark) in [LayerMark::Current, LayerMark::Related, LayerMark::Picked].into_iter().enumerate() {
            let q = studio_skin::layer_treatment(&run.ctx, mark).unwrap();
            assert!(filled(&active, positions[i], q.fill), "actual semantic row {mark:?}");
            assert!(!filled(&active, positions[i], argb(pc::ACCENT)));
        }
        let markers = |row: Rect| {
            count(&active, &|s| match s {
                egui::Shape::LineSegment { points, .. } => {
                    points.iter().all(|p| row.contains(*p) && p.x >= row.right() - 10.)
                }
                _ => false,
            })
        };
        assert_eq!([markers(positions[0]), markers(positions[1]), markers(positions[2])], [1, 1, 2]);
        assert!(thumb(&active, positions[2], 72., 48.));
        assert!(
            thumb(&active, positions[0], 72., 61.) && thumb(&active, positions[1], 72., 61.),
            "actual mask-owner height stays joined"
        );
        assert_eq!([run.row(mask), run.row(owner), run.row(picked)], positions, "no change to drag/hit row geometry");
        assert_eq!(run.session.layers(), original);
        assert_eq!(run.session.edits(), edits);
        let classic = AppearancePrefs { quiet_layers: false, compact_names: false, ..Default::default() };
        studio_skin::configure_appearance(&run.ctx, true, false, "Studio", None, true, classic);
        let overridden = capture(&mut run);
        assert!(filled(&overridden, positions[0], argb(pc::ACCENT)));
        assert!(thumb(&overridden, positions[2], 93., 61.));
        studio_skin::configure_appearance(&run.ctx, true, false, "Studio", None, true, AppearancePrefs::default());
        let _ = capture(&mut run);
        run.tap(run.row(picked).center());
        assert!(
            run.session.layers().iter().any(|l| l.id == picked && l.current),
            "actual native row click still selects the picked layer"
        );
    }

    /// Top down: x, a closed group (c, b), z. Then x's row dragged with a mouse until its middle is
    /// `into` the way down the group's row (0 its top, 1 its bottom), held there `hold` frames, and
    /// let go. Returns the group x ends up in, the ids top down, and the group's id.
    fn drag_by_a_closed_group(into: f32, hold: u32) -> (Option<u64>, Vec<u64>, u64) {
        let session = CanvasSession::new(64, 64);
        session.add_layer();
        let c = session.add_layer();
        let group = session.combine_down(c).unwrap();
        session.select_layer(group);
        let x = session.add_layer();
        session.set_group_collapsed(group, true);
        let mut run = PanelRun::new(session);
        let (from, to) = (run.row(x), run.row(group));
        assert!(to.height() > GROUP_HEIGHT + 30.0, "a closed group's row is taller: {to:?}");
        let mut at = from.center();
        run.button(at, true);
        let goal = to.top() + to.height() * into;
        for _ in 0..20 {
            at.y += (goal - from.center().y) / 20.0;
            run.hold(at, 1);
        }
        run.hold(at, hold + 1);
        run.button(at, false);
        run.hold(at, 2);
        let after = run.session.layers();
        let parent = after.iter().find(|l| l.id == x).and_then(|l| l.parent);
        (parent, after.iter().map(|l| l.id).collect(), group)
    }

    #[test]
    fn a_row_let_go_under_a_closed_group_stays_out_of_it_and_held_onto_it_goes_in() {
        let (parent, order, group) = drag_by_a_closed_group(0.75, 0);
        assert_eq!(parent, None, "under the group's middle: out of it, under it ({order:?})");
        assert_eq!(order.iter().position(|id| *id == group), Some(0));
        // left there a while: the group stood aside, so it waited in the gap, and goes in no group
        let (parent, order, group) = drag_by_a_closed_group(0.75, 42);
        assert_eq!(parent, None, "waiting in the gap: out of it ({order:?})");
        assert_eq!(order.iter().position(|id| *id == group), Some(0));
        // held still over the middle of the group's row, as it shows: in it
        let (parent, order, group) = drag_by_a_closed_group(0.35, 42);
        assert_eq!(parent, Some(group), "held over its row: in it ({order:?})");
    }

    /// Top down: four layers, d c b a.
    fn four_layers() -> (PanelRun, [u64; 4]) {
        let session = CanvasSession::new(64, 64);
        let a = session.layers().first().map(|l| l.id).unwrap_or_default();
        let b = session.add_layer();
        let c = session.add_layer();
        let d = session.add_layer();
        (PanelRun::new(session), [d, c, b, a])
    }

    #[test]
    fn a_row_dragged_slowly_by_the_mouse_stays_under_it_and_rests_in_its_gaps_without_grouping() {
        let (mut run, [d, c, b, a]) = four_layers();
        let start = run.row(d);
        let origin = start.center();
        run.button(origin, true);
        // down at 30 points a second until its middle is past b's, resting a second each time the
        // gap moves
        let goal = run.row(b).center().y + 10.0;
        let (mut y, mut gap, mut rests) = (origin.y, Vec::new(), 0);
        while y < goal {
            y += 0.5;
            run.hold(pos2(origin.x, y), 1);
            // (a mouse's press moves its row once it has gone a little way)
            let Some(now) = run.layers.drag_now.clone() else {
                assert!(y - origin.y < SLOP + 2.0, "at {y}");
                continue;
            };
            // drawn under the pointer every frame, wherever the list lays it
            let drawn = run.layers.dragged_drawn.unwrap_or(Rect::NOTHING);
            assert!((drawn.top() - (start.top() + y - origin.y)).abs() < 1e-3, "at {y}: {drawn:?} from {start:?}");
            assert!(!matches!(now.place, RowDrop::Onto { .. }), "at {y}: {now:?}");
            if now.aside != gap {
                gap = now.aside.clone();
                for _ in 0..60 {
                    run.hold(pos2(origin.x, y), 1);
                    let rest = run.layers.drag_now.clone().unwrap();
                    assert_eq!((rest.place, &rest.aside), (now.place, &now.aside), "resting at {y}");
                }
                rests += 1;
            }
        }
        assert_eq!((run.place(), rests), (Some(RowDrop::Above { target: a }), 2), "under c, then under b");
        run.button(pos2(origin.x, y), false);
        run.hold(pos2(origin.x, y), 2);
        assert_eq!(run.stack(), [(c, None), (b, None), (d, None), (a, None)]);
    }

    #[test]
    fn a_row_held_still_over_another_by_the_mouse_is_outlined_and_goes_onto_it_the_rows_staying() {
        let (mut run, [d, c, ..]) = four_layers();
        let origin = run.row(d).center();
        run.button(origin, true);
        // into c's upper half, past its top quarter (the gap stays where d was), then held there
        let over_c = pos2(origin.x, run.row(c).top() + run.row(c).height() * 0.35);
        for k in 1..=10 {
            run.hold(origin + (over_c - origin) * (k as f32 / 10.0), 1);
        }
        assert_eq!(run.place(), Some(RowDrop::Above { target: c }));
        run.hold(over_c, 28);
        assert_eq!(run.place(), Some(RowDrop::Above { target: c }), "not yet");
        run.hold(over_c, 3);
        let now = run.layers.drag_now.clone().unwrap();
        assert_eq!((now.place, now.aside), (RowDrop::Onto { target: c }, Vec::new()));
        run.button(over_c, false);
        run.hold(over_c, 2);
        let stack = run.session.layers();
        let group = stack.iter().find(|l| l.id == c).and_then(|l| l.parent);
        assert!(group.is_some() && stack.iter().find(|l| l.id == d).and_then(|l| l.parent) == group);
    }

    type ThumbnailTexels = ([usize; 2], Vec<Color32>);

    // The panel alone cannot present queued canvas operations. Finish setup through
    // the real canvas owner before testing idle thumbnail admission.
    fn present_setup(session: &CanvasSession, gpu: &menrva_gpu::Gpu) {
        if session.desktop_thumbnail_work_allowed() {
            return;
        }
        use menrva_gpu::wgpu;
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("native layer setup completion"),
            size: wgpu::Extent3d { width: 200, height: 200, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let view = target.create_view(&Default::default());
        let until = Instant::now() + std::time::Duration::from_secs(30);
        while !session.desktop_thumbnail_work_allowed() && Instant::now() < until {
            session.draw(&view, format, (200, 200), menrva_engine::profile::Profile::Srgb, Instant::now());
            gpu.flush();
        }
        assert!(session.desktop_thumbnail_work_allowed());
    }

    struct PanelTextures {
        set: HashMap<egui::TextureId, Vec<egui::epaint::ImageDelta>>,
        free: HashSet<egui::TextureId>,
    }

    struct PanelReceipt {
        textures_delta: PanelTextures,
        output: egui::FullOutput,
    }

    fn panel_receipt(run: &mut PanelRun) -> PanelReceipt {
        let mut output = run.frame_output(Vec::new());
        let set = std::mem::take(&mut output.textures_delta.set)
            .into_iter()
            .map(|(id, deltas)| (id, deltas.into_vec()))
            .collect();
        let free = std::mem::take(&mut output.textures_delta.free).into_iter().collect();
        assert!(output.textures_delta.is_empty());
        PanelReceipt { textures_delta: PanelTextures { set, free }, output }
    }

    fn version_frame(run: &mut PanelRun) -> (PanelReceipt, VersionMapWork) {
        let output = panel_receipt(run);
        let work = std::mem::take(&mut run.layers.version_work);
        (output, work)
    }

    fn thumbnail_receipts(
        run: &PanelRun,
        output: &PanelReceipt,
        wanted: [u64; 2],
        images: &mut HashMap<u64, ThumbnailTexels>,
    ) {
        thumbnail_receipts_from(run, |id| output.textures_delta.set.get(&id).map(Vec::as_slice), wanted, images);
    }

    fn thumbnail_receipts_from<'a>(
        run: &PanelRun,
        uploads: impl Fn(egui::TextureId) -> Option<&'a [egui::epaint::ImageDelta]>,
        wanted: [u64; 2],
        images: &mut HashMap<u64, ThumbnailTexels>,
    ) {
        for id in wanted {
            let Some((_, texture)) = run.layers.thumbnails.get(&id) else { continue };
            let Some(deltas) = uploads(texture.id()) else { continue };
            assert_eq!(deltas.len(), 1);
            assert!(deltas[0].is_whole());
            assert_eq!(deltas[0].options, TextureOptions::NEAREST);
            let egui::ImageData::Color(image) = &deltas[0].image;
            images.insert(id, (image.size, image.pixels.clone()));
        }
    }

    fn actual_thumbnail_texels(session: &CanvasSession, id: u64) -> ThumbnailTexels {
        let t = session.layer_thumbnail(id, THUMB_SIDE).expect("native thumbnail source");
        let image = egui::ColorImage::from_rgba_premultiplied([t.width as usize, t.height as usize], &t.rgba);
        (image.size, image.pixels)
    }

    type ThumbnailMesh = (Rect, Vec<([u32; 2], [u32; 2], [u8; 4])>, Vec<u32>);

    fn thumbnail_meshes(output: &egui::FullOutput, id: egui::TextureId) -> Vec<ThumbnailMesh> {
        fn collect(s: &egui::Shape, clip: Rect, id: egui::TextureId, out: &mut Vec<ThumbnailMesh>) {
            match s {
                egui::Shape::Vec(all) => {
                    for s in all {
                        collect(s, clip, id, out);
                    }
                }
                egui::Shape::Mesh(mesh) if mesh.texture_id == id => {
                    let vertices = mesh
                        .vertices
                        .iter()
                        .map(|v| {
                            (
                                [v.pos.x.to_bits(), v.pos.y.to_bits()],
                                [v.uv.x.to_bits(), v.uv.y.to_bits()],
                                v.color.to_array(),
                            )
                        })
                        .collect();
                    out.push((clip, vertices, mesh.indices.clone()));
                }
                _ => {}
            }
        }
        let mut found = Vec::new();
        for s in &output.shapes {
            collect(&s.shape, s.clip_rect, id, &mut found);
        }
        found
    }

    #[test]
    fn native_closed_group_miniatures_borrow_actual_rows_without_reclone_and_keep_geometry() {
        let gpu = menrva_gpu::Gpu::headless().expect("native miniature thumbnail GPU");
        let session = CanvasSession::new(32, 32);
        let mut ids = vec![session.layers()[0].id];
        for _ in 1..24 {
            let id = session.add_layer();
            assert_ne!(id, 0);
            ids.push(id);
        }
        for (n, &id) in ids.iter().enumerate() {
            assert!(session.rename_layer(id, format!("Actual nested miniature artwork row {n}")));
        }
        session.use_gpu(gpu.clone());
        session.show_in(200, 200);
        let closed_inner = session.combine_down(ids[23]).unwrap();
        let open_inner = session.combine_down(ids[18]).unwrap();
        let owner = ids[21];
        let picked = ids[20];
        assert!(session.select_layer(owner));
        session.set_color(0.82, 0.26, 0.17);
        assert!(session.fill_layer(owner));
        let mask = session.add_mask(owner).unwrap();
        assert!(session.set_layer_alpha_lock(owner, true));
        assert!(session.select_layer(picked));
        session.set_color(0.13, 0.54, 0.94);
        assert!(session.fill_layer(picked));
        assert!(session.set_layer_visible(picked, false));
        assert!(session.set_layer_locked(picked, true));
        // Group all actual root units, including the two nested groups.
        assert!(session.select_layer(closed_inner));
        for row in session.layers().iter().filter(|l| l.parent.is_none() && l.id != closed_inner) {
            assert!(session.pick_layer(row.id));
        }
        let outer = session.group_picked();
        assert_ne!(outer, 0);
        assert!(session.set_group_collapsed(closed_inner, true));
        assert!(session.set_group_collapsed(open_inner, false));
        assert!(session.set_group_collapsed(outer, true));
        assert!(session.select_layer(owner));
        assert!(session.pick_layer(picked));
        // The layer edits above are queued canvas operations, not submitted GPU
        // writes. PanelRun only draws UI, so give the genuine canvas owner its
        // normal rendering opportunity before observing the thumbnail budget.
        use menrva_gpu::wgpu;
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("native closed group miniature owner completion"),
            size: wgpu::Extent3d { width: 200, height: 200, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let view = target.create_view(&Default::default());
        let rows_before = session.layers();
        let until = Instant::now() + std::time::Duration::from_secs(30);
        loop {
            session.draw(&view, format, (200, 200), menrva_engine::profile::Profile::Srgb, Instant::now());
            gpu.flush();
            if session.desktop_thumbnail_work_allowed() || Instant::now() >= until {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(session.layers(), rows_before);
        let originals = session.layers();
        let edits = session.edits();
        assert!(session.desktop_thumbnail_work_allowed());

        // Ordered ancestry independently checked using actual layer IDs.
        let contents = closed_contents(&originals, |l| l);
        let outer_rows = &contents[&outer];
        let expected_order = originals
            .iter()
            .filter(|l| l.id != outer && ![ids[23], ids[22]].contains(&l.id))
            .map(|l| l.id)
            .collect::<Vec<_>>();
        assert_eq!(outer_rows.iter().map(|(l, _)| l.id).collect::<Vec<_>>(), expected_order);
        assert_eq!(outer_rows[0].0.id, closed_inner);
        let row_depth = |id| outer_rows.iter().find(|(l, _)| l.id == id).unwrap().1;
        assert_eq!((row_depth(owner), row_depth(mask), row_depth(closed_inner), row_depth(open_inner)), (0, 0, 0, 0));
        assert_eq!((row_depth(ids[18]), row_depth(ids[17])), (1, 1));
        assert_eq!(contents[&closed_inner].iter().map(|(l, _)| l.id).collect::<Vec<_>>(), [ids[23], ids[22]]);
        assert!(!contents.contains_key(&open_inner));
        // Every admitted record is an actual reference into that snapshot.
        for rows in contents.values() {
            for &(l, _) in rows {
                assert!(std::ptr::eq(l, originals.iter().find(|original| original.id == l.id).unwrap()));
            }
        }
        assert!(std::mem::size_of::<(&LayerInfo, u32)>() < std::mem::size_of::<(LayerInfo, u32)>());
        let prepared: usize = contents.values().map(Vec::len).sum();
        let outer_count = outer_rows.len();
        assert_eq!((prepared, outer_count), (27, 25));

        let mut former = PanelRun::unshown(std::sync::Arc::clone(&session));
        former.layers.former_closed_contents = true;
        let mut borrowed = PanelRun::unshown(std::sync::Arc::clone(&session));
        let wanted = [mask, owner];
        let (mut old_images, mut new_images) = (HashMap::new(), HashMap::new());
        let mut texture_frames = Vec::new();
        let frame = |run: &mut PanelRun, events| {
            let mut output = run.frame_output(events);
            let uploads = std::mem::take(&mut output.textures_delta.set);
            let frees = std::mem::take(&mut output.textures_delta.free);
            assert!(output.textures_delta.is_empty());
            (
                output,
                (uploads, frees),
                std::mem::take(&mut run.layers.closed_contents_work),
                std::mem::take(&mut run.layers.miniature_trace),
            )
        };
        for _ in 0..16 {
            let (_, old, _, _) = frame(&mut former, Vec::new());
            let (_, new, _, _) = frame(&mut borrowed, Vec::new());
            thumbnail_receipts_from(&former, |id| old.0.get(&id).map(|d| d.as_slice()), wanted, &mut old_images);
            thumbnail_receipts_from(&borrowed, |id| new.0.get(&id).map(|d| d.as_slice()), wanted, &mut new_images);
            texture_frames.extend([old, new]);
        }
        for id in wanted {
            let exact = actual_thumbnail_texels(&session, id);
            assert_eq!(old_images.get(&id), Some(&exact));
            assert_eq!(new_images.get(&id), Some(&exact));
        }
        let old_ids = wanted.map(|id| former.layers.thumbnails[&id].1.id());
        let new_ids = wanted.map(|id| borrowed.layers.thumbnails[&id].1.id());
        for _ in 0..6 {
            let (old, old_receipts, old_work, old_trace) = frame(&mut former, Vec::new());
            let (new, new_receipts, new_work, new_trace) = frame(&mut borrowed, Vec::new());
            assert!(former.layers.thumb_frame.ready && borrowed.layers.thumb_frame.ready);
            assert_eq!(old_work.prepared, prepared);
            assert_eq!(old_work.prepared_clones, prepared);
            assert_eq!(old_work.draw_vectors, 1);
            assert_eq!(old_work.draw_clones, outer_count);
            assert!(old_work.cloned_name_bytes > 1000);
            assert_eq!(new_work.prepared, prepared);
            assert_eq!(
                (new_work.prepared_clones, new_work.draw_vectors, new_work.draw_clones, new_work.cloned_name_bytes),
                (0, 0, 0, 0)
            );
            assert_eq!(new_work.painted, old_work.painted);
            assert!(new_work.painted >= 4 && new_work.painted < outer_count, "most cloned rows were never painted");
            assert_eq!(new_trace, old_trace, "same miniature depth, order, hit geometry and selection/visibility");
            assert!(new_trace.iter().any(|row| row.0 == owner && row.3));
            assert!(new_trace.iter().any(|row| row.0 == picked && row.4 && !row.5));
            assert_eq!(former.layers.last_rows, borrowed.layers.last_rows);
            assert_eq!(former.layers.thumb_frame.attempted, 0);
            assert_eq!(borrowed.layers.thumb_frame.attempted, 0);
            for (a, b) in old_ids.into_iter().zip(new_ids) {
                assert!(!old_receipts.0.contains_key(&a) && !new_receipts.0.contains_key(&b));
                let old_mesh = thumbnail_meshes(&old, a);
                assert!(!old_mesh.is_empty());
                assert_eq!(thumbnail_meshes(&new, b), old_mesh);
            }
            texture_frames.extend([old_receipts, new_receipts]);
        }
        assert_eq!(session.layers(), originals);
        assert_eq!(session.edits(), edits);
        // A miniature is paint only: a real tap belongs to the ordinary
        // outer group, never to a hidden child. The fold's existing actual
        // hit rectangle still opens only that group.
        let row = borrowed.row(outer);
        assert!(row.is_positive());
        assert_eq!(borrowed.row(owner), Rect::NOTHING);
        let mut tap = |run: &mut PanelRun, at: Pos2| {
            for pressed in [true, false] {
                let (_, receipts, _, _) = frame(
                    run,
                    vec![
                        Event::PointerMoved(at),
                        Event::PointerButton {
                            pos: at,
                            button: PointerButton::Primary,
                            pressed,
                            modifiers: Modifiers::NONE,
                        },
                    ],
                );
                texture_frames.push(receipts);
            }
            for _ in 0..2 {
                let (_, receipts, _, _) = frame(run, vec![Event::PointerMoved(at)]);
                texture_frames.push(receipts);
            }
        };
        tap(&mut borrowed, pos2(row.left() + 25.0, row.center().y));
        assert!(session.layers().iter().any(|l| l.id == outer && l.current));
        let row = borrowed.row(outer);
        tap(&mut borrowed, pos2(row.right() - 66.0, row.center().y));
        for _ in 0..12 {
            let (_, receipts, _, _) = frame(&mut borrowed, Vec::new());
            texture_frames.push(receipts);
        }
        assert_eq!(texture_frames.len(), 64);
        let after = session.layers();
        assert!(after.iter().any(|l| l.id == outer && !l.collapsed));
        assert!(after.iter().any(|l| l.id == closed_inner && l.collapsed));
        assert!(borrowed.row(owner).is_positive());
        assert_eq!(borrowed.row(ids[23]), Rect::NOTHING);
        assert_eq!(gpu.errors(), 0);
    }

    #[test]
    fn native_layer_mask_membership_index_keeps_exact_rows_and_bounds_snapshot_visits() {
        const COUNT: usize = 128;
        let gpu = menrva_gpu::Gpu::headless().expect("native mask membership thumbnails");
        let session = CanvasSession::new(32, 32);
        let mut ids = vec![session.layers()[0].id];
        for _ in 1..COUNT {
            let id = session.add_layer();
            assert_ne!(id, 0);
            ids.push(id);
        }
        let owner = ids[COUNT - 1];
        let other = ids[COUNT - 2];
        session.use_gpu(gpu.clone());
        session.show_in(200, 200);
        assert!(session.select_layer(owner));
        session.set_color(0.73, 0.18, 0.51);
        assert!(session.fill_layer(owner));
        assert!(session.set_layer_alpha_lock(owner, true));
        gpu.flush();
        present_setup(&session, &gpu);
        assert!(session.desktop_thumbnail_work_allowed());
        let mut former = PanelRun::unshown(std::sync::Arc::clone(&session));
        former.layers.former_mask_membership = true;
        let mut indexed = PanelRun::unshown(std::sync::Arc::clone(&session));
        let capture = |run: &mut PanelRun| {
            let output = panel_receipt(run);
            (output, run.layers.mask_membership_work)
        };
        let work = |old: MaskMembershipWork, new: MaskMembershipWork, rows, owners| {
            assert_eq!(
                (old.indexed_rows, old.owners, old.capacity, old.index_queries, old.empty_queries),
                (0, 0, 0, 0, 0)
            );
            assert_eq!(old.queries, new.queries);
            assert_eq!(new.indexed_rows, rows);
            assert_eq!(new.owners, owners);
            assert_eq!(new.index_queries, new.queries);
            assert_eq!(new.scan_visits, 0);
            if owners == 0 {
                assert_eq!(new.capacity, 0);
                assert_eq!(new.empty_queries, new.queries);
                assert_eq!(old.scan_visits, old.queries * rows);
            } else {
                assert!(new.capacity >= owners);
                assert_eq!(new.empty_queries, 0);
                assert!(old.scan_visits > old.queries);
            }
        };
        for _ in 0..8 {
            former.frame(Vec::new());
            indexed.frame(Vec::new());
        }
        let original = session.layers();
        let edits = session.edits();
        for _ in 0..3 {
            let (_, old) = capture(&mut former);
            let (_, new) = capture(&mut indexed);
            work(old, new, COUNT, 0);
            // Both panel height passes and every RowLook call really used
            // the former scan; there were no masks to short-circuit it.
            assert_eq!(old.queries, 3 * COUNT);
            assert_eq!(old.scan_visits, 3 * COUNT * COUNT);
            assert_eq!(former.layers.last_rows, indexed.layers.last_rows);
            assert_eq!(indexed.row(owner).height(), ROW_HEIGHT);
            assert_eq!(indexed.row(other).height(), ROW_HEIGHT);
        }
        assert_eq!(session.layers(), original);
        assert_eq!(session.edits(), edits);

        // Actual visible pair, plus a hidden pair inside an actual closed
        // group. Ordinary membership uses the full snapshot (not just
        // shown rows), while group miniatures keep their own former painter.
        let mask = session.add_mask(owner).unwrap();
        let nested_owner = ids[COUNT - 4];
        let group = session.combine_down(ids[COUNT - 3]).unwrap();
        let nested_mask = session.add_mask(nested_owner).unwrap();
        assert!(session.set_group_collapsed(group, true));
        assert!(session.select_layer(mask));
        assert!(session.set_layer_visible(mask, false));
        gpu.flush();
        present_setup(&session, &gpu);
        assert!(session.desktop_thumbnail_work_allowed());
        let paired = session.layers();
        let edits = session.edits();
        assert_eq!(paired.len(), COUNT + 3);
        assert!(paired.iter().any(|l| l.id == mask && l.current && !l.visible && l.parent == Some(owner)));
        assert!(paired.iter().any(|l| l.id == nested_mask && l.parent == Some(nested_owner)));
        // Force actual native readback of the existing owner and new mask
        // in both panels, using the same ordinary thumbnail pipeline.
        former.layers.thumbnails.remove(&owner);
        indexed.layers.thumbnails.remove(&owner);
        let wanted = [mask, owner];
        let (mut old_images, mut new_images) = (HashMap::new(), HashMap::new());
        for _ in 0..16 {
            let (old, old_work) = capture(&mut former);
            let (new, new_work) = capture(&mut indexed);
            work(old_work, new_work, paired.len(), 2);
            assert_eq!(former.layers.last_rows, indexed.layers.last_rows);
            thumbnail_receipts(&former, &old, wanted, &mut old_images);
            thumbnail_receipts(&indexed, &new, wanted, &mut new_images);
        }
        for id in wanted {
            let source = actual_thumbnail_texels(&session, id);
            assert_eq!(old_images.get(&id), Some(&source));
            assert_eq!(new_images.get(&id), Some(&source));
            assert_eq!(former.row(id).height(), MASKED_ROW_HEIGHT);
            assert_eq!(indexed.row(id).height(), MASKED_ROW_HEIGHT);
        }
        assert_eq!(indexed.row(other).height(), ROW_HEIGHT);
        assert_eq!(indexed.row(nested_owner), Rect::NOTHING);
        assert_eq!(indexed.row(nested_mask), Rect::NOTHING);
        let old_texture = wanted.map(|id| former.layers.thumbnails[&id].1.id());
        let new_texture = wanted.map(|id| indexed.layers.thumbnails[&id].1.id());
        for _ in 0..3 {
            let (old, old_work) = capture(&mut former);
            let (new, new_work) = capture(&mut indexed);
            work(old_work, new_work, paired.len(), 2);
            assert_eq!(former.layers.last_rows, indexed.layers.last_rows);
            for (a, b) in old_texture.into_iter().zip(new_texture) {
                let old_mesh = thumbnail_meshes(&old.output, a);
                assert!(!old_mesh.is_empty());
                assert_eq!(thumbnail_meshes(&new.output, b), old_mesh);
            }
        }
        assert_eq!(session.layers(), paired);
        assert_eq!(session.edits(), edits);
        // Real row tap still chooses the paint owner, never its mask.
        indexed.tap(indexed.row(owner).center());
        assert!(session.layers().iter().any(|l| l.id == owner && l.current));

        // The index is the present immutable snapshot, not retained across
        // mask removal, nested-group mutation or a changed layer count.
        assert!(session.delete_layer(mask));
        gpu.flush();
        present_setup(&session, &gpu);
        let (_, old) = capture(&mut former);
        let (_, new) = capture(&mut indexed);
        work(old, new, paired.len() - 1, 1);
        assert_eq!(former.layers.last_rows, indexed.layers.last_rows);
        assert_eq!(indexed.row(mask), Rect::NOTHING);
        assert_eq!(indexed.row(owner).height(), ROW_HEIGHT);
        assert!(session.delete_layer(nested_mask));
        gpu.flush();
        present_setup(&session, &gpu);
        let (_, old) = capture(&mut former);
        let (_, new) = capture(&mut indexed);
        work(old, new, paired.len() - 2, 0);
        assert_eq!(former.layers.last_rows, indexed.layers.last_rows);
        assert_eq!(indexed.row(owner).height(), ROW_HEIGHT);
        assert_eq!(gpu.errors(), 0);
    }

    #[test]
    fn native_layer_thumbnail_version_map_reuses_warm_256_layer_capacity_and_exact_rows() {
        const COUNT: usize = 256;
        let gpu = menrva_gpu::Gpu::headless().expect("native thumbnail GPU required");
        let session = CanvasSession::new(32, 32);
        let first = session.layers()[0].id;
        for _ in 1..COUNT {
            assert_ne!(session.add_layer(), 0, "native layer admission");
        }
        // Put the first ID on a visible top row, to test the same numeric ID when another
        // artwork is opened later. No synthetic LayerVersion or thumbnail is injected.
        assert!(session.move_layer(first, (COUNT - 1) as u32));
        let rows = session.layers();
        assert_eq!(rows.len(), COUNT);
        assert_eq!(rows[0].id, first);
        let second = rows[1].id;
        let wanted = [first, second];
        session.use_gpu(gpu.clone());
        session.show_in(200, 200);
        assert!(session.select_layer(first));
        session.set_color(0.85, 0.13, 0.21);
        assert!(session.fill_layer(first));
        assert!(session.select_layer(second));
        session.set_color(0.17, 0.26, 0.91);
        assert!(session.fill_layer(second));
        assert!(session.select_layer(first));
        assert!(session.pick_layer(second));
        session.set_color(0.06, 0.88, 0.21);
        present_setup(&session, &gpu);
        let originals = session.layers();
        let edits = session.edits();
        assert!(originals[0].current && originals[1].picked);
        let expected: HashMap<_, _> = session.layer_versions().into_iter().map(|v| (v.id, v.version)).collect();
        assert_eq!(expected.len(), COUNT);
        gpu.flush();
        assert!(session.desktop_thumbnail_work_allowed());

        // Run both actual paths against the same native document in independent native panel
        // contexts, with identical row/texture code and frame budgets. The legacy test flag
        // changes only the two former map expressions.
        let mut former = PanelRun::unshown(std::sync::Arc::clone(&session));
        former.layers.former_thumbnail_versions = true;
        let mut reused = PanelRun::unshown(std::sync::Arc::clone(&session));
        let (mut old_images, mut new_images) = (HashMap::new(), HashMap::new());
        let mut retained_capacity = 0;
        for step in 0..12 {
            let (old, old_work) = version_frame(&mut former);
            let (new, new_work) = version_frame(&mut reused);
            assert!(former.layers.thumb_frame.ready && reused.layers.thumb_frame.ready);
            assert_eq!(former.layers.thumb_frame.versions, expected);
            assert_eq!(reused.layers.thumb_frame.versions, expected);
            assert_eq!(old_work.snapshots, 1);
            assert_eq!(new_work.snapshots, 1);
            assert_eq!(old_work.entries_loaded, COUNT);
            assert_eq!(new_work.entries_loaded, COUNT);
            assert_eq!(old_work.replacements, 1);
            assert!(old_work.replacement_capacity >= COUNT);
            assert!(old_work.clones >= 1);
            assert_eq!(old_work.cloned_entries, old_work.clones * COUNT);
            assert!(old_work.cloned_capacity >= old_work.cloned_entries);
            assert_eq!(
                (
                    new_work.replacements,
                    new_work.replacement_capacity,
                    new_work.clones,
                    new_work.cloned_entries,
                    new_work.cloned_capacity
                ),
                (0, 0, 0, 0, 0)
            );
            assert!(new_work.row_lookups >= COUNT);
            assert_eq!(new_work.row_values, new_work.row_lookups);
            assert_eq!(old_work.row_values, old_work.row_lookups);
            assert_eq!(former.layers.last_rows, reused.layers.last_rows);
            if step == 0 {
                assert_eq!(new_work.capacity_before, 0);
                assert_eq!(new_work.growths, 1);
                retained_capacity = new_work.capacity_after;
                assert!(retained_capacity >= COUNT);
            } else {
                assert_eq!(
                    (new_work.capacity_before, new_work.capacity_after, new_work.growths),
                    (retained_capacity, retained_capacity, 0)
                );
            }
            assert!(former.layers.thumb_frame.attempted <= THUMBS_A_FRAME);
            assert!(reused.layers.thumb_frame.attempted <= THUMBS_A_FRAME);
            thumbnail_receipts(&former, &old, wanted, &mut old_images);
            thumbnail_receipts(&reused, &new, wanted, &mut new_images);
        }
        // The two actual visible textures were uploaded with the unchanged native source and
        // sampling path; compare every premultiplied RGBA texel with an independent native read.
        for id in wanted {
            assert_eq!(old_images.get(&id), Some(&actual_thumbnail_texels(&session, id)));
            assert_eq!(new_images.get(&id), old_images.get(&id));
            assert!(former.layers.list.unwrap().contains(former.row(id).center()));
            assert!(reused.layers.list.unwrap().contains(reused.row(id).center()));
        }
        let old_ids = wanted.map(|id| former.layers.thumbnails[&id].1.id());
        let new_ids = wanted.map(|id| reused.layers.thumbnails[&id].1.id());
        let old_versions = wanted.map(|id| former.layers.thumbnails[&id].0);
        let new_versions = wanted.map(|id| reused.layers.thumbnails[&id].0);
        assert_eq!(old_versions, new_versions);

        for _ in 0..6 {
            let (old, old_work) = version_frame(&mut former);
            let (new, new_work) = version_frame(&mut reused);
            assert_eq!(new_work.capacity_before, retained_capacity);
            assert_eq!(new_work.capacity_after, retained_capacity);
            assert_eq!(
                (new_work.growths, new_work.replacements, new_work.clones, new_work.cloned_entries),
                (0, 0, 0, 0)
            );
            assert_eq!(old_work.replacements, 1);
            assert!(old_work.clones >= 1);
            assert_eq!(old_work.cloned_entries, old_work.clones * COUNT);
            assert_eq!(former.layers.thumb_frame.versions, reused.layers.thumb_frame.versions);
            assert_eq!(former.layers.last_rows, reused.layers.last_rows);
            assert_eq!(former.layers.thumb_frame.attempted, 0);
            assert_eq!(reused.layers.thumb_frame.attempted, 0);
            assert_eq!(wanted.map(|id| former.layers.thumbnails[&id].1.id()), old_ids);
            assert_eq!(wanted.map(|id| reused.layers.thumbnails[&id].1.id()), new_ids);
            for (a, b) in old_ids.into_iter().zip(new_ids) {
                assert!(!old.textures_delta.set.contains_key(&a));
                assert!(!new.textures_delta.set.contains_key(&b));
                assert!(!old.textures_delta.free.contains(&a));
                assert!(!new.textures_delta.free.contains(&b));
                let before = thumbnail_meshes(&old.output, a);
                assert!(!before.is_empty(), "actual visible cached texture geometry");
                assert_eq!(thumbnail_meshes(&new.output, b), before);
            }
        }
        assert_eq!(session.layers(), originals, "no change to native current/picked layers");
        assert_eq!(session.edits(), edits, "no change to native document edits");

        // An actual held pen makes the version snapshot unavailable, but the admitted
        // capacity is retained. Old pictures remain exactly as before, with no retry budget.
        let at = |x: f32, t: f64| menrva_core::PenSample {
            x,
            y: 100.0,
            pressure: 1.0,
            tilt: 0.0,
            orientation: 0.0,
            roll: 0.0,
            time_ms: t,
        };
        session.stroke_begin(menrva_core::PointerKind::Stylus, vec![at(60.0, 0.0)]);
        session.stroke_add(vec![at(100.0, 8.0)]);
        assert!(!session.desktop_thumbnail_work_allowed(), "actual active pen");
        for run in [&mut former, &mut reused] {
            let (_, work) = version_frame(run);
            assert!(!run.layers.thumb_frame.ready);
            assert!(run.layers.thumb_frame.versions.is_empty());
            assert_eq!(work.snapshots, 0);
            assert_eq!(work.row_values, 0);
            assert_eq!(run.layers.thumb_frame.attempted, 0);
            assert_eq!(wanted.map(|id| run.layers.thumbnails[&id].0), old_versions);
        }
        assert_eq!(reused.layers.thumb_frame.versions.capacity(), retained_capacity);
        session.stroke_end(vec![at(140.0, 16.0)]);

        // Drive the native canvas owner to finish exactly as the regular screen would; do not
        // call a thumbnail read while its pen work is still pending.
        use menrva_gpu::wgpu;
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("native thumbnail version owner completion"),
            size: wgpu::Extent3d { width: 200, height: 200, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let view = target.create_view(&Default::default());
        let until = Instant::now() + std::time::Duration::from_secs(30);
        while Instant::now() < until {
            session.draw(&view, format, (200, 200), menrva_engine::profile::Profile::Srgb, Instant::now());
            gpu.flush();
            let (out, _) = version_frame(&mut reused);
            thumbnail_receipts(&reused, &out, wanted, &mut new_images);
            assert!(reused.layers.thumb_frame.attempted <= THUMBS_A_FRAME);
            if reused.layers.thumb_frame.ready && reused.layers.thumbnails[&first].0 != new_versions[0] {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(reused.layers.thumb_frame.ready);
        assert_ne!(reused.layers.thumbnails[&first].0, new_versions[0]);
        assert_eq!(reused.layers.thumb_frame.versions.capacity(), retained_capacity);
        assert_eq!(new_images[&first], actual_thumbnail_texels(&session, first));
        assert_ne!(new_images[&first], old_images[&first], "real post-pen thumbnail differs");

        // Shrinking the same live document reuses storage, not its historical entries.
        let gone = originals.last().unwrap().id;
        assert_ne!(gone, first);
        assert!(session.delete_layer(gone));
        assert_eq!(session.layer_versions().len(), COUNT - 1);
        gpu.flush();
        let (_, shrunk) = version_frame(&mut reused);
        assert!(reused.layers.thumb_frame.ready);
        assert_eq!(shrunk.entries_loaded, COUNT - 1);
        assert_eq!(shrunk.capacity_before, retained_capacity);
        assert_eq!(shrunk.capacity_after, retained_capacity);
        assert!(!reused.layers.thumb_frame.versions.contains_key(&gone));
        assert!(!reused.layers.thumbnails.contains_key(&gone));

        // Gallery/new artwork changes the actual session and calls Layers::forget. It must
        // clear the former map allocation and cached textures even if numeric layer IDs overlap.
        let replacement = CanvasSession::new(32, 32);
        assert_eq!(replacement.layers()[0].id, first);
        replacement.use_gpu(gpu.clone());
        replacement.show_in(200, 200);
        replacement.set_color(0.9, 0.76, 0.17);
        assert!(replacement.fill_layer(first));
        let replacement_versions = replacement.layer_versions();
        gpu.flush();
        assert!(replacement.desktop_thumbnail_work_allowed());
        let retired = reused.layers.thumbnails[&first].1.id();
        reused.layers.forget();
        reused.session = replacement;
        assert!(reused.layers.thumbnails.is_empty());
        assert_eq!(reused.layers.thumb_frame.versions.capacity(), 0);
        let mut other_images = HashMap::new();
        let mut retired_count = 0;
        for _ in 0..12 {
            let (out, _) = version_frame(&mut reused);
            retired_count += usize::from(out.textures_delta.free.contains(&retired));
            thumbnail_receipts(&reused, &out, wanted, &mut other_images);
            if other_images.contains_key(&first) {
                break;
            }
        }
        assert_eq!(reused.layers.thumb_frame.versions.len(), 1);
        assert_eq!(reused.layers.thumb_frame.versions.get(&first).copied(), Some(replacement_versions[0].version));
        assert_eq!(retired_count, 1, "the previous artwork's tile was retired exactly once");
        assert_ne!(reused.layers.thumbnails[&first].1.id(), retired);
        assert_eq!(other_images[&first], actual_thumbnail_texels(&reused.session, first));
        assert_ne!(other_images[&first], new_images[&first]);
        assert_eq!(gpu.errors(), 0);
        println!("NATIVE LAYER THUMBNAIL VERSION CAPACITY 256 WARM ROWS AND OWNER EXECUTED");
    }

    #[test]
    fn native_lazy_submesh_rows_keep_opening_pose_until_reopen_and_do_not_reuse_another_model() {
        use menrva_gpu::wgpu;
        let Ok(gpu) = menrva_gpu::Gpu::headless() else {
            return eprintln!("SKIPPED NATIVE LAZY SUBMESH POSE GPU");
        };
        // Six asymmetric model rows share one material and fit the actual panel, but
        // exceed its shared four-read frame budget. Their orientation is observable.
        let count = THUMBS_A_FRAME + 2;
        let mut obj = String::from("vt 0 0\nvt 1 0\nvt 0 1\nusemtl Plate\n");
        for i in 0..count {
            let x = i * 3;
            obj.push_str(&format!("v {x} 0 0\nv {} 0 0\nv {x} 2 0\n", x + 1));
        }
        for i in 0..count {
            let v = i * 3 + 1;
            obj.push_str(&format!("o Row{i}\nf {v}/1 {}/2 {}/3\n", v + 1, v + 2));
        }
        let bytes = obj.into_bytes();
        let session =
            CanvasSession::open_model(bytes.clone(), "rows.obj".into(), Vec::new(), "Rows".into(), 64).unwrap();
        assert_eq!(session.model_info().unwrap().submeshes.len(), count);
        assert_eq!(session.model_info().unwrap().texture_sets.len(), 1);
        assert!(session.set_model_texture(0, 0, [160u8, 80, 24, 255].repeat(64 * 64)));
        session.use_gpu(gpu.clone());
        session.show_in(200, 200);
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("deferred mesh row pose owner"),
            size: wgpu::Extent3d { width: 200, height: 200, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let view = target.create_view(&Default::default());
        let draw = || {
            session.draw(&view, format, (200, 200), menrva_engine::profile::Profile::Srgb, Instant::now());
            gpu.flush();
        };
        draw();
        let oracle = || {
            (0..count)
                .map(|i| {
                    let t = session.submesh_thumbnail(i as u32, THUMB_SIDE).unwrap();
                    assert_eq!((t.width, t.height), (THUMB_SIDE, THUMB_SIDE));
                    let image =
                        egui::ColorImage::from_rgba_premultiplied([t.width as usize, t.height as usize], &t.rgba);
                    (i, (image.size, image.pixels))
                })
                .collect::<HashMap<usize, ThumbnailTexels>>()
        };
        let original = oracle();
        assert!(original.values().all(|(_, pixels)| pixels.iter().any(|p| p.a() == 255)));
        let mut run = PanelRun::unshown(std::sync::Arc::clone(&session));
        let collect = |run: &mut PanelRun, images: &mut HashMap<usize, ThumbnailTexels>| {
            let mut out = run.frame_output(Vec::new());
            assert!(run.layers.thumb_frame.attempted <= THUMBS_A_FRAME);
            for (&i, (_, texture)) in &run.layers.mesh_pictures {
                let Some(deltas) = out.textures_delta.set.get(&texture.id()) else { continue };
                assert_eq!(deltas.len(), 1);
                assert!(deltas[0].is_whole());
                assert_eq!(deltas[0].options, TextureOptions::LINEAR);
                let egui::ImageData::Color(image) = &deltas[0].image;
                images.insert(i, (image.size, image.pixels.clone()));
            }
            out.textures_delta.clear();
        };
        let mut images = HashMap::new();
        for _ in 0..12 {
            collect(&mut run, &mut images);
            if !images.is_empty() {
                break;
            }
        }
        assert!(!images.is_empty() && images.len() <= THUMBS_A_FRAME && images.len() < count);
        let early = run.layers.mesh_pictures.iter().map(|(&i, (_, t))| (i, t.id())).collect::<HashMap<_, _>>();
        assert!(images.iter().all(|(i, p)| *p == original[i]));
        assert!(run.layers.mesh_pose.is_some());

        session.turn_model(21.0, 9.0);
        draw();
        let current = oracle();
        assert!((0..count).filter(|i| !early.contains_key(i)).all(|i| original[&i] != current[&i]));
        let owner = (
            session.texture_set(),
            session.model_channel(),
            session.active_submeshes(),
            session.color(),
            session.info().can_undo,
        );
        let id = session.layers().iter().find(|l| l.current).unwrap().id;
        let paint = session.layer_thumbnail(id, 64).unwrap().rgba;
        for _ in 0..12 {
            collect(&mut run, &mut images);
            if images.len() == count {
                break;
            }
        }
        assert_eq!(images, original, "later actual rows must not silently mix the new pose into the opening");
        assert!(early.iter().all(|(i, t)| run.layers.mesh_pictures[i].1.id() == *t));
        assert_eq!(oracle(), current, "painting the row does not change the model's live camera");

        // An actual presentation gap starts another opening. Negative admission
        // receipts for old rows must not suppress this generation.
        let old_revision = run.layers.mesh_pictures[&(count - 1)].0;
        run.layers.thumbnail_missing(ThumbKey::Mesh(count - 1, old_revision));
        for _ in 0..2 {
            let mut out = run.ctx.clone().run_ui(egui::RawInput::default(), |_| {});
            out.textures_delta.clear();
        }
        images.clear();
        for _ in 0..12 {
            collect(&mut run, &mut images);
            if images.len() == count {
                break;
            }
        }
        assert_eq!(images, current);
        assert!(early.iter().all(|(i, t)| run.layers.mesh_pictures[i].1.id() != *t));
        assert_eq!(
            (
                session.texture_set(),
                session.model_channel(),
                session.active_submeshes(),
                session.color(),
                session.info().can_undo
            ),
            owner
        );
        assert_eq!(session.layer_thumbnail(id, 64).unwrap().rgba, paint);

        // Even a same-geometry source substituted without the ordinary artwork
        // forget hook cannot retain old row pictures before its view is available.
        run.session =
            CanvasSession::open_model(bytes, "replacement.obj".into(), Vec::new(), "Replacement".into(), 64).unwrap();
        run.frame(Vec::new());
        assert!(run.layers.mesh_pose.is_none());
        assert!(run.layers.mesh_pictures.is_empty());
        run.layers.forget();
        assert!(run.layers.mesh_pose.is_none());
        assert_eq!(gpu.errors(), 0);
        eprintln!(
            "NATIVE LAZY SUBMESH POSE EXECUTED: six actual rows, four-read budget, turn, reopen, source replacement"
        );
    }

    #[test]
    fn native_submesh_surface_refresh_reads_only_changed_parts_without_reopening_or_turning_pose() {
        use menrva_gpu::wgpu;
        let Ok(gpu) = menrva_gpu::Gpu::headless() else {
            return eprintln!("SKIPPED NATIVE SUBMESH SURFACE REFRESH GPU");
        };
        let obj = b"v -3 -1 0\nv -1 -1 0\nv -1 1 0\nv -3 1 0\n\
                    v -1 -1 0\nv 1 -1 0\nv 1 1 0\nv -1 1 0\n\
                    v 1 -1 0\nv 3 -1 0\nv 3 1 0\nv 1 1 0\n\
                    vt 0 0\nvt 1 0\nvt 1 1\nvt 0 1\nvn 0 0 1\n\
                    o Left\nusemtl Shared\nf 1/1/1 2/2/1 3/3/1 4/4/1\n\
                    o Middle\nf 5/1/1 6/2/1 7/3/1 8/4/1\n\
                    o Right\nusemtl Other\nf 9/1/1 10/2/1 11/3/1 12/4/1\n";
        let session =
            CanvasSession::open_model(obj.to_vec(), "rows.obj".into(), Vec::new(), "Rows".into(), 64).unwrap();
        let info = session.model_info().unwrap();
        assert_eq!(info.submeshes.iter().map(|m| m.texture_set).collect::<Vec<_>>(), [0, 0, 1]);
        for part in 0..2 {
            assert!(session.set_model_texture(part, 0, [182u8, 120, 65, 255].repeat(64 * 64)));
            assert!(session.set_model_texture(part, 1, [95u8, 95, 95, 255].repeat(64 * 64)));
            assert!(session.set_model_texture(part, 2, [0u8, 0, 0, 255].repeat(64 * 64)));
            assert!(session.set_model_texture(part, 3, [128u8, 128, 255, 255].repeat(64 * 64)));
            assert!(session.set_model_texture(part, 4, [255u8; 4].repeat(64 * 64)));
        }
        session.set_model_lights(vec![menrva_core::ModelLight {
            x: 0.0,
            y: 0.0,
            z: 4.0,
            hue: 0.0,
            saturation: 0.0,
            intensity: 0.6,
        }]);
        session.use_gpu(gpu.clone());
        session.show_in(200, 200);
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("native exact submesh surface source"),
            size: wgpu::Extent3d { width: 200, height: 200, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let view = target.create_view(&Default::default());
        let draw = || {
            session.draw(&view, format, (200, 200), menrva_engine::profile::Profile::Srgb, Instant::now());
            gpu.flush();
        };
        draw();
        let mut run = PanelRun::unshown(std::sync::Arc::clone(&session));
        let collect = |run: &mut PanelRun, images: &mut HashMap<usize, ThumbnailTexels>| {
            let mut out = run.frame_output(Vec::new());
            assert!(run.layers.thumb_frame.attempted <= THUMBS_A_FRAME);
            for (&i, (_, texture)) in &run.layers.mesh_pictures {
                let Some(deltas) = out.textures_delta.set.get(&texture.id()) else { continue };
                assert_eq!(deltas.len(), 1);
                assert!(deltas[0].is_whole());
                assert_eq!(deltas[0].options, TextureOptions::LINEAR);
                let egui::ImageData::Color(image) = &deltas[0].image;
                images.insert(i, (image.size, image.pixels.clone()));
            }
            out.textures_delta.clear();
        };
        let direct = |i: usize| {
            let t = session.submesh_thumbnail(i as u32, THUMB_SIDE).unwrap();
            let image = egui::ColorImage::from_rgba_premultiplied([t.width as usize, t.height as usize], &t.rgba);
            (image.size, image.pixels)
        };
        let mut images = HashMap::new();
        for _ in 0..12 {
            collect(&mut run, &mut images);
        }
        assert_eq!(images.len(), 3);
        assert!((0..3).all(|i| images[&i] == direct(i)));
        let receipts = |run: &PanelRun| {
            std::array::from_fn::<_, 3, _>(|i| {
                let (rev, image) = &run.layers.mesh_pictures[&i];
                (*rev, image.id())
            })
        };
        let owner = (
            session.texture_set(),
            session.model_channel(),
            session.active_submeshes(),
            session.color(),
            session.info().can_undo,
        );
        let id = session.layers().iter().find(|l| l.current).unwrap().id;
        let paint = session.layer_thumbnail(id, 64).unwrap().rgba;
        for (part, channel, raw) in
            [(0u32, 3u32, [253u8, 128, 150, 255]), (0, 4, [0, 0, 0, 255]), (1, 4, [0, 0, 0, 255])]
        {
            let past = receipts(&run);
            // An old missing receipt cannot suppress a newly authored map.
            let first = info.submeshes.iter().position(|m| m.texture_set == part).unwrap();
            run.layers.thumbnail_missing(ThumbKey::Mesh(first, past[first].0));
            assert!(session.set_model_texture(part, channel, raw.repeat(64 * 64)));
            let mut changed = HashMap::new();
            collect(&mut run, &mut changed); // actual immediate row capture before a scene frame
            let now = receipts(&run);
            let wanted = info.submeshes.iter().filter(|m| m.texture_set == part).count();
            assert_eq!(changed.len(), wanted);
            assert_eq!(run.layers.thumb_frame.attempted, wanted);
            for i in 0..3 {
                if info.submeshes[i].texture_set == part {
                    assert_eq!(now[i].0.surface, past[i].0.surface + 1);
                    assert_ne!(now[i].1, past[i].1);
                    assert_ne!(changed[&i], images[&i], "changed actual map must affect row {i}");
                    assert_eq!(changed[&i], direct(i));
                    images.insert(i, changed.remove(&i).unwrap());
                } else {
                    assert_eq!(now[i], past[i]);
                    assert!(!changed.contains_key(&i));
                    assert_eq!(images[&i], direct(i));
                }
            }
            assert!(session.set_model_texture(part, channel, raw.repeat(64 * 64)));
            run.frame(Vec::new());
            assert_eq!(run.layers.thumb_frame.attempted, 0);
            assert_eq!(receipts(&run), now);
        }
        let kept = receipts(&run);
        session.turn_model(21.0, 9.0);
        draw();
        run.frame(Vec::new());
        assert_eq!(receipts(&run), kept, "a live turn must not invalidate the frozen opening pose");
        assert_eq!(run.layers.thumb_frame.attempted, 0);
        assert!((0..3).any(|i| images[&i] != direct(i)));
        assert_eq!(
            (
                session.texture_set(),
                session.model_channel(),
                session.active_submeshes(),
                session.color(),
                session.info().can_undo
            ),
            owner
        );
        assert_eq!(session.layer_thumbnail(id, 64).unwrap().rgba, paint);
        assert_eq!(gpu.errors(), 0);
        eprintln!(
            "NATIVE SUBMESH RAW SURFACE REFRESH EXECUTED: 2 shared rows/1 unrelated, Normal/AO, no equal-map reads, frozen pose"
        );
    }

    #[test]
    fn native_submesh_painted_composites_refresh_only_the_exact_shared_part_after_pen() {
        use menrva_gpu::wgpu;
        let Ok(gpu) = menrva_gpu::Gpu::headless() else {
            return eprintln!("SKIPPED NATIVE SUBMESH COMPOSITE REFRESH GPU");
        };
        let obj = b"v -3 -1 0\nv -1 -1 0\nv -1 1 0\nv -3 1 0\n\
                    v -1 -1 0\nv 1 -1 0\nv 1 1 0\nv -1 1 0\n\
                    v 1 -1 0\nv 3 -1 0\nv 3 1 0\nv 1 1 0\n\
                    vt 0 0\nvt 1 0\nvt 1 1\nvt 0 1\nvn 0 0 1\n\
                    o Left\nusemtl Shared\nf 1/1/1 2/2/1 3/3/1 4/4/1\n\
                    o Middle\nf 5/1/1 6/2/1 7/3/1 8/4/1\n\
                    o Right\nusemtl Other\nf 9/1/1 10/2/1 11/3/1 12/4/1\n";
        let session =
            CanvasSession::open_model(obj.to_vec(), "rows.obj".into(), Vec::new(), "Rows".into(), 64).unwrap();
        let info = session.model_info().unwrap();
        assert_eq!(info.submeshes.iter().map(|m| m.texture_set).collect::<Vec<_>>(), [0, 0, 1]);
        for part in 0..2 {
            assert!(session.set_model_texture(part, 0, [182u8, 120, 65, 255].repeat(64 * 64)));
            assert!(session.set_model_texture(part, 1, [95u8, 95, 95, 255].repeat(64 * 64)));
            assert!(session.set_model_texture(part, 2, [0u8, 0, 0, 255].repeat(64 * 64)));
        }
        session.set_model_lights(vec![menrva_core::ModelLight {
            x: 0.0,
            y: 0.0,
            z: 4.0,
            hue: 0.0,
            saturation: 0.0,
            intensity: 0.6,
        }]);
        session.use_gpu(gpu.clone());
        session.show_in(200, 200);
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("native painted submesh composite owner"),
            size: wgpu::Extent3d { width: 200, height: 200, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let view = target.create_view(&Default::default());
        let draw = || {
            session.draw(&view, format, (200, 200), menrva_engine::profile::Profile::Srgb, Instant::now());
            gpu.flush();
        };
        draw();
        let mut run = PanelRun::unshown(std::sync::Arc::clone(&session));
        let collect = |run: &mut PanelRun, images: &mut HashMap<usize, ThumbnailTexels>| {
            let mut out = run.frame_output(Vec::new());
            assert!(run.layers.thumb_frame.attempted <= THUMBS_A_FRAME);
            for (&i, (_, texture)) in &run.layers.mesh_pictures {
                let Some(deltas) = out.textures_delta.set.get(&texture.id()) else { continue };
                assert_eq!(deltas.len(), 1);
                assert!(deltas[0].is_whole());
                assert_eq!(deltas[0].options, TextureOptions::LINEAR);
                let egui::ImageData::Color(image) = &deltas[0].image;
                images.insert(i, (image.size, image.pixels.clone()));
            }
            out.textures_delta.clear();
        };
        let direct = |i: usize| {
            let t = session.submesh_thumbnail(i as u32, THUMB_SIDE).unwrap();
            let image = egui::ColorImage::from_rgba_premultiplied([t.width as usize, t.height as usize], &t.rgba);
            (image.size, image.pixels)
        };
        let mut original = HashMap::new();
        for _ in 0..12 {
            collect(&mut run, &mut original);
        }
        assert_eq!(original.len(), 3);
        assert!((0..3).all(|i| original[&i] == direct(i)));
        let receipt = |run: &PanelRun| {
            std::array::from_fn::<_, 3, _>(|i| {
                let (v, pic) = &run.layers.mesh_pictures[&i];
                (*v, pic.id())
            })
        };
        let first = receipt(&run);
        session.set_color(0.0, 1.0, 0.0);
        session.set_brush_size(0.45);
        let pen = |x, t| menrva_core::PenSample {
            x,
            y: 100.0,
            pressure: 1.0,
            tilt: 0.0,
            orientation: 0.0,
            roll: 0.0,
            time_ms: t,
        };
        assert_eq!(session.submesh_at(100.0, 100.0), Some(1));
        session.stroke_begin(menrva_core::PointerKind::Stylus, vec![pen(94.0, 0.0)]);
        session.stroke_add(vec![pen(100.0, 8.0)]);
        draw();
        assert!(!session.desktop_thumbnail_work_allowed());
        let mut during = HashMap::new();
        collect(&mut run, &mut during);
        assert!(during.is_empty());
        assert_eq!(run.layers.thumb_frame.attempted, 0);
        assert_eq!(receipt(&run), first, "paint must not create mesh read or replacement work while pen is active");
        session.stroke_end(vec![pen(106.0, 16.0)]);
        draw();
        let mut changed = HashMap::new();
        collect(&mut run, &mut changed);
        let painted = receipt(&run);
        assert_eq!(run.layers.thumb_frame.attempted, 2);
        assert_eq!(changed.len(), 2);
        assert_eq!(painted[2], first[2]);
        for i in 0..2 {
            assert_eq!(painted[i].0.surface, first[i].0.surface);
            assert_ne!(painted[i].0, first[i].0);
            assert_ne!(painted[i].1, first[i].1);
            assert_ne!(changed[&i], original[&i]);
            assert_eq!(changed[&i], direct(i));
        }
        let painted_images = changed.clone();
        assert!(session.undo().is_some());
        draw();
        changed.clear();
        collect(&mut run, &mut changed);
        assert_eq!(changed.len(), 2);
        assert_eq!(receipt(&run)[2], first[2]);
        assert!((0..2).all(|i| changed[&i] == original[&i]));
        assert!(session.redo().is_some());
        draw();
        changed.clear();
        collect(&mut run, &mut changed);
        assert_eq!(changed, painted_images);
        assert_eq!(receipt(&run)[2], first[2]);

        // Each independently painted channel belongs to the same part, even
        // when Color remains selected. Publish the real composite first.
        for (channel, grey) in [(1u32, 18u8), (2, 215)] {
            let previous = receipt(&run);
            let before = [direct(0), direct(1)];
            assert!(session.set_model_texture(0, channel, [grey, grey, grey, 255].repeat(64 * 64)));
            draw();
            changed.clear();
            collect(&mut run, &mut changed);
            assert_eq!(changed.len(), 2);
            assert_eq!(run.layers.thumb_frame.attempted, 2);
            assert_eq!(receipt(&run)[2], previous[2]);
            for i in 0..2 {
                assert_ne!(receipt(&run)[i].0, previous[i].0);
                assert_ne!(changed[&i], before[i]);
                assert_eq!(changed[&i], direct(i));
            }
        }
        let kept = receipt(&run);
        session.turn_model(21.0, 9.0);
        draw();
        run.frame(Vec::new());
        assert_eq!(run.layers.thumb_frame.attempted, 0);
        assert_eq!(receipt(&run), kept, "same material sources and frozen original camera");
        assert_eq!((session.texture_set(), session.model_channel()), (0, 0));
        assert_eq!(gpu.errors(), 0);
        eprintln!(
            "NATIVE MESH COMPOSITE REFRESH EXECUTED: actual pen/undo/redo, inactive material, shared rows and unchanged owner"
        );
    }

    #[test]
    fn native_inactive_material_tile_refreshes_only_its_exact_rendered_owner_and_defers_pen() {
        use menrva_gpu::wgpu;
        let Ok(gpu) = menrva_gpu::Gpu::headless() else {
            return eprintln!("SKIPPED NATIVE MATERIAL TILE OWNER GPU");
        };
        let obj = b"v -1 -1 0\nv 1 -1 0\nv 1 1 0\nv -1 1 0\nvt 0 0\nvt 1 0\nvt 1 1\nvt 0 1\nf 1/1 2/2 3/3 4/4\n";
        let session =
            CanvasSession::open_model(obj.to_vec(), "sheet.obj".into(), Vec::new(), "Sheet".into(), 64).unwrap();
        let before = [[24u8, 114, 176, 255], [57, 57, 57, 255], [197, 197, 197, 255]];
        for (k, p) in before.iter().enumerate() {
            assert!(session.set_model_texture(0, k as u32, p.repeat(64 * 64)));
        }
        let id = session.layers().iter().find(|l| l.current).unwrap().id;
        session.use_gpu(gpu.clone());
        session.show_in(200, 200);
        session.pick_submesh(0);
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("native material thumbnail owner"),
            size: wgpu::Extent3d { width: 200, height: 200, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let view = target.create_view(&Default::default());
        let draw = || {
            session.draw(&view, format, (200, 200), menrva_engine::profile::Profile::Srgb, Instant::now());
            gpu.flush();
        };
        draw();
        // Own the actual texture commands before making any assertion that
        // could unwind. Preserve both whole/partial sets and retirements.
        struct FrameTextures {
            set: HashMap<egui::TextureId, Vec<egui::epaint::ImageDelta>>,
            free: std::collections::HashSet<egui::TextureId>,
        }
        let capture = |run: &mut PanelRun| {
            let mut output = run.frame_output(Vec::new());
            FrameTextures {
                set: std::mem::take(&mut output.textures_delta.set)
                    .into_iter()
                    .map(|(id, deltas)| (id, deltas.into_vec()))
                    .collect(),
                free: std::mem::take(&mut output.textures_delta.free).into_iter().collect(),
            }
        };
        let mut frames = Vec::new();
        let mut run = PanelRun::unshown(std::sync::Arc::clone(&session));
        for _ in 0..12 {
            frames.push(capture(&mut run));
        }
        run.layers.follow_picked_mesh(&session, &mut run.colours);
        run.layers.toggle_tray(0, id);
        let mut original_images = HashMap::new();
        let collect = |run: &PanelRun, out: &FrameTextures, images: &mut HashMap<u32, ThumbnailTexels>| {
            for k in 0..3 {
                let Some((_, texture)) = run.layers.channel_pictures.get(&(k, id)) else { continue };
                let Some(deltas) = out.set.get(&texture.id()) else { continue };
                assert_eq!(deltas.len(), 1);
                assert!(deltas[0].is_whole());
                assert_eq!(deltas[0].options, TextureOptions::LINEAR);
                let egui::ImageData::Color(image) = &deltas[0].image;
                images.insert(k, (image.size, image.pixels.clone()));
            }
        };
        for _ in 0..12 {
            frames.push(capture(&mut run));
            collect(&run, frames.last().unwrap(), &mut original_images);
            assert!(run.layers.thumb_frame.attempted <= THUMBS_A_FRAME);
        }
        assert_eq!(original_images.len(), 3, "actual three visible material tiles warmed");
        let owner = |run: &PanelRun| {
            std::array::from_fn::<_, 3, _>(|k| {
                let (version, picture) = &run.layers.channel_pictures[&(k as u32, id)];
                (*version, picture.id())
            })
        };
        let check_pixels = |image: &ThumbnailTexels, p: [u8; 4]| {
            let want = Color32::from_rgba_premultiplied(p[0], p[1], p[2], p[3]);
            assert!(!image.1.is_empty());
            assert!(image.1.iter().all(|v| *v == want));
        };
        for k in 0..3 {
            check_pixels(&original_images[&(k as u32)], before[k]);
        }
        frames.push(capture(&mut run));
        assert_eq!(run.layers.thumb_frame.attempted, 0);
        let original = owner(&run);
        assert_ne!(original[0].0.canvas, original[1].0.canvas);
        assert_ne!(original[1].0.canvas, original[2].0.canvas);
        let original_layer_version = run.layers.thumb_frame.versions[&id];
        let mesh_owner = |run: &PanelRun| {
            let (version, texture) = &run.layers.mesh_pictures[&0];
            (*version, texture.id())
        };
        // The material tray's exact read budget is distinct from the
        // co-visible mesh's real composite, which depends on all three
        // channels. Reconcile each actual admission with its own owner.
        let check_work = |run: &PanelRun,
                          out: &FrameTextures,
                          kept_mesh: (ModelSubmeshThumbnailVersion, egui::TextureId),
                          changed_channel: Option<(ModelChannelThumbnailVersion, ModelChannelThumbnailVersion)>,
                          expect_mesh_change: bool| {
            let keys = run.layers.thumb_frame.admitted.iter().flatten().copied().collect::<Vec<_>>();
            assert_eq!(keys.len(), run.layers.thumb_frame.attempted);
            let version = run.layers.mesh_pose.as_ref().unwrap().appearance_version(0).unwrap();
            let mesh_changed = version != kept_mesh.0;
            assert_eq!(
                mesh_changed, expect_mesh_change,
                "only an actual scene-frame publication changes the mesh composite"
            );
            let mut channel_reads = 0;
            let mut mesh_reads = 0;
            for key in keys {
                match key {
                    ThumbKey::Channel(channel, layer, source) => {
                        assert_eq!((channel, layer), (1, id), "no unrelated material tile may spend a read");
                        let Some((previous, rendered)) = changed_channel else {
                            panic!("no material read on a settled frame");
                        };
                        assert!(
                            matches!(source, ModelChannelThumbnailSource::Pending(Some(v)) if v == previous)
                                || matches!(source, ModelChannelThumbnailSource::Rendered(v) if v == rendered)
                        );
                        channel_reads += 1;
                    }
                    ThumbKey::Mesh(index, admitted) => {
                        assert_eq!(index, 0);
                        assert!(mesh_changed && admitted == version);
                        mesh_reads += 1;
                    }
                    ThumbKey::Layer(..) => panic!("unchanged active Color layer must not spend a read"),
                }
            }
            assert_eq!(
                channel_reads,
                usize::from(changed_channel.is_some()),
                "only inactive Roughness spends the material read budget"
            );
            assert_eq!(mesh_reads, usize::from(mesh_changed), "exact visible dependent mesh composite only");
            assert_eq!(run.layers.thumb_frame.attempted, channel_reads + mesh_reads);
            assert!(run.layers.thumb_frame.attempted <= THUMBS_A_FRAME);
            let published = mesh_owner(run);
            assert_eq!(published.0, version);
            if mesh_changed {
                assert_eq!(published.0.surface, kept_mesh.0.surface);
                assert_ne!(published.1, kept_mesh.1);
                let delta = &out.set[&published.1];
                assert_eq!(delta.len(), 1);
                assert!(delta[0].is_whole());
                assert_eq!(delta[0].options, TextureOptions::LINEAR);
                let egui::ImageData::Color(image) = &delta[0].image;
                assert!(!image.pixels.is_empty());
                assert!(!out.free.contains(&published.1));
                assert!(out.free.contains(&kept_mesh.1));
                assert!(!out.set.contains_key(&kept_mesh.1));
            } else {
                assert_eq!(published, kept_mesh);
                assert!(!out.set.contains_key(&kept_mesh.1));
                assert!(!out.free.contains(&kept_mesh.1));
            }
        };

        for (frame_first, grey) in [(false, 215u8), (true, 84u8)] {
            let kept = owner(&run);
            let kept_mesh = mesh_owner(&run);
            let p = [grey, grey, grey, 255];
            assert!(session.set_model_texture(0, 1, p.repeat(64 * 64)));
            let pending = session.desktop_channel_thumbnail_sources(0, id).unwrap();
            assert_eq!(pending[1], ModelChannelThumbnailSource::Pending(Some(kept[1].0)));
            if frame_first {
                draw();
            }
            frames.push(capture(&mut run));
            let out = frames.last().unwrap();
            let after = owner(&run);
            check_work(&run, out, kept_mesh, Some((kept[1].0, after[1].0)), frame_first);
            assert_eq!(run.layers.thumb_frame.attempted, 1 + usize::from(frame_first));
            assert_eq!([after[0], after[2]], [kept[0], kept[2]]);
            assert_eq!(after[1].0.canvas, kept[1].0.canvas);
            assert_ne!(after[1].0.pixels, kept[1].0.pixels);
            assert_ne!(after[1].1, kept[1].1);
            assert_eq!(
                run.layers.thumb_frame.versions[&id], original_layer_version,
                "active Color's rendered version never changed"
            );
            let mut images = HashMap::new();
            collect(&run, out, &mut images);
            assert_eq!(images.len(), 1);
            check_pixels(&images[&1], p);
            assert!(!out.set.contains_key(&kept[0].1));
            assert!(!out.set.contains_key(&kept[2].1));
            assert!(out.free.contains(&kept[1].1));
            assert!(!out.free.contains(&kept[0].1));
            assert!(!out.free.contains(&kept[2].1));
            let mesh_after = mesh_owner(&run);
            frames.push(capture(&mut run));
            assert_eq!(owner(&run), after);
            check_work(&run, frames.last().unwrap(), mesh_after, None, false);
            assert_eq!(run.layers.thumb_frame.attempted, 0);
        }
        let kept = owner(&run);
        assert!(session.set_model_texture(0, 1, [33u8, 33, 33, 255].repeat(64 * 64)));
        // A linked stroke needs all its shared material canvases free of queued
        // Put operations. Draw the model while the panel still holds its old tiles.
        assert_eq!(
            session.desktop_channel_thumbnail_sources(0, id).unwrap()[1],
            ModelChannelThumbnailSource::Pending(Some(kept[1].0))
        );
        draw();
        let ModelChannelThumbnailSource::Rendered(changed) =
            session.desktop_channel_thumbnail_sources(0, id).unwrap()[1]
        else {
            panic!("linked Roughness canvas did not publish");
        };
        assert_eq!(changed.canvas, kept[1].0.canvas);
        assert_ne!(changed.pixels, kept[1].0.pixels);
        assert_eq!(owner(&run), kept);
        let strokes = session.artwork_info().strokes;
        let sample = |x, t| menrva_core::PenSample {
            x,
            y: 100.0,
            pressure: 1.0,
            tilt: 0.0,
            orientation: 0.0,
            roll: 0.0,
            time_ms: t,
        };
        session.stroke_begin(menrva_core::PointerKind::Stylus, vec![sample(80.0, 0.0)]);
        session.stroke_add(vec![sample(100.0, 8.0)]);
        assert_eq!(session.artwork_info().strokes, strokes + 1);
        assert!(!session.desktop_thumbnail_work_allowed());
        assert!(session.desktop_channel_thumbnail_sources(0, id).is_none());
        let kept_mesh = mesh_owner(&run);
        frames.push(capture(&mut run));
        assert!(!run.layers.thumb_frame.ready);
        assert_eq!(run.layers.thumb_frame.attempted, 0);
        assert_eq!(owner(&run), kept, "the three last exact pictures survive a deferred stroke");
        assert_eq!(mesh_owner(&run), kept_mesh, "the last exact mesh also survives deferred work");
        assert!(run.layers.thumb_frame.admitted.iter().all(Option::is_none));
        assert_eq!((session.texture_set(), session.model_channel()), (0, 0));
        session.stroke_cancel();
        draw();
        assert_eq!(gpu.errors(), 0);
    }

    #[test]
    fn native_layer_thumbnails_share_one_frame_budget_and_defer_actual_pen_work() {
        let Ok(gpu) = menrva_gpu::Gpu::headless() else { return eprintln!("skipped: no GPU") };
        let session = CanvasSession::new(64, 64);
        let upper = session.add_layer();
        let group = session.combine_down(upper).unwrap();
        assert!(session.set_group_collapsed(group, true));
        assert!(session.select_layer(group));
        for _ in 0..7 {
            assert_ne!(session.add_layer(), 0);
        }
        assert!(session.layers().iter().filter(|l| l.parent.is_none() && l.kind == LayerType::Paint).count() >= 7);
        let current = session.layers().into_iter().find(|l| l.current).unwrap().id;
        session.use_gpu(gpu.clone());
        session.show_in(200, 200);
        let mut run = PanelRun::new(session);
        assert!(run.layers.thumb_frame.ready);
        assert!(run.layers.thumb_frame.versions.contains_key(&current));
        // The same admission used by all routes skips an exact failed key but never
        // suppresses a new version or another tile. No GPU read is simulated as success.
        let failed = ThumbKey::Layer(current, 0);
        run.layers.thumbnail_missing(failed);
        let used = run.layers.thumb_frame.attempted;
        assert!(!run.layers.admit_thumbnail(&run.ctx, &run.session, failed));
        assert_eq!(run.layers.thumb_frame.attempted, used);
        run.layers.thumb_frame.missing.clear();
        // Force actual missing native thumbnail work, not a mock counter.
        run.layers.thumbnails.clear();
        let mut most = 0;
        for _ in 0..12 {
            run.frame(Vec::new());
            assert!(run.layers.thumb_frame.attempted <= THUMBS_A_FRAME);
            most = most.max(run.layers.thumb_frame.attempted);
        }
        assert_eq!(most, THUMBS_A_FRAME, "native rows reach the shared budget");
        assert!(run.layers.thumbnails.contains_key(&current));
        let before = run.layers.thumbnails.get(&current).unwrap().0;
        let at = |x: f32, t: f64| menrva_core::PenSample {
            x,
            y: 100.0,
            pressure: 1.,
            tilt: 0.,
            orientation: 0.,
            roll: 0.,
            time_ms: t,
        };
        run.session.stroke_begin(menrva_core::PointerKind::Stylus, vec![at(60., 0.)]);
        run.session.stroke_add(vec![at(100., 8.)]);
        assert!(!run.session.desktop_thumbnail_work_allowed(), "actual pen owner is busy");
        run.frame(Vec::new());
        assert!(!run.layers.thumb_frame.ready);
        assert!(run.layers.thumb_frame.versions.is_empty());
        assert_eq!(run.layers.thumb_frame.attempted, 0);
        assert_eq!(run.layers.thumbnails.get(&current).unwrap().0, before);
        run.session.stroke_end(vec![at(140., 16.)]);
        // PanelRun draws only the egui layer panel, not the canvas. Pump
        // the actual canvas frame owner just as the desktop screen does:
        // otherwise queued pen completion has no rendering opportunity.
        use menrva_gpu::wgpu;
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("native layer thumbnail pen completion"),
            size: wgpu::Extent3d { width: 200, height: 200, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let view = target.create_view(&Default::default());
        let until = Instant::now() + std::time::Duration::from_secs(30);
        while Instant::now() < until {
            run.session.draw(&view, format, (200, 200), menrva_engine::profile::Profile::Srgb, Instant::now());
            gpu.flush();
            run.frame(Vec::new());
            assert!(run.layers.thumb_frame.attempted <= THUMBS_A_FRAME);
            if run.layers.thumb_frame.ready && run.layers.thumbnails.get(&current).is_some_and(|t| t.0 != before) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(run.layers.thumb_frame.ready, "native canvas did not become idle");
        let kept = run.layers.thumbnails.get(&current).unwrap();
        assert_ne!(kept.0, before, "exact version refresh after pen lift");
        let actual = run.session.layer_thumbnail(current, THUMB_SIDE).unwrap();
        assert_eq!(kept.1.size(), [actual.width as usize, actual.height as usize]);
        assert_eq!(gpu.errors(), 0);
        eprintln!("LAYER THUMBNAIL FRAME BUDGET NATIVE EXECUTED");
    }

    #[test]
    fn native_group_blend_chip_opens_actual_editor_and_changes_only_group() {
        let session = CanvasSession::new(64, 64);
        let bottom = session.layers()[0].id;
        let upper = session.add_layer();
        let group = session.combine_down(upper).unwrap();
        let children = session.layers().into_iter().filter(|l| l.parent == Some(group)).collect::<Vec<_>>();
        assert_eq!(children.len(), 2);
        let mut run = PanelRun::new(session);
        let row = run.row(group);
        assert!(row.is_positive());
        run.tap(group_blend_rect(row).center());
        assert_eq!(run.layers.blend.as_ref().map(|b| b.id), Some(group));
        assert!(!run.layers.options_menu.is_open());
        // Reuse the exact existing native editor frame to manipulate the opened group owner.
        let mut editor = BlendEditorRun::new(std::sync::Arc::clone(&run.session));
        editor.id = group;
        editor.put(0);
        editor.frame(Vec::new());
        let half = pos2(192.0, 22.0 + 23.0 + 10.0);
        editor.frame(vec![Event::PointerMoved(half), BlendEditorRun::press(half, true)]);
        editor.frame(vec![BlendEditorRun::press(half, false)]);
        let after = run.session.layers();
        let current = after.iter().find(|l| l.id == group).unwrap();
        assert!((current.opacity - 0.5).abs() < 0.025, "{}", current.opacity);
        // Select a non-normal row through the existing picker; modes are stable actual catalogue IDs.
        let second = editor.row(1.0);
        assert_eq!(editor.click(second).0, editor.modes[1].id);
        editor.settle(90);
        assert_eq!(editor.mode(), editor.modes[1].id);
        for child in children {
            let kept = run.session.layers().into_iter().find(|l| l.id == child.id).unwrap();
            assert_eq!((kept.opacity, kept.blend, kept.parent), (child.opacity, child.blend, Some(group)));
        }
        assert!(run.session.layers().iter().any(|l| l.id == bottom));
    }

    #[test]
    fn native_last_paint_mask_swipe_deletes_mask_and_stale_clear_keeps_current() {
        let session = CanvasSession::new(64, 64);
        let paint = session.layers()[0].id;
        let mask = session.add_mask(paint).unwrap();
        let l = session.layers();
        assert!(last_clearable_paint(l.iter().find(|l| l.id == paint).unwrap(), true));
        assert!(!last_clearable_paint(l.iter().find(|l| l.id == mask).unwrap(), true));
        let mut run = PanelRun::new(session);
        let row = run.row(mask);
        let from = pos2(row.left() + 150.0, row.center().y);
        run.button(from, true);
        for k in 1..=10 {
            run.hold(from - vec2(30.0 * k as f32, 0.0), 1);
        }
        run.button(from - vec2(300.0, 0.0), false);
        run.hold(pos2(5.0, 5.0), 20);
        run.tap(pos2(row.right() - SWIPE_BUTTON / 2.0, row.center().y));
        assert_eq!(run.stack(), [(paint, None)], "mask is removed, not merely cleared");
        clear_row(&run.session, mask);
        assert_eq!(run.stack(), [(paint, None)]);
        assert!(run.session.layers()[0].current);
    }

    #[test]
    fn a_group_s_options_ungroup_it_and_its_row_slid_open_by_the_mouse_deletes_it() {
        let session = CanvasSession::new(64, 64);
        let a = session.layers().first().map(|l| l.id).unwrap_or_default();
        let b = session.add_layer();
        let c = session.add_layer();
        let group = session.combine_down(c).unwrap();
        let mut run = PanelRun::new(session);
        assert_eq!(run.stack(), [(group, None), (c, Some(group)), (b, Some(group)), (a, None)]);
        // tapped, it is the current one; tapped again, its options, Ungroup among them
        let row = run.row(group);
        let on_row = pos2(row.left() + 150.0, row.center().y);
        run.tap(on_row);
        assert!(run.session.layers().iter().any(|l| l.id == group && l.current));
        run.tap(on_row);
        assert!(run.layers.options_menu.is_open());
        let options = run.session.layer_options(group);
        let k = options.iter().position(|o| o.option == LayerOption::Ungroup).unwrap();
        let panel = run.layers.box_on_window.unwrap();
        let height = (7.0 * 2.0 + menu::OPTION_HEIGHT * options.len() as f32).max(64.0);
        let top = (row.center().y - height / 2.0).max(OPTIONS_TOP);
        let left = panel.left() + OPTIONS_LEFT;
        let ungroup = menu::option_rows(left, top + 7.0, OPTIONS_WIDTH, options.len()).nth(k).unwrap();
        // (once the menu has opened)
        std::thread::sleep(std::time::Duration::from_millis(350));
        run.hold(ungroup.center(), 2);
        run.tap(ungroup.center());
        assert_eq!(run.stack(), [(c, None), (b, None), (a, None)], "ungrouped");
        // grouped again, and its row slid left by the mouse: Delete takes it with what is in it
        let group = run.session.combine_down(c).unwrap();
        run.hold(pos2(5.0, 5.0), 2);
        let row = run.row(group);
        let from = pos2(row.left() + 150.0, row.center().y);
        run.button(from, true);
        for k in 1..=10 {
            run.hold(from - vec2(30.0 * k as f32, 0.0), 1);
        }
        run.button(from - vec2(300.0, 0.0), false);
        run.hold(pos2(5.0, 5.0), 20);
        run.tap(pos2(row.right() - SWIPE_BUTTON / 2.0, row.center().y));
        assert_eq!(run.stack(), [(a, None)], "deleted with what was in it");
    }
}
