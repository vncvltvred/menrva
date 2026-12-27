//! The gallery, as the Android app's (ui/GalleryScreen.kt): every artwork as a thumbnail with its
//! name and size, a stack as its top artwork over two turned cards; over them the app's name (in a
//! stack, the way back and its name), Select, Import, Photo and +, which opens the New canvas list
//! (the window's size, then the presets). Select picks artworks and stacks to stack, preview,
//! share, duplicate or delete. The artworks are the core's store (gallery.rs), kept in the app's folder; the presets
//! are the core's too, kept as the Android app keeps them.

use menrva_core::{message, tr, trf};

use crate::scroll::ScrollArea;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{Align2, Color32, Id, Order, Pos2, Rect, Sense, Stroke, TextureHandle, Ui, UiBuilder, Vec2, pos2, vec2};
use menrva_core::{
    ArtworkStore, CanvasPreset, DragRest, GalleryAction, GalleryArtwork, GalleryEntry, GalleryHeaderFit, GalleryPick,
    P3, gallery_columns, gallery_header_fit, gallery_pick_ending, preset_label, presets_from_json, profile_chip,
};

use crate::animated_export::Animated;
use crate::icons;
use crate::look::{Look, Themed, Weight, argb, text};
use crate::panel;

pub const BACKGROUND: Themed = Themed(0xFF212121, 0xFFF0F0F0);
/// A thumbnail's shadow, dropped below it, and the rim round it.
const THUMB_SHADOW: Themed = Themed(0x45000000, 0x1D000000);
const THUMB_RIM: Themed = Themed(0xFF424242, 0xFFBEBEBE);
const TITLE: Themed = Themed(0xFFF0F0F0, 0xFF3C3C3C);
const TEXT: Themed = Themed(0xFFAAAAAA, 0xFF595959);
const SIZE: Themed = Themed(0xFF666666, 0xFF6A6A6A);
const CAPSULE: Themed = Themed(0xFF1C1C1C, 0xF0F7F7F7);
const CAPSULE_EDGE: Themed = Themed(0xFF393939, 0x0F000000);
const HEADER: f32 = 55.0;
/// The New canvas list: light, hanging from +.
const NEW_WIDTH: f32 = 347.0;
const LIGHT_PANEL: u32 = 0xFFD5D5D5;
const LIGHT_TEXT: u32 = 0xFF393939;
const LIGHT_ROW_STRONG: u32 = 0xFFE1E1E1;
const LIGHT_ROW: u32 = 0xFFDEDEDE;
const LIGHT_SEPARATOR: u32 = 0xFFD2D2D2;
const LIGHT_CHIP: u32 = 0xFFD6D6D6;
/// "New canvas" (21 above it, 20 below), and the presets' most before they scroll.
const NEW_HEADER: f32 = 21.0 + 31.0 + 20.0;
/// How often the New canvas list looks at the system's clipboard again while it is open.
const CLIPBOARD_LOOKS: Duration = Duration::from_millis(1500);

/// How tall the New canvas list's presets show, `presets` of them (scrolling past [`PRESETS_MOST`]).
fn presets_height(presets: usize) -> f32 {
    (45.0 + 45.0 * presets.saturating_sub(1) as f32).min(PRESETS_MOST)
}

/// How tall the New canvas list is, its arrow in: Screen Size, the Clipboard row 1 under it (while
/// the clipboard holds a picture), the `presets`, and a row for each of the plugins' `kinds`.
fn new_canvas_height(presets: usize, kinds: usize, clipboard: bool) -> f32 {
    let clipboard_height = if clipboard { 1.0 + 38.0 } else { 0.0 };
    let kinds_height = kinds as f32 * (9.5 + 38.0);
    panel::ARROW_HEIGHT + NEW_HEADER + 38.0 + clipboard_height + 9.5 + presets_height(presets) + kinds_height + 30.0
}
const PRESETS_MOST: f32 = 376.0;
/// A preset row swiped left: how far it slides, and the Edit and Delete it shows.
const PRESET_REVEAL: f32 = 159.0;
const PRESET_BEHIND: u32 = 0xFFD6D6D6;
const PRESET_EDIT: u32 = 0xFFC6C6C6;
const PRESET_EDIT_INK: u32 = 0xFF575757;
const PRESET_DELETE: u32 = 0xFFFE604D;
/// Select: the round button that ends it, a picked artwork's mark, the More list.
const DONE_FILL: u32 = 0xFF0190FF;
const PICKED: u32 = 0xFF0F7EFD;
const UNPICKED_RING: u32 = 0xFFCCCCCC;
const POPOVER: Themed = Themed(0xFF212121, 0xFFE6E6E6);
const ACTIONS_GROUP: Themed = Themed(0x420C0C0C, 0xFFE8E8E8);
const ACTIONS_SEPARATOR: Themed = Themed(0x06FFFFFF, 0xFFE2E2E2);
const ACTIONS_DISABLED: Themed = Themed(0xFF5E5E5E, 0xFFABABAB);
const PANEL_TITLE: Themed = Themed(0xFFC7C7C7, 0xFF393939);
const PREVIEW_CLOSE: u32 = 0xFFD7D7D7;
/// Renaming: the gallery faded back, the artwork fitted in a 281 x 280 frame 20 from the top (12
/// in), the name's field 20 under it.
const RENAME_VEIL: u32 = 0xE6212121;
/// About: the veil over the gallery, the mark's field, the version's ink, the close button.
const ABOUT_VEIL: u32 = 0xD90B0B0B;
const ABOUT_FIELD: u32 = 0xFF0B0B0C;
const ABOUT_INK: u32 = 0xFFBDBDBD;
const ABOUT_CLOSE: u32 = 0xFFE3E3E3;
const ABOUT_CLOSE_INK: u32 = 0xFF1C1C1C;
/// About's button: 520 under the mark's top, 220 x 38.
const ABOUT_BUTTON: (f32, f32) = (220.0, 38.0);
const ABOUT_BUTTON_DOWN: f32 = 520.0;
const ABOUT_BUTTON_FILL: u32 = 0xFF1A1A1A;
const ABOUT_BUTTON_INK: u32 = 0xFFC4C4C4;
const RENAME_FRAME: (f32, f32) = (281.0, 280.0);
const RENAME_TOP: f32 = 20.0;
const RENAME_MARGIN: f32 = 12.0;
const RENAME_GAP: f32 = 20.0;
const RENAME_FIELD: (f32, f32) = (262.0, 38.0);
const RENAME_FIELD_FILL: u32 = 0x14FFFFFF;
/// Renaming's picture rising from its cell, and its fading away when done (seconds).
const RENAME_RISE_S: f32 = 0.3;
const RENAME_FADE_S: f32 = 0.15;
/// Several artworks shared as one PDF from the gallery itself (not a stack) are first named so.
const GROUP: &str = "Artworks";

/// What a swipe opened the actions of: an artwork, or a stack (its folder and name) and what is
/// in it.
struct Swiped {
    dir: String,
    name: String,
    display_name: String,
    artworks: Vec<GalleryArtwork>,
}

impl Swiped {
    fn artwork(a: &GalleryArtwork) -> Swiped {
        Swiped { dir: a.dir.clone(), name: a.name.clone(), display_name: a.display_name(), artworks: vec![a.clone()] }
    }

    fn stack(dir: &str, name: &str, artworks: &[GalleryArtwork]) -> Swiped {
        Swiped {
            dir: dir.to_owned(),
            name: name.to_owned(),
            display_name: name.to_owned(),
            artworks: artworks.to_vec(),
        }
    }
}

/// A swiped artwork's actions: three pills over its thumbnail, which fades back.
const SWIPE_PILL: (f32, f32) = (94.0, 56.0);
const SWIPE_PILL_FILL: Themed = Themed(0xDB1C1C1C, 0xFFF5F5F5);
const SWIPE_PILL_INK: Themed = Themed(0xFFA9A9A9, 0xFF575757);
const SWIPE_DELETE_FILL: u32 = 0xFFFE604D;
const SWIPED_FADE: f32 = 0.64;
/// A swiped artwork's actions growing in or going (seconds), on a spring.
const SWIPE_S: f32 = 0.3;

fn swipe_ease(t: f32) -> f32 {
    crate::look::spring(SWIPE_S, 0.75, 0.0, t)
}
/// Held this long, an artwork (or a stack) lifts to be dragged; while it is, its cell stays behind
/// faint, and what it would be stacked onto is washed blue.
const HOLD_S: f64 = 0.4;
const DRAGGED_FADE: f32 = 0.7;
const DROP_WASH: u32 = 0x800064DC;
const PREVIEW_ARROW: u32 = 0xFFB4B4B4;

/// One of Select's actions.
#[derive(Clone, Copy, PartialEq, Eq)]
enum SelectAction {
    Stack,
    Preview,
    Share,
    Duplicate,
    Delete,
    More,
}

/// What a tap in the gallery asked for.
pub enum Asked {
    /// The artwork in this folder, to open.
    Open(String),
    /// A new artwork as the preset says, in this folder (the gallery's or a stack's).
    New(CanvasPreset, Option<String>),
    /// A new artwork the screen's size, in this folder.
    ScreenSize(Option<String>),
    /// A new artwork of a plugin's kind (`<id>.<key>`), the screen's size, in this folder.
    PluginKind(String, Option<String>),
    /// A new artwork of the picture on the system's clipboard (straight RGBA), its size, in this
    /// folder.
    Clipboard(Arc<menrva_core::ThumbnailImage>, Option<String>),
    Import(Option<String>),
    Photo(Option<String>),
    /// These artworks written as this format, where the user picks.
    Share(Vec<GalleryArtwork>, crate::files::Format),
    /// These artworks written as a PDF keeping their pictures at this JPEG quality: one alone as
    /// its own, several as one with a page each, first named as given.
    SharePdf(Vec<GalleryArtwork>, u8, String),
    /// The artwork opened to be shared as this animation, the gallery back after.
    ShareAnimated(GalleryArtwork, Animated),
    /// A separate exact saved-project archive, from one closed artwork.
    NativeBackup(GalleryArtwork),
    /// The artwork lifted and dragged out of the window: handed to the system as a file.
    DragOut(GalleryArtwork),
}

/// Share's formats (`size`, arrow left out) beside a swiped artwork's Share `pill`, pointing at it:
/// on the side with more room (the other if that one is too narrow), kept 2 inside `screen`.
/// Where it goes (arrow in), its arrow's tip from its top, and whether it is right of the pill.
fn formats_beside(pill: Rect, screen: Rect, size: egui::Vec2) -> (Rect, f32, bool) {
    let (width, height) = (size.x, size.y);
    let top = (pill.center().y - height / 2.0)
        .clamp(screen.top() + 2.0, (screen.bottom() - 2.0 - height).max(screen.top() + 2.0));
    let ends = panel::POPOVER_CORNER + panel::ARROW_HEIGHT;
    let arrow_y = (pill.center().y - top).clamp(ends, height - ends);
    let total = width + panel::ARROW_HEIGHT;
    let room_right = screen.right() - 2.0 - pill.right() - 2.0;
    let room_left = pill.left() - 2.0 - (screen.left() + 2.0);
    let right = if room_right >= room_left {
        room_right >= total || room_left < total
    } else {
        room_left < total && room_right >= total
    };
    let left = if right { pill.right() + 2.0 } else { (pill.left() - 2.0 - total).max(screen.left() + 2.0) };
    (Rect::from_min_size(pos2(left, top), vec2(total, height)), arrow_y, right)
}

/// A row of Share's formats: a still format, or an animated one (the artwork opened to make it).
#[derive(Clone, Copy)]
enum ShareRow {
    Still(crate::files::Format),
    Animated(Animated),
    NativeBackup,
}

impl ShareRow {
    fn name(self) -> &'static str {
        match self {
            ShareRow::Still(format) => format.name(),
            ShareRow::Animated(format) => format.title(),
            ShareRow::NativeBackup => tr("Native project backup"),
        }
    }
}

/// Share's formats, as their list shows them, the animated ones last.
const SHARE_ROWS: [ShareRow; 13] = [
    ShareRow::Still(crate::files::Format::Procraft),
    ShareRow::Still(crate::files::Format::Package),
    ShareRow::Still(crate::files::Format::Psd),
    ShareRow::Still(crate::files::Format::Ora),
    ShareRow::Still(crate::files::Format::Pdf),
    ShareRow::Still(crate::files::Format::Jpeg),
    ShareRow::Still(crate::files::Format::Png),
    ShareRow::Still(crate::files::Format::Tiff),
    ShareRow::Animated(Animated::Gif),
    ShareRow::Animated(Animated::Png),
    ShareRow::Animated(Animated::Mp4),
    ShareRow::Animated(Animated::Hevc),
    ShareRow::NativeBackup,
];
const FORMATS_WIDTH: f32 = 260.0;

pub struct Gallery {
    pub store: Arc<ArtworkStore>,
    /// What a plugin brings in from its folder as the gallery opens, brought on a thread of its own.
    bringing: Option<std::thread::JoinHandle<menrva_core::FolderBroughtIn>>,
    // A refresh publishes a complete immutable listing. A frame borrows
    // this snapshot rather than deep-cloning every artwork in every stack.
    entries: Arc<Vec<GalleryEntry>>,
    // The same immutable listing's first artwork stamp by exact folder,
    // including stack children. Rebuilt only when that listing changes.
    entry_stamps: HashMap<String, i64>,
    thumbnail_refresh: u64,
    /// The stack open: its folder and name.
    stack: Option<(String, String)>,
    /// Bounded decoded texture cache, including negative entries for
    /// missing pictures. The ordinary native 512-pixel pictures stay exact.
    thumbs: ThumbnailCache<TextureHandle>,
    /// At most a bounded number of source/version-specific reads, one per
    /// folder. A later request updates the desired stamp rather than
    /// piling up a new job while an older decode is in flight.
    reading: HashMap<String, ThumbnailPending>,
    reader: Option<ThumbnailReader>,
    thumbnail_frame: Option<u64>,
    thumbnail_request: u64,
    /// Artworks being duplicated on threads of their own (a big one's files take a while): the
    /// gallery is read again as each batch is done.
    duplicating: Vec<std::sync::mpsc::Receiver<()>>,
    /// Artworks and stacks on their way into the system's trash; those it didn't take, and the alert
    /// asking whether to delete them for good (see `trash.rs`).
    deletes: crate::trash::Deletes,
    /// Where each ProCraft holds the artwork it has open (see `held_artwork.rs`).
    locks: std::path::PathBuf,
    refused: Vec<crate::trash::Doomed>,
    refused_alert: crate::alert::Alert,
    /// Those the question on that alert named: its answer is about them and no others.
    asked_for_good: Vec<crate::trash::Doomed>,
    /// Says that an artwork is open in another ProCraft. An alert of its own: its OK answers nothing.
    elsewhere_alert: crate::alert::Alert,
    /// Held by each thread reading an artwork's files for Preview: a delete waits for them.
    in_hand: Arc<()>,
    new_open: bool,
    /// While the New canvas list is open: the picture on the system's clipboard its Clipboard row
    /// makes an artwork of, the look at the clipboard under way, and when the last one began (it
    /// looks again now and then, as the clipboard may change).
    clipboard_picture: Option<Arc<menrva_core::ThumbnailImage>>,
    clipboard_look: Option<std::sync::mpsc::Receiver<Option<menrva_core::ThumbnailImage>>>,
    clipboard_looked: Option<Instant>,
    presets: Vec<CanvasPreset>,
    /// The canvas sizes as last read or kept: another window may have changed them since.
    presets_held: Vec<CanvasPreset>,
    /// The kinds of artwork the plugins on make: the New canvas list's last rows.
    pub kinds: Vec<menrva_core::PluginKind>,
    /// The screen's size, pixels: Screen Size's canvas.
    pub screen_px: (u32, u32),
    /// Select: on, the artworks and stacks picked (by folder), More's list open, the picked
    /// artworks shown one at a time (and which), and the alert asking before they are deleted.
    selecting: bool,
    picked: Vec<String>,
    more_open: bool,
    preview: Option<(Vec<GalleryArtwork>, usize, bool, f32)>,
    /// The animation of the artwork shown in Preview, by its folder.
    played: Option<Played>,
    /// The artwork shown in Preview drawn whole, as large as it shows.
    sharp: Option<Sharp>,
    /// An artwork two fingers are spreading open into Preview.
    spreading: Option<Spread>,
    alert: crate::alert::Alert,
    /// Share's PDF asks how well it keeps its pictures first (for these artworks).
    pdf_alert: crate::alert::Alert,
    pdf_for: Option<(Vec<GalleryArtwork>, String)>,
    /// An artwork lifted and dragged out past the window's edge.
    dragged_out: Option<GalleryArtwork>,
    /// The artwork being renamed, its name as typed, and whether its field has had the focus.
    renaming: Option<(GalleryArtwork, String, bool, String)>,
    /// The stack being renamed instead (its folder), shown as its top artwork under its name.
    renaming_stack: Option<String>,
    /// When the renaming began (its picture rising from its cell), and one just done, fading
    /// away (its name as kept, since when).
    rename_since: Option<Instant>,
    rename_fading: Option<(GalleryArtwork, String, Instant)>,
    /// The artwork (by folder) whose actions a swipe left shows, and the one asked about deleting.
    swiped: Option<String>,
    deleting: Option<String>,
    /// Exact receipt of the items the current delete confirmation named, never a later selection.
    delete_offer: Vec<crate::trash::Doomed>,
    /// The artwork (by folder) whose kept earlier version a right-click offered back, and the alert
    /// asking before it is put back (see `menrva_core`'s `previous.rs`).
    restoring: Option<String>,
    restore_alert: crate::alert::Alert,
    earlier_copy_job: Option<EarlierCopyJob>,
    earlier_copy_offer: Option<(String, menrva_core::EarlierCopyOffer)>,
    // A successful worker's exact destination, offered by the completion alert only.
    earlier_copy_destination: Option<String>,
    // An explicit reveal scrolls once. Its marker is separate and expires without
    // interfering with subsequent user scrolling or selection.
    earlier_copy_scroll: Option<String>,
    earlier_copy_mark: Option<(String, Instant)>,
    /// How far the drag on a cell has gone.
    dragged: egui::Vec2,
    /// Share's formats, open for these artworks, beside a swiped artwork's Share (or under
    /// Select's, where it last was).
    sharing: Option<(Vec<GalleryArtwork>, Option<Rect>, String)>,
    /// The folders of the artworks Share last looked at, and whether one of them is a model's.
    share_models: (Vec<String>, bool),
    share_button: Rect,
    /// The title row as last laid out for the window (what More's list holds), and where More is.
    header_fit: Option<GalleryHeaderFit>,
    more_button: Rect,
    /// What a hold lifted (by folder) and where it was taken (window points), and where the way
    /// back out of a stack is, to drop it there.
    lifted: Option<(String, Pos2)>,
    back: Rect,
    /// What was lifted and where its picture last sat, for when the gallery changes under the
    /// drag (a stack opened by resting on it, or left by resting on the way back); and what the
    /// drag rests on.
    lifted_entry: Option<GalleryEntry>,
    lifted_picture: Rect,
    rest: DragRest,
    /// Custom Canvas, open on a new canvas or a preset.
    custom: Option<crate::custom_canvas::CustomCanvas>,
    /// The preset row swiped open, and the one being dragged (and how far it is).
    preset_open: Option<usize>,
    preset_drag: Option<(usize, f32)>,
    /// What the app is, over the gallery, and its mark's picture once read.
    about: bool,
    mark: Option<TextureHandle>,
    /// Where each artwork's picture (by folder) was last drawn: what the gallery zooms into and
    /// out of as an artwork opens and closes.
    pictures: HashMap<String, Rect>,
    /// The box each artwork's picture was last fitted in.
    boxes: HashMap<String, Rect>,
    /// Pictures shrinking under a press, growing as they lift, or going back (by folder).
    lifts: HashMap<String, Lift>,
    /// A stack opening, its artworks flying out of its cell (where it was, since when); or left,
    /// its artworks flying back into it over the gallery coming back.
    opening_stack: Option<(Rect, Instant)>,
    leaving_stack: Option<LeavingStack>,
    /// Where each stack's cell was last drawn (by folder), and the cells drawn last frame: what
    /// flies back into a stack as it is left.
    stack_cells: HashMap<String, Rect>,
    drawn_cells: Vec<(GalleryEntry, Rect)>,
    #[cfg(test)]
    cell_widget_ids: HashMap<String, Id>,
}

/// A stack just left: its folder and name, its artworks and where each was, and since when.
struct LeavingStack {
    dir: String,
    name: String,
    cells: Vec<(GalleryEntry, Rect)>,
    since: Instant,
}

/// A stack's artworks flying out of its cell as it opens, and back into it (as the gallery grows
/// back from 0.8 of its size, fading in) as it is left (seconds, on springs); leaving, its name
/// fading out and the gallery's in.
const STACK_OPEN_S: f32 = 0.45;

/// Two fingers spread on an artwork: let go spread this much or more, it opens in Preview; it
/// shrinks no further than the least; let go, it settles in this long, seconds.
const SPREAD_OPEN: f32 = 1.35;
const SPREAD_LEAST: f32 = 0.6;
const SPREAD_SETTLE_S: f32 = 0.3;

/// An artwork two fingers are spreading open: its picture where it showed, how far the fingers
/// have spread and moved it, and once they let go, since when, from where, and whether it opens.
struct Spread {
    artwork: GalleryArtwork,
    from: Rect,
    scale: f32,
    moved: Vec2,
    let_go: Option<(Instant, Rect, bool)>,
}

impl Spread {
    /// Where the fingers have it: grown about its middle and moved with them.
    fn following(&self) -> Rect {
        Rect::from_center_size(self.from.center() + self.moved, self.from.size() * self.scale)
    }
}
/// Select's marks fading in and out (seconds).
const SELECT_FADE_S: f32 = 0.15;
const STACK_LEAVE_S: f32 = 0.3;
const STACK_GROW_FROM: f32 = 0.8;
const NAME_OUT_S: f32 = 0.07;
const TITLE_IN_S: f32 = 0.11;

/// A picture's size changing: from and to (times its size), since when, and how long (seconds).
struct Lift {
    from: f32,
    to: f32,
    since: Instant,
    secs: f32,
}

impl Lift {
    fn now(&self) -> f32 {
        let t = if self.secs > 0.0 { self.since.elapsed().as_secs_f32() / self.secs } else { 1.0 };
        self.from + (self.to - self.from) * crate::look::cubic_bezier(0.42, 0.0, 0.58, 1.0, t)
    }

    fn moving(&self) -> bool {
        self.since.elapsed().as_secs_f32() < self.secs
    }
}

/// Pressed, a picture waits a moment (so a scroll starting on it leaves it be), then shrinks;
/// held, it grows as it lifts; let go, it goes back (times its size, seconds).
const PRESS_DELAY_S: f64 = 0.1;
const PRESSED: (f32, f32) = (0.87, 0.15);
const LIFTED: (f32, f32) = (1.07, 0.25);
const DROPPED: (f32, f32) = (1.0, 0.25);

enum EarlierCopyJob {
    Checking { dir: String, task: std::thread::JoinHandle<Option<menrva_core::EarlierCopyOffer>> },
    Copying(std::thread::JoinHandle<Option<String>>),
}
impl EarlierCopyJob {
    fn finished(&self) -> bool {
        match self {
            Self::Checking { task, .. } => task.is_finished(),
            Self::Copying(task) => task.is_finished(),
        }
    }
}

impl Gallery {
    /// The app's gallery. Artworks kept in it that it can't show (a newer version's, or damaged)
    /// are told once, from the window's thread; they are kept as they are.
    pub fn new() -> Gallery {
        let gallery = Gallery::with_store(ArtworkStore::open(
            crate::files::app_dir().join("artworks").to_string_lossy().into_owned(),
        ));
        if let Some(said) = gallery.store.take_unreadable_said() {
            crate::files::tell_later(menrva_core::tr("Not every artwork can be shown"), &said);
        }
        gallery
    }

    /// The gallery of the artworks kept in `store`.
    pub(crate) fn with_store(store: Arc<ArtworkStore>) -> Gallery {
        let presets = presets_from_json(crate::kept_files::read(PRESETS));
        let mut gallery = Gallery {
            store,
            bringing: None,
            entries: Arc::new(Vec::new()),
            entry_stamps: HashMap::new(),
            thumbnail_refresh: 0,
            stack: None,
            thumbs: ThumbnailCache::new(),
            reading: Default::default(),
            reader: None,
            thumbnail_frame: None,
            thumbnail_request: 0,
            duplicating: Vec::new(),
            // (no test goes near the system's own trash: each says what it answers)
            locks: crate::held_artwork::locks(),
            deletes: crate::trash::Deletes::new(Box::new(|path| {
                if cfg!(test) { Err(crate::trash::Refused::Kept) } else { crate::trash::to_trash(path) }
            })),
            refused: Vec::new(),
            refused_alert: crate::alert::Alert::default(),
            asked_for_good: Vec::new(),
            elsewhere_alert: crate::alert::Alert::default(),
            in_hand: Arc::new(()),
            new_open: false,
            clipboard_picture: None,
            clipboard_look: None,
            clipboard_looked: None,
            presets_held: presets.clone(),
            presets,
            kinds: Vec::new(),
            screen_px: (1920, 1080),
            selecting: false,
            picked: Vec::new(),
            more_open: false,
            preview: None,
            played: None,
            sharp: None,
            spreading: None,
            alert: crate::alert::Alert::default(),
            pdf_alert: crate::alert::Alert::default(),
            pdf_for: None,
            dragged_out: None,
            renaming: None,
            renaming_stack: None,
            rename_since: None,
            rename_fading: None,
            swiped: None,
            deleting: None,
            delete_offer: Vec::new(),
            restoring: None,
            restore_alert: crate::alert::Alert::default(),
            earlier_copy_job: None,
            earlier_copy_offer: None,
            earlier_copy_destination: None,
            earlier_copy_scroll: None,
            earlier_copy_mark: None,
            dragged: egui::Vec2::ZERO,
            sharing: None,
            share_models: (Vec::new(), false),
            share_button: Rect::NOTHING,
            header_fit: None,
            more_button: Rect::NOTHING,
            lifted: None,
            back: Rect::NOTHING,
            lifted_entry: None,
            lifted_picture: Rect::NOTHING,
            rest: DragRest::default(),
            custom: None,
            preset_open: None,
            preset_drag: None,
            about: false,
            mark: None,
            pictures: HashMap::new(),
            boxes: HashMap::new(),
            lifts: HashMap::new(),
            opening_stack: None,
            leaving_stack: None,
            stack_cells: HashMap::new(),
            drawn_cells: Vec::new(),
            #[cfg(test)]
            cell_widget_ids: HashMap::new(),
        };
        gallery.refresh();
        gallery
    }

    /// The gallery shows: what a plugin brings in from its folder comes in, on a thread of its own
    /// (one at a time). With no plugin bringing anything in, nothing happens.
    pub fn bring_in(&mut self, plugins: &Arc<menrva_core::Plugins>) {
        if self.bringing.is_some() {
            return;
        }
        let (plugins, store) = (Arc::clone(plugins), Arc::clone(&self.store));
        let started =
            std::thread::Builder::new().name("bringing in".into()).spawn(move || plugins.gallery_opened(store));
        match started {
            Ok(thread) => self.bringing = Some(thread),
            Err(e) => log::error!("bringing artworks in from a folder: {e}"),
        }
    }

    /// Whether artworks are being brought in from a plugin's folder (the gallery looks again soon).
    pub fn bringing_in(&self) -> bool {
        self.bringing.is_some()
    }

    /// Once what a plugin brought in from its folder is in: the gallery read again if anything came,
    /// and what to tell once (a folder out of reach).
    pub fn brought(&mut self) -> Option<String> {
        if !self.bringing.as_ref().is_some_and(std::thread::JoinHandle::is_finished) {
            return None;
        }
        let brought = self.bringing.take()?.join().ok()?;
        if brought.added + brought.updated + brought.copies > 0 {
            self.thumbs.clear();
            // The new published generation refuses older mail even at matching path/time.
            // Keep the single bounded reader until its outstanding requests drain instead of
            // creating another decoding worker during each plugin refresh.
            self.refresh();
        }
        brought.notice
    }

    /// Reads what is in the gallery (or the stack open) again.
    pub fn refresh(&mut self) {
        let mut entries = self.store.list(self.folder());
        // the stack open is gone (its last artwork taken out): back to the gallery
        if self.stack.is_some() && entries.is_empty() {
            self.stack = None;
            entries = self.store.list(None);
        }
        self.publish_entries(entries);
    }

    /// Publish the listing and its thumbnail index together.
    fn publish_entries(&mut self, entries: Vec<GalleryEntry>) {
        self.entries = Arc::new(entries);
        self.entry_stamps = gallery_entry_stamps(&self.entries);
        // Both positive and negative receipts are rechecked lazily after a real
        // refresh. No filesystem walk of the cache, no decode for an unchanged
        // owner, and no stale image upload or display before verification.
        self.thumbnail_refresh = self.thumbnail_refresh.saturating_add(1);
    }

    /// Keeps the canvas sizes, with what another window changed in them.
    fn keep_presets(&mut self) {
        let read = |text| presets_from_json(Some(text));
        crate::kept_files::keep_list(PRESETS, &mut self.presets_held, &self.presets, read, menrva_core::presets_json);
    }

    /// The folder new artworks go in: the stack open's, or the gallery's.
    pub fn folder(&self) -> Option<String> {
        self.stack.as_ref().map(|s| s.0.clone())
    }

    /// How big the picture of `dir` is now (times its size), going to `to` in `secs` when that
    /// is new.
    fn lift(&mut self, ctx: &egui::Context, dir: &str, (to, secs): (f32, f32)) -> f32 {
        let lift =
            self.lifts.entry(dir.to_owned()).or_insert(Lift { from: 1.0, to: 1.0, since: Instant::now(), secs: 0.0 });
        if lift.to != to {
            *lift = Lift { from: lift.now(), to, since: Instant::now(), secs };
        }
        let now = lift.now();
        if lift.moving() {
            ctx.request_repaint();
        } else if to == 1.0 {
            self.lifts.remove(dir);
        }
        now
    }

    /// Where the artwork in folder `dir` was last drawn, if it was.
    pub fn picture_of(&self, dir: &str) -> Option<Rect> {
        self.pictures.get(dir).copied()
    }

    /// The artwork whose cell is under window point `at`, as last drawn (a stack's: none): where
    /// layers held over the gallery open.
    pub fn artwork_at(&self, at: egui::Pos2) -> Option<String> {
        self.drawn_cells.iter().find(|(_, r)| r.contains(at)).and_then(|(e, _)| match e {
            GalleryEntry::Artwork { artwork } => Some(artwork.dir.clone()),
            GalleryEntry::Stack { .. } => None,
        })
    }

    /// Where the artwork in folder `dir` (its canvas `size` pixels) will be drawn once it shows
    /// turned `turns` quarter turns clockwise (as its canvas was left), if its cell was drawn.
    pub fn picture_as(&self, dir: &str, size: (u32, u32), turns: u32) -> Option<Rect> {
        let shown = GalleryArtwork {
            dir: dir.to_owned(),
            name: String::new(),
            generated_untitled: false,
            width: size.0,
            height: size.1,
            modified_ms: 0,
            turns,
        };
        self.boxes.get(dir).map(|frame| Self::fitted(*frame, &shown)).or_else(|| self.picture_of(dir))
    }

    /// The gallery's own page (its header and grid), as the window's background.
    pub fn layer() -> egui::LayerId {
        egui::LayerId::new(Order::Background, Id::unique("gallery"))
    }

    /// The gallery's page over the canvas opening, moved by `transform` and shown `alpha`; nothing
    /// in it is touched.
    pub fn zooming(&mut self, ctx: &egui::Context, look: &mut Look, transform: egui::emath::TSTransform, alpha: f32) {
        ctx.set_transform_layer(egui::LayerId::new(Order::Foreground, Id::unique("gallery")), transform);
        self.thumbnail_begin_frame(ctx);
        self.page(ctx, look, Order::Foreground, alpha, true);
    }

    /// The gallery's page (its header and grid) over the whole window, `order` deep, shown
    /// `alpha`; `covered`, nothing in it is touched. What a tap in it asked for.
    fn page(&mut self, ctx: &egui::Context, look: &mut Look, order: Order, alpha: f32, covered: bool) -> Option<Asked> {
        let screen = ctx.content_rect();
        // shown at once, not faded in as a new area would be
        egui::Area::new(Id::unique("gallery"))
            .fixed_pos(screen.min)
            .order(order)
            .fade_in(false)
            .show(ctx, |ui| {
                ui.multiply_opacity(alpha);
                ui.allocate_rect(screen, Sense::hover());
                ui.painter().rect_filled(screen, 0, argb(BACKGROUND));
                let tapped = self.header(ui, look, screen);
                let grid = Rect::from_min_max(pos2(screen.left(), screen.top() + HEADER), screen.max);
                let asked = if self.entries.is_empty() {
                    let at = grid.center();
                    text(
                        ui.painter(),
                        at,
                        Align2::CENTER_CENTER,
                        tr("Tap + to start a new canvas"),
                        17.0,
                        Weight::Regular,
                        argb(TEXT),
                    );
                    tapped
                } else {
                    // a stack just left: the gallery grows back into place under its artworks
                    match self.leaving_stack.as_ref().map(|l| l.since.elapsed().as_secs_f32() / STACK_LEAVE_S) {
                        Some(t) if t < 1.0 => {
                            let e = crate::look::spring(STACK_LEAVE_S, 0.8, 0.0, t);
                            let s = STACK_GROW_FROM + (1.0 - STACK_GROW_FROM) * e;
                            let c = grid.center().to_vec2();
                            let grow = egui::emath::TSTransform::new(c * (1.0 - s), s);
                            ui.with_visual_transform(grow, |ui| {
                                ui.multiply_opacity(e.clamp(0.0, 1.0));
                                self.grid(ui, grid)
                            })
                            .inner
                            .or(tapped)
                        }
                        _ => self.grid(ui, grid).or(tapped),
                    }
                };
                if covered {
                    // over everything in it: taken before any of it sees a press
                    ui.allocate_rect(screen, Sense::click_and_drag());
                    return None;
                }
                asked
            })
            .inner
    }

    /// Shows the gallery over the whole window; returns what a tap asked for.
    pub fn show(&mut self, ctx: &egui::Context, look: &mut Look, colours: &crate::colours::Colours) -> Option<Asked> {
        self.thumbnail_begin_frame(ctx);
        self.duplicated(ctx);
        self.deleted(ctx);
        self.earlier_copy_poll(ctx);
        let screen = ctx.content_rect();
        // (nothing is touched while artworks are on their way into the trash: a moment, if at all)
        let mut asked = self.page(ctx, look, Order::Background, 1.0, self.deletes.under_way());
        self.stack_flights(ctx, look);
        self.follow_clipboard(ctx);
        if self.new_open && self.custom.is_none() {
            asked = self.new_canvas(ctx, look, screen).or(asked);
        }
        if let Some(custom) = self.custom.as_mut() {
            use crate::custom_canvas::Done;
            match custom.show(ctx, look, &colours.palettes, colours.harmony) {
                Some(Done::Cancel) => self.custom = None,
                // an edited preset is kept in its place; a new one goes at the end of the list
                // and is made into an artwork
                Some(Done::Made(p)) => {
                    let editing = custom.editing;
                    self.custom = None;
                    match editing.and_then(|i| self.presets.get_mut(i)) {
                        Some(kept) => *kept = p,
                        None => {
                            crate::custom_canvas::keep_last_made(&p);
                            self.presets.push(p.clone());
                            self.new_open = false;
                            asked = Some(Asked::New(p, self.folder()));
                        }
                    }
                    self.keep_presets();
                }
                None => {}
            }
        }
        if self.more_open {
            asked = self.more(ctx, look, screen).or(asked);
        }
        if self.about {
            self.about(ctx, screen);
        }
        if self.spreading.is_some() || ctx.input(|i| i.multi_touch().is_some()) {
            self.spread(ctx, screen);
        }
        if self.preview.is_some() {
            self.preview(ctx, look, screen);
        }
        if self.renaming.is_some() {
            self.rename(ctx, screen);
        }
        self.rename_fade(ctx, screen);
        if self.sharing.is_some() {
            asked = self.formats(ctx, look, screen).or(asked);
        }
        match self.alert.show(ctx, look) {
            Some(crate::alert::Answer::Action) => {
                // into the system's trash, where it can be got back (see `trash.rs`)
                let swipe = self.deleting.take().is_some();
                let approved = std::mem::take(&mut self.delete_offer);
                self.delete_doomed(approved);
                if !swipe {
                    self.end_selecting();
                }
            }
            Some(_) => {
                self.deleting = None;
                self.delete_offer.clear();
            }
            None => {}
        }
        if let Some(answer) = self.refused_alert.show(ctx, look) {
            self.refused_answered(answer);
        }
        let _ = self.elsewhere_alert.show(ctx, look);
        if let Some(answer) = self.restore_alert.show(ctx, look) {
            self.restore_answered(answer);
            ctx.request_repaint();
        }
        if let Some(answer) = self.pdf_alert.show(ctx, look)
            && let Some((list, group)) = self.pdf_for.take()
            && let Some(quality) = crate::alert::pdf_jpeg(answer)
        {
            asked = Some(Asked::SharePdf(list, quality, group));
        }
        if let Some(artwork) = self.dragged_out.take() {
            asked = Some(Asked::DragOut(artwork));
        }
        asked
    }

    /// What Select's actions act on now (the core's rules): the entries picked in the order
    /// shown, the artworks they hold, whether they can be stacked, what Delete asks (ending where
    /// they go: the system's trash).
    fn pick(&self) -> GalleryPick {
        self.pick_of(self.picked.clone())
    }

    /// [`Self::pick`] of the folders `picked`.
    fn pick_of(&self, picked: Vec<String>) -> GalleryPick {
        gallery_pick_ending(self.entries.as_ref().clone(), picked, self.stack.is_some(), tr(crate::trash::DELETED_GO))
    }

    /// Selecting, a tap on the artwork or stack in `dir` picks it, or lets it go.
    fn toggle_pick(&mut self, dir: &str) {
        if let Some(at) = self.picked.iter().position(|d| d == dir) {
            self.picked.remove(at);
        } else {
            self.picked.push(dir.to_owned());
        }
    }

    fn end_selecting(&mut self) {
        self.selecting = false;
        self.picked.clear();
        self.more_open = false;
        self.refresh();
    }

    /// Whether `action` can act on what is picked now.
    fn can(&self, action: SelectAction) -> bool {
        match action {
            SelectAction::Stack => self.pick().can_stack,
            SelectAction::More => true,
            _ => !self.pick().dirs.is_empty(),
        }
    }

    fn act(&mut self, action: SelectAction) {
        if !self.can(action) {
            return;
        }
        let pick = self.pick();
        match action {
            // the first stack picked takes in the rest; with none, a new stack
            SelectAction::Stack => {
                // all of them or none: short of one, the rest would be a stack never asked for
                let all = pick.dirs.len();
                let dirs = self.not_open_elsewhere(pick.dirs, tr("Menrva"));
                if dirs.len() < all {
                    return;
                }
                self.store.stack_picked(dirs);
                self.end_selecting();
            }
            SelectAction::Preview => {
                self.more_open = false;
                self.preview = Some((pick.artworks, 0, false, 0.0));
            }
            // a stack whole, beside itself
            SelectAction::Duplicate => {
                self.duplicate(pick.dirs);
                self.end_selecting();
            }
            SelectAction::Delete => {
                self.delete_offer = self.capture_delete(pick.dirs);
                self.alert.open(&pick.delete_title, &pick.delete_message, tr("Delete"), Some(&icons::TRASH));
            }
            SelectAction::More => self.more_open = !self.more_open,
            // several go into one PDF, named after the stack they are in (or the one picked alone)
            SelectAction::Share => {
                let alone = match pick.dirs.as_slice() {
                    [one] => self.entries.iter().find_map(|e| match e {
                        GalleryEntry::Stack { dir, name, .. } if dir == one => Some(name.clone()),
                        _ => None,
                    }),
                    _ => None,
                };
                let group = alone.or_else(|| self.stack.as_ref().map(|(_, name)| name.clone()));
                self.sharing = Some((pick.artworks, None, group.unwrap_or_else(|| GROUP.to_owned())));
            }
        }
    }

    /// The title row laid out for the window (the core's rules): the buttons that fit, the rest
    /// under More, the title on one line shrunk to fit beside them.
    fn header_fit(&mut self, ui: &Ui, screen: Rect) -> GalleryHeaderFit {
        let title = self.stack.as_ref().map_or("Menrva", |s| s.1.as_str()).to_owned();
        let own = crate::look::layout_no_wrap(ui.painter(), title, Weight::Bold.font(36.0), Color32::WHITE).size();
        // in a stack the name follows the way back; selecting, it stands alone
        let title_x = if self.stack.is_some() && !self.selecting { 60.0 } else { 32.0 };
        let fit = gallery_header_fit(
            screen.width(),
            title_x,
            own.x,
            self.selecting,
            screen.width() > screen.height(),
            self.stack.is_some(),
        );
        self.header_fit = Some(fit.clone());
        fit
    }

    /// A capsule button's face in `button`: its name, or (More alone in the capsule) its glyph.
    fn capsule_label(ui: &Ui, look: &mut Look, button: Rect, label: &str, alone: bool, ink: Color32) {
        if alone {
            look.icon(ui, &icons::MORE, button.center(), 24.0, ink);
        } else {
            text(ui.painter(), button.center(), Align2::CENTER_CENTER, label, 16.0, Weight::Regular, ink);
        }
    }

    /// Select's title row: the title, then (on a wide window) Stack, Preview, Share, Duplicate and
    /// Delete (in a stack no Stack), or Share, Delete and More, or in a narrow window More alone,
    /// each dimmed until it can act; then the blue round button that ends selecting.
    fn select_header(&mut self, ui: &Ui, look: &mut Look, screen: Rect) {
        let top = screen.top();
        let fit = self.header_fit(ui, screen);
        let title = self.stack.as_ref().map_or("Menrva", |s| s.1.as_str()).to_owned();
        title_text(ui, pos2(screen.left() + 32.0, top + 11.0), Align2::LEFT_TOP, &title, argb(TITLE), &fit);
        let painter = ui.painter();
        let done = Rect::from_min_size(pos2(screen.right() - 20.0 - 44.0, top + 10.0), vec2(44.0, 45.0));
        let capsule =
            Rect::from_min_size(pos2(screen.left() + fit.capsule_left, top + 10.0), vec2(fit.capsule_width, 45.0));
        painter.rect_filled(capsule, 22.5, argb(CAPSULE));
        painter.rect_stroke(capsule, 22.5, Stroke::new(1.0, argb(CAPSULE_EDGE)), egui::StrokeKind::Inside);
        let mut x = capsule.left();
        let mut chosen = None;
        let alone = fit.buttons.len() == 1;
        let mut shared = false;
        for b in &fit.buttons {
            let action = select_action(b.action);
            let button = Rect::from_min_size(pos2(x, capsule.top()), vec2(b.width, 45.0));
            let ink = if self.can(action) { argb(TITLE) } else { argb(SIZE) };
            Self::capsule_label(ui, look, button, &b.label, alone, ink);
            match action {
                SelectAction::Share => {
                    self.share_button = button;
                    shared = true;
                }
                SelectAction::More => self.more_button = button,
                _ => {}
            }
            if ui.interact(button, ui.scope_id().with(("select", b.label.as_str())), Sense::click()).clicked() {
                chosen = Some(action);
            }
            x += b.width;
        }
        // Share in More's list: its formats hang from More
        if !shared {
            self.share_button = self.more_button;
        }
        let painter = ui.painter();
        painter.rect_filled(done, 22.0, argb(DONE_FILL));
        look.icon(ui, &icons::DONE_TICK, done.center(), 40.0, Color32::WHITE);
        if ui.interact(done, ui.scope_id().with("select done"), Sense::click()).clicked() {
            self.end_selecting();
        }
        if let Some(action) = chosen {
            self.act(action);
        }
    }

    /// More's list, under More, of what the title row has no room for: selecting, Preview, Stack
    /// (two or more; none in a stack) and Duplicate, and in a narrow window Share and Delete too;
    /// else Import and Photo, and in a narrow window Select too. What a tap on one asked for.
    fn more(&mut self, ctx: &egui::Context, look: &mut Look, screen: Rect) -> Option<Asked> {
        let rows: Vec<(GalleryAction, &str)> = match &self.header_fit {
            Some(fit) if !fit.more.is_empty() => fit.more.iter().map(|&a| (a, action_label(a))).collect(),
            _ => {
                self.more_open = false;
                return None;
            }
        };
        let width = 250.0;
        let more_x = self.more_button.center().x;
        let left = crate::panel::within(more_x - width / 2.0, screen.left() + 4.0, screen.right() - 4.0 - width);
        let n = rows.len() as f32;
        let height = panel::ARROW_HEIGHT + 14.0 + 29.0 + 12.0 + 44.0 * n + (n - 1.0) + 12.0;
        let rect = Rect::from_min_size(pos2(left, screen.top() + 57.0), vec2(width, height));
        let mut chosen = None;
        let mut close = false;
        egui::Area::new(Id::unique("more options")).fixed_pos(screen.min).order(Order::Foreground).show(ctx, |ui| {
            close = ui.allocate_rect(screen, Sense::click()).clicked();
            ui.interact(rect, ui.scope_id().with("panel"), Sense::click_and_drag());
            let body = panel::solid_frame(
                ui,
                look,
                "more options",
                rect,
                more_x - left,
                false,
                panel::POPOVER_CORNER,
                POPOVER,
            );
            let ink = argb(PANEL_TITLE);
            text(
                ui.painter(),
                pos2(body.left() + 24.0, body.top() + 14.0),
                Align2::LEFT_TOP,
                tr("More Options"),
                24.0,
                Weight::Bold,
                ink,
            );
            let group = Rect::from_min_size(
                pos2(body.left() + 10.0, body.top() + 14.0 + 29.0 + 12.0),
                vec2(width - 20.0, 44.0 * n + (n - 1.0)),
            );
            ui.painter().rect_filled(group, 18.0, argb(ACTIONS_GROUP));
            for (i, &(action, label)) in rows.iter().enumerate() {
                let select = select_action(action);
                let row =
                    Rect::from_min_size(pos2(group.left(), group.top() + 45.0 * i as f32), vec2(group.width(), 44.0));
                if i > 0 {
                    let line = Rect::from_min_size(pos2(row.left(), row.top() - 1.0), vec2(row.width(), 1.0));
                    ui.painter().rect_filled(line, 0, argb(ACTIONS_SEPARATOR));
                }
                let on = matches!(action, GalleryAction::Select | GalleryAction::Import | GalleryAction::Photo)
                    || self.can(select);
                let colour = if on { ink } else { argb(ACTIONS_DISABLED) };
                text(
                    ui.painter(),
                    pos2(row.left() + 16.0, row.center().y),
                    Align2::LEFT_CENTER,
                    label,
                    17.0,
                    Weight::Regular,
                    colour,
                );
                if on && ui.interact(row, ui.scope_id().with(("more", i)), Sense::click()).clicked() {
                    chosen = Some(action);
                }
            }
        });
        if close {
            self.more_open = false;
        }
        let action = chosen?;
        self.more_open = false;
        match action {
            GalleryAction::Select => {
                self.selecting = true;
                self.new_open = false;
                None
            }
            GalleryAction::Import => Some(Asked::Import(self.folder())),
            GalleryAction::Photo => Some(Asked::Photo(self.folder())),
            other => {
                self.act(select_action(other));
                None
            }
        }
    }

    /// Renaming an artwork: it shows at the top middle, larger, over the gallery faded back, with
    /// its name in a field under it, all of it chosen. Enter, Escape or a tap away keeps the name
    /// (an empty one keeps the old).
    /// The artwork done renaming fading away (0.15 s), as it was left.
    fn rename_fade(&mut self, ctx: &egui::Context, screen: Rect) {
        let Some((a, name, since)) = self.rename_fading.clone() else { return };
        let t = since.elapsed().as_secs_f32() / RENAME_FADE_S;
        if t >= 1.0 {
            self.rename_fading = None;
            return;
        }
        ctx.request_repaint();
        let alpha = 1.0 - crate::look::cubic_bezier(0.42, 0.0, 0.58, 1.0, t);
        egui::Area::new(Id::unique("renamed artwork")).fixed_pos(screen.min).order(Order::Foreground).show(ctx, |ui| {
            ui.multiply_opacity(alpha);
            let (picture, field) = Self::rename_places(&a, screen);
            ui.painter().rect_filled(screen, 0, argb(RENAME_VEIL));
            self.thumbnail(ui, picture, &a, 0.0);
            ui.painter().rect_filled(field, 10.0, argb(RENAME_FIELD_FILL));
            text(ui.painter(), field.center(), Align2::CENTER_CENTER, &name, 17.0, Weight::Regular, Color32::WHITE);
        });
    }

    /// Where renaming shows an artwork's picture (fitted in its frame, centred across the top) and
    /// the field under it.
    fn rename_places(a: &GalleryArtwork, screen: Rect) -> (Rect, Rect) {
        let (fw, fh) = (RENAME_FRAME.0 - RENAME_MARGIN * 2.0, RENAME_FRAME.1 - RENAME_MARGIN * 2.0);
        let ratio = shown_ratio(a);
        let (aw, ah) = if ratio > fw / fh { (fw, fw / ratio) } else { (fh * ratio, fh) };
        let top = screen.top() + RENAME_TOP + (RENAME_FRAME.1 - ah) / 2.0;
        let picture = Rect::from_min_size(pos2(screen.center().x - aw / 2.0, top), vec2(aw, ah));
        let field_top = screen.top() + RENAME_TOP + RENAME_FRAME.1 + RENAME_GAP;
        let field = Rect::from_min_size(
            pos2(screen.center().x - RENAME_FIELD.0 / 2.0, field_top),
            vec2(RENAME_FIELD.0, RENAME_FIELD.1),
        );
        (picture, field)
    }

    fn rename(&mut self, ctx: &egui::Context, screen: Rect) {
        let Some((a, mut name, mut focused, initial)) = self.renaming.take() else { return };
        let mut done = false;
        // the picture rises from its cell to the top (0.3 s), the field showing as it comes
        let since = *self.rename_since.get_or_insert_with(Instant::now);
        let t = since.elapsed().as_secs_f32() / RENAME_RISE_S;
        let rise = crate::look::cubic_bezier(0.42, 0.0, 0.58, 1.0, t);
        if t < 1.0 {
            ctx.request_repaint();
        }
        egui::Area::new(Id::unique("rename artwork")).fixed_pos(screen.min).order(Order::Foreground).show(ctx, |ui| {
            done = ui.allocate_rect(screen, Sense::click()).clicked();
            ui.painter().rect_filled(screen, 0, argb(RENAME_VEIL));
            let (picture, field) = Self::rename_places(&a, screen);
            let from = self.picture_of(&a.dir).unwrap_or(picture);
            let at = Rect::from_min_max(from.min.lerp(picture.min, rise), from.max.lerp(picture.max, rise));
            self.thumbnail(ui, at, &a, 0.0);
            ui.painter().rect_filled(field, 10.0, argb(RENAME_FIELD_FILL).gamma_multiply(rise));
            let inner = field.shrink2(vec2(12.0, 0.0));
            let mut output = egui::TextEdit::singleline(&mut name)
                .font(Weight::Regular.font(17.0))
                .text_color(Color32::WHITE)
                .frame(egui::Frame::NONE)
                .margin(vec2(0.0, 0.0))
                .align(Align2::CENTER_CENTER)
                .desired_width(inner.width())
                .char_limit(256)
                .show(&mut {
                    let mut child = ui.new_child(
                        UiBuilder::new().max_rect(Rect::from_center_size(inner.center(), vec2(inner.width(), 22.0))),
                    );
                    child.multiply_opacity(rise);
                    child
                });
            if !focused {
                output.response.request_focus();
                let all = egui::text::CCursorRange::two(
                    egui::text::CCursor::new(0),
                    egui::text::CCursor::new(name.chars().count()),
                );
                output.state.cursor.set_char_range(Some(all));
                output.state.store(ui.ctx(), output.response.id);
                focused = true;
            } else if output.response.lost_focus() {
                done = true;
            }
        });
        if done {
            let edited = name != initial && !name.trim().is_empty();
            let kept = if edited { name.trim().to_owned() } else { initial.clone() };
            self.rename_since = None;
            self.rename_fading = Some((a.clone(), kept.clone(), Instant::now()));
            match self.renaming_stack.take() {
                Some(stack) => self.store.rename_stack(stack, kept),
                None if edited => self.store.rename(a.dir, kept),
                None => {}
            }
            self.refresh();
        } else {
            self.renaming = Some((a, name, focused, initial));
        }
    }

    /// What the app is, over the gallery under a near-black veil: its mark 300 across in its
    /// field, its name and its version; the round button at the top right (or Escape) closes it.
    fn about(&mut self, ctx: &egui::Context, screen: Rect) {
        if self.mark.is_none() {
            let bytes = include_bytes!("../../android/app/src/main/res/drawable-nodpi/procraft_mark.png");
            let image = crate::files::png_rgba(bytes)
                .map(|(w, h, rgba)| egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba));
            self.mark = image.map(|i| ctx.load_texture("app mark", i, egui::TextureOptions::LINEAR));
        }
        let mut close = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        egui::Area::new(Id::unique("about")).fixed_pos(screen.min).order(Order::Foreground).show(ctx, |ui| {
            ui.allocate_rect(screen, Sense::click_and_drag());
            ui.painter().rect_filled(screen, 0, argb(ABOUT_VEIL));
            let field = Rect::from_min_size(pos2(screen.center().x - 150.0, screen.top() + 95.0), vec2(300.0, 300.0));
            ui.painter().rect_filled(field, 67.0, argb(ABOUT_FIELD));
            if let Some(t) = &self.mark {
                // the mark drawn 450 across, the field showing its middle 300
                let uv = Rect::from_min_max(pos2(75.0 / 450.0, 75.0 / 450.0), pos2(375.0 / 450.0, 375.0 / 450.0));
                ui.painter().add(egui::epaint::RectShape::filled(field, 67, Color32::WHITE).with_texture(t.id(), uv));
            }
            let name = text(
                ui.painter(),
                pos2(field.center().x, field.bottom() + 12.0),
                Align2::CENTER_TOP,
                tr("Menrva"),
                64.0,
                Weight::Bold,
                Color32::WHITE,
            );
            let version = concat!("Version ", env!("PROCRAFT_VERSION"));
            text(
                ui.painter(),
                pos2(field.center().x, name.bottom() + 14.0),
                Align2::CENTER_TOP,
                version,
                13.0,
                Weight::Regular,
                argb(ABOUT_INK),
            );
            let at = pos2(field.center().x - ABOUT_BUTTON.0 / 2.0, field.top() + ABOUT_BUTTON_DOWN);
            let recovery = Rect::from_min_size(at, vec2(ABOUT_BUTTON.0, ABOUT_BUTTON.1));
            ui.painter().rect_filled(recovery, 8.0, argb(ABOUT_BUTTON_FILL));
            let ink = argb(ABOUT_BUTTON_INK);
            text(
                ui.painter(),
                recovery.center(),
                Align2::CENTER_CENTER,
                tr("Start Gallery Recovery"),
                15.0,
                Weight::Regular,
                ink,
            );
            // nothing is looked through while a file is still being written
            let tapped = ui.interact(recovery, ui.scope_id().with("about recovery"), Sense::click()).clicked();
            if tapped && !crate::files::still_writing() {
                self.store.recover_lost_artworks();
                self.refresh();
                close = true;
            }
            let button = Rect::from_min_size(pos2(screen.right() - 31.5 - 22.5, screen.top() + 31.0), vec2(22.5, 22.5));
            ui.painter().circle_filled(button.center(), 11.25, argb(ABOUT_CLOSE));
            let (c, d) = (button.center(), 4.0);
            let stroke = Stroke::new(1.8, argb(ABOUT_CLOSE_INK));
            ui.painter().line_segment([c - vec2(d, d), c + vec2(d, d)], stroke);
            ui.painter().line_segment([c + vec2(d, -d), c + vec2(-d, d)], stroke);
            close |= ui.interact(button.expand(10.0), ui.scope_id().with("about close"), Sense::click()).clicked();
        });
        if close {
            self.about = false;
        }
    }

    /// The picked artworks one at a time over the whole window, on black: a drag across goes to
    /// the next or the last, a tap shows (or hides) the close button and the arrows.
    /// Two fingers spread on an artwork (a touch screen's): its picture follows them out of its
    /// place as the gallery darkens; let go, it settles fitted over black and opens in Preview
    /// among the gallery's artworks or, spread too little, goes back into its place (as the
    /// tablet's).
    fn spread(&mut self, ctx: &egui::Context, screen: Rect) {
        let touch = ctx.input(|i| i.multi_touch());
        if self.spreading.is_none() {
            let Some(t) = touch.filter(|t| t.num_touches == 2) else { return };
            if self.selecting || self.preview.is_some() || self.lifted.is_some() {
                return;
            }
            let found = self.entries.iter().find_map(|e| match e {
                GalleryEntry::Artwork { artwork } => {
                    self.pictures.get(&artwork.dir).filter(|r| r.contains(t.start_pos)).map(|r| (artwork.clone(), *r))
                }
                _ => None,
            });
            let Some((artwork, from)) = found else { return };
            self.spreading = Some(Spread { artwork, from, scale: 1.0, moved: Vec2::ZERO, let_go: None });
        }
        let Some(s) = self.spreading.as_mut() else { return };
        match (touch, s.let_go) {
            (Some(t), None) => {
                s.scale = (s.scale * t.zoom_delta).max(SPREAD_LEAST);
                s.moved += t.translation_delta;
            }
            (None, None) => s.let_go = Some((Instant::now(), s.following(), s.scale >= SPREAD_OPEN)),
            _ => {}
        }
        // fitted to the screen, as Preview shows it
        let fitted = Self::fitted(screen, &s.artwork);
        let full = fitted.translate(vec2(0.0, screen.center().y - fitted.center().y));
        let (rect, settled) = match s.let_go {
            None => (s.following(), None),
            Some((since, held, opens)) => {
                let t = (since.elapsed().as_secs_f32() / SPREAD_SETTLE_S).min(1.0);
                let e = crate::look::cubic_bezier(0.0, 0.0, 0.58, 1.0, t);
                let to = if opens { full } else { s.from };
                (Rect::from_min_max(held.min.lerp(to.min, e), held.max.lerp(to.max, e)), (t >= 1.0).then_some(opens))
            }
        };
        let from = s.from;
        let artwork = s.artwork.clone();
        // how near the whole screen it is: the gallery darkens as far
        let near = ((rect.width() - from.width()) / (full.width() - from.width()).max(1.0)).clamp(0.0, 1.0);
        let texture = self.texture(ctx, &artwork);
        egui::Area::new(Id::unique("gallery spread")).fixed_pos(screen.min).order(Order::Foreground).show(ctx, |ui| {
            ui.painter().rect_filled(screen, 0, Color32::BLACK.gamma_multiply(near));
            if let Some(t) = texture {
                egui::Image::new(egui::load::SizedTexture::new(t, rect.size()))
                    .corner_radius(8.0 * (1.0 - near))
                    .paint_at(ui, rect);
            }
        });
        ctx.request_repaint();
        if let Some(opens) = settled {
            self.spreading = None;
            if opens {
                let all: Vec<GalleryArtwork> = self
                    .entries
                    .iter()
                    .filter_map(|e| match e {
                        GalleryEntry::Artwork { artwork } => Some(artwork.clone()),
                        _ => None,
                    })
                    .collect();
                let index = all.iter().position(|a| a.dir == artwork.dir).unwrap_or(0);
                self.preview = Some((all, index, false, 0.0));
            }
        }
    }

    fn preview(&mut self, ctx: &egui::Context, look: &mut Look, screen: Rect) {
        let Some((list, index, controls, moved)) = self.preview.take() else { return };
        let Some(a) = list.get(index).cloned() else { return };
        let (mut index, mut controls, mut moved, mut closed) = (index, controls, moved, false);
        egui::Area::new(Id::unique("preview")).fixed_pos(screen.min).order(Order::Foreground).show(ctx, |ui| {
            let response = ui.allocate_rect(screen, Sense::click_and_drag());
            ui.painter().rect_filled(screen, 0, Color32::BLACK);
            self.play(ctx, &a);
            let frame = self.played.as_ref().and_then(Played::frame);
            let sharp = self.sharp(ctx, &a, screen);
            if let Some(t) = frame.or(sharp).or_else(|| self.texture(ctx, &a)) {
                let picture = Self::fitted(screen, &a);
                let picture = picture.translate(vec2(0.0, screen.center().y - picture.center().y));
                let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                ui.painter().image(t, picture, uv, Color32::WHITE);
            }
            if response.drag_started() {
                moved = 0.0;
            }
            moved += response.drag_delta().x;
            if response.drag_stopped() {
                if moved < -60.0 && index + 1 < list.len() {
                    index += 1;
                } else if moved > 60.0 && index > 0 {
                    index -= 1;
                }
            } else if response.clicked() {
                controls = !controls;
            }
            if controls {
                // a light disc with a black cross, 41 in from the top right
                let close = Rect::from_center_size(pos2(screen.right() - 41.0, screen.top() + 22.0), vec2(44.0, 44.0));
                ui.painter().circle_filled(close.center(), 23.5 / 2.0, argb(PREVIEW_CLOSE));
                look.icon(ui, &icons::CROSS, close.center(), 15.0, Color32::BLACK);
                closed = ui.interact(close, ui.scope_id().with("preview close"), Sense::click()).clicked();
                for (left, step) in [(true, -1i64), (false, 1)] {
                    let x = if left { screen.left() + 18.0 + 22.0 } else { screen.right() - 18.0 - 22.0 };
                    let button = Rect::from_center_size(pos2(x, screen.center().y), vec2(44.0, 60.0));
                    let (w, h) = (13.5, 23.5);
                    let (tip, back) = if left { (x - w / 2.0, x + w / 2.0) } else { (x + w / 2.0, x - w / 2.0) };
                    let y = screen.center().y;
                    let stroke = Stroke::new(4.0, argb(PREVIEW_ARROW));
                    ui.painter().line_segment([pos2(back, y - h / 2.0), pos2(tip, y)], stroke);
                    ui.painter().line_segment([pos2(tip, y), pos2(back, y + h / 2.0)], stroke);
                    if ui.interact(button, ui.scope_id().with(("preview arrow", left)), Sense::click()).clicked() {
                        index = (index as i64 + step).clamp(0, list.len() as i64 - 1) as usize;
                    }
                }
            }
            if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                closed = true;
            }
        });
        if closed {
            self.played = None;
            self.sharp = None;
        } else {
            self.preview = Some((list, index, controls, moved));
        }
    }

    /// Preview's artwork `a` drawn whole for `screen` (points) at a pixel of its own a screen
    /// pixel, where that shows more than its thumbnail: made on a thread of its own the first
    /// time (one at a time; again only for a larger window), the thumbnail shown till then.
    fn sharp(&mut self, ctx: &egui::Context, a: &GalleryArtwork, screen: Rect) -> Option<egui::TextureId> {
        let ppp = ctx.pixels_per_point();
        let (bw, bh) = ((screen.width() * ppp).round() as u32, (screen.height() * ppp).round() as u32);
        let (w, h) = if a.turns % 2 == 1 { (a.height, a.width) } else { (a.width, a.height) };
        let side = menrva_core::preview_side(w, h, bw, bh);
        if side <= THUMBNAIL_SIDE {
            return None;
        }
        if self.entry_stamps.get(&a.dir) != Some(&a.modified_ms) {
            self.sharp = None;
            return None;
        }
        if self
            .sharp
            .as_ref()
            .is_some_and(|s| s.refresh != self.thumbnail_refresh && !s.owner.still_current(&s.dir, s.modified_ms))
        {
            self.sharp = None;
        }
        let again = self
            .sharp
            .as_ref()
            .is_none_or(|s| s.dir != a.dir || s.modified_ms != a.modified_ms || (s.read.is_none() && side > s.side));
        if again {
            self.sharp = Sharp::start(a, side, Arc::clone(&self.in_hand), self.thumbnail_refresh);
        }
        let sharp = self.sharp.as_mut()?;
        sharp.refresh = self.thumbnail_refresh;
        sharp.texture(ctx)
    }

    /// Preview's artwork `a`, if it is animated: its frames read on a thread, then played as its
    /// settings say (its thumbnail shows until then).
    fn play(&mut self, ctx: &egui::Context, a: &GalleryArtwork) {
        if self.entry_stamps.get(&a.dir) != Some(&a.modified_ms) {
            self.played = None;
            return;
        }
        if self
            .played
            .as_ref()
            .is_some_and(|p| p.refresh != self.thumbnail_refresh && !p.owner.still_current(&p.dir, p.modified_ms))
        {
            self.played = None;
        }
        if self.played.as_ref().is_none_or(|p| p.dir != a.dir || p.modified_ms != a.modified_ms) {
            let side = self.screen_px.0.max(self.screen_px.1);
            self.played = Played::start(a, side, Arc::clone(&self.in_hand), self.thumbnail_refresh);
        }
        if let Some(p) = self.played.as_mut() {
            p.refresh = self.thumbnail_refresh;
            p.go_on(ctx);
        }
    }

    /// The app's name (in a stack, the way back and its name), then Select, Import and Photo in a
    /// capsule, and +; in a narrow window some or all of them under More, the title shrunk to fit.
    fn header(&mut self, ui: &Ui, look: &mut Look, screen: Rect) -> Option<Asked> {
        if self.selecting {
            self.select_header(ui, look, screen);
            return None;
        }
        let fit = self.header_fit(ui, screen);
        let painter = ui.painter();
        let top = screen.top();
        if let Some((_, name)) = self.stack.clone() {
            let row = Rect::from_min_size(pos2(screen.left() + 20.0, top + 12.0), vec2(40.0, 41.0));
            self.back = row.union(row.translate(vec2(300.0, 0.0)));
            let response = ui.interact(self.back, ui.scope_id().with("back"), Sense::click());
            // blue while touched, or while something dragged is over it, to take it out
            let over =
                self.lifted.is_some() && ui.input(|i| i.pointer.latest_pos()).is_some_and(|p| self.back.contains(p));
            let lit = response.is_pointer_button_down_on() || over;
            let ink = if lit { argb(crate::look::pc::ACCENT) } else { argb(TITLE) };
            look.icon(ui, &icons::CHEVRON_LEFT, row.center(), 28.0, ink);
            title_text(ui, pos2(row.right(), row.center().y), Align2::LEFT_CENTER, &name, ink, &fit);
            if response.clicked() {
                self.leave_stack();
            }
        } else {
            // a stack just left: its name fades out as the gallery's fades in
            let ease = |t: f32| crate::look::cubic_bezier(0.42, 0.0, 0.58, 1.0, t);
            let left = self.leaving_stack.as_ref().map(|l| (l.name.clone(), l.since.elapsed().as_secs_f32()));
            let title_in = left.as_ref().map_or(1.0, |(_, t)| ease(t / TITLE_IN_S));
            if let Some((name, t)) = &left
                && *t < NAME_OUT_S
            {
                let ink = argb(TITLE).gamma_multiply(1.0 - ease(t / NAME_OUT_S));
                let row = Rect::from_min_size(pos2(screen.left() + 20.0, top + 12.0), vec2(40.0, 41.0));
                look.icon(ui, &icons::CHEVRON_LEFT, row.center(), 28.0, ink);
                text(painter, pos2(row.right(), row.center().y), Align2::LEFT_CENTER, name, 36.0, Weight::Bold, ink);
            }
            let name = title_text(
                ui,
                pos2(screen.left() + 32.0, top + 11.0),
                Align2::LEFT_TOP,
                tr("Menrva"),
                argb(TITLE).gamma_multiply(title_in),
                &fit,
            );
            // the app's name tapped: what it is and its version
            if ui.interact(name, ui.scope_id().with("about"), Sense::click()).clicked() {
                self.about = true;
            }
        }
        let plus = Rect::from_min_size(pos2(screen.right() - 20.0 - 44.0, top + 10.0), vec2(44.0, 45.0));
        let capsule =
            Rect::from_min_size(pos2(screen.left() + fit.capsule_left, top + 10.0), vec2(fit.capsule_width, 45.0));
        painter.rect_filled(capsule, 22.5, argb(CAPSULE));
        painter.rect_stroke(capsule, 22.5, Stroke::new(1.0, argb(CAPSULE_EDGE)), egui::StrokeKind::Inside);
        let mut x = capsule.left();
        let mut asked = None;
        let alone = fit.buttons.len() == 1;
        for b in &fit.buttons {
            let button = Rect::from_min_size(pos2(x, capsule.top()), vec2(b.width, 45.0));
            Self::capsule_label(ui, look, button, &b.label, alone, argb(TEXT));
            if b.action == GalleryAction::More {
                self.more_button = button;
            }
            if ui.interact(button, ui.scope_id().with(b.label.as_str()), Sense::click()).clicked() {
                asked = match b.action {
                    GalleryAction::Import => Some(Asked::Import(self.folder())),
                    GalleryAction::Photo => Some(Asked::Photo(self.folder())),
                    GalleryAction::More => {
                        self.more_open = !self.more_open;
                        None
                    }
                    _ => {
                        self.selecting = true;
                        self.new_open = false;
                        None
                    }
                };
            }
            x += b.width;
        }
        let painter = ui.painter();
        let disc = Rect::from_center_size(plus.center(), vec2(42.0, 42.0));
        painter.rect_filled(disc, 21.0, argb(CAPSULE));
        painter.rect_stroke(disc, 21.0, Stroke::new(1.0, argb(CAPSULE_EDGE)), egui::StrokeKind::Inside);
        look.icon(ui, &icons::ADD, plus.center(), 40.0, argb(TEXT));
        if ui.interact(plus, ui.scope_id().with("new canvas"), Sense::click()).clicked() {
            self.new_open = !self.new_open;
        }
        asked
    }

    /// The artworks and stacks, three across (four on a wide window, fewer and bigger on a narrow
    /// one), scrolling.
    fn grid(&mut self, ui: &mut Ui, rect: Rect) -> Option<Asked> {
        let columns = gallery_columns(rect.width(), rect.width() > rect.height() + HEADER).max(1) as usize;
        let pitch = rect.width() / columns as f32;
        let rows = self.entries.len().div_ceil(columns);
        let mut asked = None;
        let mut into_stack = false;
        let entries = Arc::clone(&self.entries);
        let root = self.store.root();
        // The window owns Alt+Enter fullscreen off a Mac. egui also turns Enter
        // on a focused clickable cell into a click, irrespective of modifiers.
        let fullscreen_enter = !cfg!(target_os = "macos")
            && ui.input(|input| {
                input.events.iter().any(|event| {
                    matches!(event,
                egui::Event::Key { key: egui::Key::Enter, pressed: true, modifiers, .. }
                    if modifiers.alt && !modifiers.ctrl && !modifiers.mac_cmd)
                })
            });
        #[cfg(test)]
        self.cell_widget_ids.clear();
        // the cells laid out this frame, for where a drag would land
        let mut cells: Vec<(usize, Rect)> = Vec::new();
        let mut drawn = Vec::new();
        // a stack opening: its artworks fly out of its cell to their places
        let opening = self.opening_stack.and_then(|(from, since)| {
            let t = since.elapsed().as_secs_f32() / STACK_OPEN_S;
            (t < 1.0).then(|| (from, crate::look::spring(STACK_OPEN_S, 0.8, 0.0, t)))
        });
        if opening.is_some() {
            ui.ctx().request_repaint();
        } else {
            self.opening_stack = None;
        }
        if let Some((_, until)) = self.earlier_copy_mark.as_ref() {
            if let Some(left) = until.checked_duration_since(Instant::now()) {
                ui.ctx().request_repaint_after(left);
            } else {
                self.earlier_copy_mark = None;
            }
        }
        // Resolve from the current immutable listing, before visible-range
        // culling. This offset also stops the scroll wrapper's kinetic motion.
        let reveal = self.earlier_copy_scroll.take().and_then(|destination| {
            entries.iter().position(|e| {
                matches!(e,
                GalleryEntry::Artwork { artwork } if artwork.dir == destination)
            })
        });
        ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
            let mut grid = ScrollArea::vertical()
                .id_salt("gallery grid")
                .scroll_child_drags(self.lifted.is_none() && self.spreading.is_none());
            if let Some(index) = reveal {
                let center = ((index / columns) as f32 + 0.5) * pitch;
                let max = (rows as f32 * pitch + 24.0 - rect.height()).max(0.0);
                grid = grid.vertical_scroll_offset((center - rect.height() * 0.5).clamp(0.0, max));
            }
            grid.show(ui, |ui| {
                let (all, _) = ui.allocate_exact_size(vec2(rect.width(), rows as f32 * pitch + 24.0), Sense::hover());
                // Search row geometry using exactly the same f32 origin
                // and pitch as the existing cells. The established
                // rect-visibility check below remains the final authority,
                // including horizontal clipping and stack transformations.
                let range = gallery_visible_range(entries.len(), columns, pitch, all.min.y, ui.clip_rect());
                for (i, entry) in entries.iter().enumerate().skip(range.start).take(range.len()) {
                    let (row, column) = (i / columns, i % columns);
                    let cell = Rect::from_min_size(
                        all.min + vec2(column as f32 * pitch, row as f32 * pitch),
                        vec2(pitch, pitch),
                    );
                    if !ui.is_rect_visible(cell) {
                        continue;
                    }
                    let cell = match opening {
                        Some((from, e)) => cell.translate((from.min - cell.min) * (1.0 - e)),
                        None => cell,
                    };
                    drawn.push((entry.clone(), cell));
                    if let GalleryEntry::Stack { dir, .. } = entry {
                        self.stack_cells.insert(dir.clone(), cell);
                    }
                    let response =
                        ui.interact(cell, gallery_cell_id(ui.scope_id(), &root, entry), Sense::click_and_drag());
                    #[cfg(test)]
                    self.cell_widget_ids.insert(entry_dir(entry).to_owned(), response.id);
                    cells.push((i, cell));
                    // held still, it lifts; a lift let go where it was is no tap
                    if self.lifted.is_none()
                        && self.spreading.is_none()
                        && !self.selecting
                        && response.is_pointer_button_down_on()
                        && !response.dragged()
                    {
                        let held = ui.input(|inp| inp.pointer.press_start_time().map_or(0.0, |t| inp.time - t));
                        if held >= HOLD_S {
                            let at = response.interact_pointer_pos().unwrap_or_else(|| cell.center());
                            self.lifted = Some((entry_dir(entry).to_owned(), at));
                            self.lifted_entry = Some(entry.clone());
                            self.rest = DragRest::default();
                            self.swiped = None;
                        } else {
                            ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(HOLD_S - held));
                        }
                    }
                    let tapped = (response.clicked_by(egui::PointerButton::Primary)
                        || (!fullscreen_enter && response.clicked()))
                        && self.lifted.is_none();
                    // its picture shrinks under a press and grows as it lifts
                    let dir = entry_dir(entry);
                    let pressed = ui.input(|inp| inp.pointer.press_start_time().map_or(0.0, |t| inp.time - t));
                    let down = response.is_pointer_button_down_on() && !response.dragged();
                    let size = if self.lifted.as_ref().is_some_and(|(d, _)| d == dir) {
                        LIFTED
                    } else if down && pressed >= PRESS_DELAY_S {
                        PRESSED
                    } else {
                        if down {
                            ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(PRESS_DELAY_S - pressed));
                        }
                        DROPPED
                    };
                    let scale = self.lift(ui.ctx(), dir, size);
                    match entry {
                        GalleryEntry::Artwork { artwork } => {
                            self.artwork_cell(ui, cell, artwork, scale);
                            if self.earlier_copy_mark.as_ref().is_some_and(|(dir, _)| dir == &artwork.dir) {
                                ui.painter().rect_stroke(
                                    Self::thumb_box(cell).expand(4.0),
                                    8,
                                    Stroke::new(2.5, argb(crate::look::pc::ACCENT)),
                                    egui::StrokeKind::Inside,
                                );
                            }
                            // under its thumbnail (on its name and size), a tap renames it
                            let below = cell.top() + 39.0 + Self::thumb_box(cell).height() + 8.0;
                            let on_name = response.interact_pointer_pos().is_some_and(|p| p.y > below);
                            // dragged across, its actions show (left) or go (right)
                            if response.drag_started() {
                                self.dragged = egui::Vec2::ZERO;
                            }
                            self.dragged += response.drag_delta();
                            if response.drag_stopped()
                                && !self.selecting
                                && self.lifted.is_none()
                                && self.dragged.x.abs() > self.dragged.y.abs()
                            {
                                self.swiped = (self.dragged.x < 0.0).then(|| artwork.dir.clone());
                            }
                            // swiped open, it fades back and its actions grow in over it
                            let swiped = self.swiped.as_ref() == Some(&artwork.dir);
                            let id = ui.scope_id().with(("swipe open", &artwork.dir));
                            let open = ui.ctx().animate_bool_with_time_and_easing(id, swiped, SWIPE_S, swipe_ease);
                            if open > 0.0 {
                                self.swipe_actions(ui, cell, &Swiped::artwork(artwork), open, swiped);
                            }
                            // selecting, a tap picks it (or lets it go); a tap puts away actions
                            // showing
                            if tapped && self.swiped.is_some() {
                                self.swiped = None;
                            } else if tapped && on_name && !self.selecting {
                                let initial = artwork.display_name();
                                self.renaming = Some((artwork.clone(), initial.clone(), false, initial));
                                self.renaming_stack = None;
                            } else if tapped && self.selecting {
                                self.toggle_pick(&artwork.dir);
                            } else if tapped {
                                asked = Some(Asked::Open(artwork.dir.clone()));
                            }
                            // right-clicked (a mouse's own way, beside what the gallery does), the
                            // version the save before kept is offered back, if one is
                            if response.secondary_clicked() && !self.selecting && self.lifted.is_none() {
                                self.offer_restore(artwork);
                            }
                        }
                        GalleryEntry::Stack { dir, name, artworks } => {
                            self.stack_cell(ui, cell, dir, name, artworks);
                            // on its name, a tap renames it, as an artwork's does
                            let below = cell.top() + 39.0 + Self::thumb_box(cell).height() + 8.0;
                            let on_name = response.interact_pointer_pos().is_some_and(|p| p.y > below);
                            // dragged across, its actions show (left) or go (right), as an artwork's
                            if response.drag_started() {
                                self.dragged = egui::Vec2::ZERO;
                            }
                            self.dragged += response.drag_delta();
                            if response.drag_stopped()
                                && !self.selecting
                                && self.lifted.is_none()
                                && self.dragged.x.abs() > self.dragged.y.abs()
                            {
                                self.swiped = (self.dragged.x < 0.0).then(|| dir.clone());
                            }
                            let swiped = self.swiped.as_ref() == Some(dir);
                            let id = ui.scope_id().with(("swipe open", dir));
                            let open = ui.ctx().animate_bool_with_time_and_easing(id, swiped, SWIPE_S, swipe_ease);
                            if open > 0.0 {
                                let on = Swiped::stack(dir, name, artworks);
                                self.swipe_actions(ui, cell, &on, open, swiped);
                            }
                            if tapped && self.swiped.is_some() {
                                self.swiped = None;
                            } else if tapped
                                && on_name
                                && !self.selecting
                                && let Some(top) = artworks.first()
                            {
                                let shown =
                                    GalleryArtwork { name: name.clone(), generated_untitled: false, ..top.clone() };
                                self.renaming = Some((shown, name.clone(), false, name.clone()));
                                self.renaming_stack = Some(dir.clone());
                            } else if tapped && self.selecting {
                                // selecting, a tap picks it (or lets it go), as an artwork's
                                self.toggle_pick(dir);
                            } else if tapped {
                                self.stack = Some((dir.clone(), name.clone()));
                                self.opening_stack = Some((cell, Instant::now()));
                                into_stack = true;
                            }
                        }
                    }
                }
            });
        });
        self.drag(ui, entries.as_slice(), &cells);
        self.drawn_cells = drawn;
        if into_stack {
            self.refresh();
        }
        asked
    }

    /// A stack just left: its artworks flying back into its cell, over the gallery coming back.
    fn stack_flights(&mut self, ctx: &egui::Context, _look: &mut Look) {
        let Some(leaving) = self.leaving_stack.take() else { return };
        let t = leaving.since.elapsed().as_secs_f32() / STACK_LEAVE_S;
        if t >= 1.0 {
            return;
        }
        ctx.request_repaint();
        let e = crate::look::spring(STACK_LEAVE_S, 0.8, 0.0, t);
        let to = self.stack_cells.get(&leaving.dir).copied();
        let screen = ctx.content_rect();
        egui::Area::new(Id::unique("stack left"))
            .fixed_pos(screen.min)
            .order(Order::Foreground)
            .interactable(false)
            .fade_in(false)
            .show(ctx, |ui| {
                for (entry, cell) in &leaving.cells {
                    // to the stack's cell, its top left there (where it isn't known, they just go)
                    let at = match to {
                        Some(to) => cell.translate((to.min - cell.min) * e),
                        None => *cell,
                    };
                    let mut faded = ui.new_child(UiBuilder::new().max_rect(screen));
                    if to.is_none() {
                        faded.multiply_opacity(1.0 - e.clamp(0.0, 1.0));
                    }
                    match entry {
                        GalleryEntry::Artwork { artwork } => _ = self.artwork_cell(&faded, at, artwork, 1.0),
                        GalleryEntry::Stack { dir, name, artworks } => self.stack_cell(&faded, at, dir, name, artworks),
                    }
                }
            });
        self.leaving_stack = Some(leaving);
    }

    /// Where a point over the grid would put what is dragged: onto another's picture (an
    /// artwork's thumbnail as it sits in its box, or a stack's box), when it may be stacked; anywhere
    /// else the slot between cells it is nearest, before a cell's middle or after it.
    fn drop_at(
        entries: &[GalleryEntry],
        cells: &[(usize, Rect)],
        dragged: &str,
        p: Pos2,
        stacking: bool,
    ) -> Option<(Option<String>, usize)> {
        for &(i, cell) in cells {
            if !cell.contains(p) {
                continue;
            }
            let e = entries.get(i)?;
            let frame = Self::thumb_box(cell);
            let picture = match e {
                GalleryEntry::Artwork { artwork } => Self::fitted(frame, artwork),
                GalleryEntry::Stack { .. } => frame,
            };
            if stacking && entry_dir(e) != dragged && picture.contains(p) {
                return Some((Some(entry_dir(e).to_owned()), i));
            }
            return Some((None, if p.x < cell.center().x { i } else { i + 1 }));
        }
        // past the last cell: last
        let &(last, cell) = cells.last()?;
        let past = p.y >= cell.bottom() || (p.y >= cell.top() && p.x >= cell.right());
        (last + 1 == entries.len() && past).then_some((None, entries.len()))
    }

    /// Back from the stack open to the gallery, its artworks flying back into its cell.
    fn leave_stack(&mut self) {
        if let Some((dir, name)) = self.stack.take() {
            let cells = std::mem::take(&mut self.drawn_cells);
            self.leaving_stack = Some(LeavingStack { dir, name, cells, since: Instant::now() });
        }
        self.refresh();
    }

    /// A lifted artwork (or stack) follows the pointer, its cell faint behind; let go, it goes where
    /// it was let go: onto another to stack with it, between cells to move there, or (in a stack)
    /// on the way back, out to the gallery's front. Resting a moment on a stack opens it, and on
    /// the way back opens the gallery, the drag going on: so an artwork is put in a stack, or
    /// taken out of one to wherever in the gallery it is let go.
    fn drag(&mut self, ui: &Ui, entries: &[GalleryEntry], cells: &[(usize, Rect)]) {
        let Some((dir, from)) = self.lifted.clone() else { return };
        // shown here, or carried in from where it was lifted (into a stack, or out of one)
        let here = entries.iter().position(|e| entry_dir(e) == dir);
        let Some(entry) = here.and_then(|i| entries.get(i).cloned()).or_else(|| self.lifted_entry.clone()) else {
            self.lifted = None;
            return;
        };
        let (pointer, down) = ui.input(|i| (i.pointer.latest_pos(), i.pointer.any_down()));
        // an artwork taken past the window's edge leaves it, as a file for wherever it is let go
        // (the pointer outside, or gone as the window lost it)
        if let GalleryEntry::Artwork { artwork } = &entry
            && down
            && cfg!(windows)
            && pointer.is_none_or(|p| !ui.ctx().content_rect().contains(p))
        {
            self.dragged_out = Some(artwork.clone());
            self.lifted = None;
            return;
        }
        let stacking = self.stack.is_none() && matches!(entry, GalleryEntry::Artwork { .. });
        let target = pointer.and_then(|p| Self::drop_at(entries, cells, &dir, p, stacking));
        let back = self.stack.is_some() && pointer.is_some_and(|p| self.back.contains(p));
        // what it rests on that opens: the way back, or a stack it would be put in
        let rests_on = if back {
            Some(String::new())
        } else {
            match &target {
                Some((Some(onto), _))
                    if entries.iter().any(|e| matches!(e, GalleryEntry::Stack { dir, .. } if dir == onto)) =>
                {
                    Some(onto.clone())
                }
                _ => None,
            }
        };
        let now_ms = (ui.input(|i| i.time) * 1000.0) as i64;
        if down && self.rest.over(rests_on.as_deref(), now_ms) {
            match rests_on.as_deref() {
                Some("") => self.leave_stack(),
                Some(stack) => {
                    let opened = cells.iter().find_map(|&(i, cell)| match entries.get(i) {
                        Some(GalleryEntry::Stack { dir, name, .. }) if dir == stack => {
                            Some((dir.clone(), name.clone(), cell))
                        }
                        _ => None,
                    });
                    if let Some((dir, name, cell)) = opened {
                        self.stack = Some((dir, name));
                        self.opening_stack = Some((cell, Instant::now()));
                        self.refresh();
                    }
                }
                None => {}
            }
        } else if down && let Some(wait) = self.rest.waiting(now_ms) {
            ui.ctx().request_repaint_after(Duration::from_millis(wait as u64));
        }
        for &(i, cell) in cells {
            if entries.get(i).is_some_and(|e| entry_dir(e) == dir) {
                ui.painter().rect_filled(cell, 0, argb(BACKGROUND).gamma_multiply(DRAGGED_FADE));
            }
            if let Some((Some(onto), _)) = &target
                && entries.get(i).is_some_and(|e| entry_dir(e) == onto)
            {
                let frame = Self::thumb_box(cell);
                let picture = match entries.get(i) {
                    Some(GalleryEntry::Artwork { artwork }) => Self::fitted(frame, artwork),
                    _ => frame,
                };
                ui.painter().rect_filled(picture, 8, argb(DROP_WASH));
            }
        }
        // the picture under the pointer, held where it was taken
        let shown = match &entry {
            GalleryEntry::Artwork { artwork } => Some(artwork.clone()),
            GalleryEntry::Stack { artworks, .. } => artworks.first().cloned(),
        };
        // where its picture sits in its cell (as it last did, the cell gone with the gallery changing)
        if let (Some(a), Some(&(_, cell))) =
            (&shown, cells.iter().find(|(i, _)| entries.get(*i).is_some_and(|e| entry_dir(e) == dir)))
        {
            self.lifted_picture = Self::fitted(Self::thumb_box(cell), a);
        }
        if let (Some(a), Some(p)) = (shown, pointer)
            && self.lifted_picture.is_positive()
        {
            // grown as it lifts, about where it is held
            let k = self.lifts.get(&dir).map_or(LIFTED.0, Lift::now);
            let picture = self.lifted_picture.translate(p - from);
            let picture = Rect::from_min_max(p + (picture.min - p) * k, p + (picture.max - p) * k);
            let texture = self.texture(ui.ctx(), &a);
            let painter = ui.ctx().layer_painter(egui::LayerId::new(Order::Tooltip, Id::unique("lifted artwork")));
            let shadow =
                egui::epaint::Shadow { offset: [0, 4], blur: 24, spread: 0, color: Color32::from_black_alpha(0x80) };
            painter.add(shadow.as_shape(picture, 8));
            painter.rect_filled(picture, 8, Color32::WHITE);
            if let Some(t) = texture {
                let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                painter.add(egui::epaint::RectShape::filled(picture, 8, Color32::WHITE).with_texture(t, uv));
            }
        }
        if down {
            ui.ctx().request_repaint();
            return;
        }
        self.lifted = None;
        self.lifted_entry = None;
        self.rest = DragRest::default();
        // (put elsewhere in the same folder, its folder stays as it is)
        let moves = back || matches!((&target, here), (Some((Some(_), _)), _) | (Some((None, _)), None));
        let mut moved = vec![dir.clone()];
        // (an artwork let go onto another goes with it into a new stack: that one's folder moves too)
        if !back
            && let Some((Some(onto), _)) = &target
            && entries.iter().any(|e| matches!(e, GalleryEntry::Artwork { artwork } if artwork.dir == *onto))
        {
            moved.push(onto.clone());
        }
        let all = moved.len();
        if moves && self.not_open_elsewhere(moved, tr("Menrva")).len() < all {
            return;
        }
        if back {
            self.store.move_entry(dir, 0, Some(self.store.root()));
        } else {
            match (target, here) {
                (Some((Some(onto), _)), _) => self.store.put_onto(dir, onto),
                (Some((None, slot)), Some(at)) => {
                    let to = if slot > at { slot - 1 } else { slot };
                    if to != at {
                        self.store.move_entry(dir, to as i64, None);
                    }
                }
                // carried into a stack, or out of one into the gallery: there, at that place
                (Some((None, slot)), None) => {
                    let into = self.folder().unwrap_or_else(|| self.store.root());
                    self.store.move_entry(dir, slot as i64, Some(into));
                }
                (None, _) => {}
            }
        }
        self.refresh();
    }

    /// Asks whether to put back the version of `artwork` kept before (see [`restore_said`]), if
    /// one is kept.
    fn offer_restore(&mut self, artwork: &GalleryArtwork) {
        if self.earlier_copy_job.is_some()
            || self.earlier_copy_offer.is_some()
            || self.earlier_copy_destination.is_some()
            || self.restore_alert.is_open()
        {
            return;
        }
        let Some(at) = self.store.previous_version_at(artwork.dir.clone()) else { return };
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
        let (title, message) =
            restore_said(&artwork.display_name(), u64::try_from(now).unwrap_or(u64::MAX).saturating_sub(at));
        self.swiped = None;
        self.restoring = Some(artwork.dir.clone());
        self.restore_alert.ask(crate::alert::Asking {
            title,
            message,
            action: menrva_core::tr("Restore").to_owned(),
            icon: None,
            destructive: false,
            extra: Some(tr("Earlier copy").to_owned()),
            first: None,
            alone: false,
        });
    }

    fn earlier_copy_notice(&mut self) {
        self.restore_alert.tell(tr("Couldn't copy earlier version"),
            tr("No complete earlier version could be verified. Earlier copies currently support ordinary 2D artwork up to 1024 × 1024 pixels, 128 layers and 256 MiB. The artwork was not changed."),None);
    }

    fn restore_answered(&mut self, answer: crate::alert::Answer) {
        use crate::alert::Answer;
        // Done, Escape and the backdrop only dismiss the exact completion.
        if let Some(destination) = self.earlier_copy_destination.take() {
            if answer == Answer::Action {
                self.show_earlier_copy(&destination);
            }
            return;
        }
        // This confirmation is bound to the checked exact source. No swap path.
        if let Some((dir, offer)) = self.earlier_copy_offer.take() {
            if answer == Answer::Action
                && self.earlier_copy_job.is_none()
                && !self.not_open_elsewhere(vec![dir.clone()], tr("Earlier copy")).is_empty()
            {
                let store = self.store.clone();
                match std::thread::Builder::new()
                    .name("earlier-copy".into())
                    .spawn(move || store.copy_earlier_version(dir, offer))
                {
                    Ok(task) => self.earlier_copy_job = Some(EarlierCopyJob::Copying(task)),
                    Err(_) => self.earlier_copy_notice(),
                }
            }
            return;
        }
        let Some(dir) = self.restoring.take() else {
            return;
        };
        if answer == Answer::Extra && self.earlier_copy_job.is_none() {
            if self.not_open_elsewhere(vec![dir.clone()], tr("Earlier copy")).is_empty() {
                return;
            }
            let store = self.store.clone();
            let source = dir.clone();
            match std::thread::Builder::new()
                .name("earlier-copy-check".into())
                .spawn(move || store.earlier_copy_offer(source))
            {
                Ok(task) => self.earlier_copy_job = Some(EarlierCopyJob::Checking { dir, task }),
                Err(_) => self.earlier_copy_notice(),
            }
        } else if answer == Answer::Action {
            // Unchanged existing in-place Restore, only its explicit button.
            let free = !self.not_open_elsewhere(vec![dir.clone()], tr("Menrva")).is_empty();
            if free && !self.store.restore_previous_version(dir.clone()) {
                log::warn!("the artwork's earlier version couldn't be put back");
            }
            self.thumbs.remove(&dir);
            self.refresh();
        }
    }

    /// A completed worker may wait without replacing an unrelated modal,
    /// interrupting a held gesture, or dragging Select's picks into another stack.
    fn earlier_copy_can_prompt(&self, ctx: &egui::Context) -> bool {
        let released = ctx.input(|i| i.pointer.any_released());
        if released {
            // The current release still belongs to the view below the alert.
            ctx.request_repaint();
        }
        !released
            && !ctx.input(|i| i.pointer.any_down() || i.multi_touch().is_some())
            && !self.selecting
            && self.picked.is_empty()
            && self.lifted.is_none()
            && self.spreading.is_none()
            && self.renaming.is_none()
            && self.preview.is_none()
            && self.sharing.is_none()
            && !self.new_open
            && self.custom.is_none()
            && !self.about
            && !self.more_open
            && !self.deletes.under_way()
            && ![&self.alert, &self.restore_alert, &self.pdf_alert, &self.refused_alert, &self.elsewhere_alert]
                .iter()
                .any(|a| a.is_open())
    }

    /// The worker returns a local folder, not a display label. Don't follow
    /// substituted symlinks or treat a missing/foreign parent as a Gallery stack.
    fn earlier_copy_local_destination(&self, destination: &str) -> bool {
        use std::path::{Component, Path};
        let root = self.store.root();
        let root = Path::new(&root);
        let dir = Path::new(destination);
        let Some(parent) = dir.parent() else {
            return false;
        };
        let directory = |p: &Path| std::fs::symlink_metadata(p).is_ok_and(|m| m.file_type().is_dir());
        let file = |p: &Path| std::fs::symlink_metadata(p).is_ok_and(|m| m.file_type().is_file());
        let local = dir.strip_prefix(root).ok().is_some_and(|path| {
            let mut parts = path.components();
            match (parts.next(), parts.next(), parts.next()) {
                (Some(Component::Normal(_)), None, None) => parent == root,
                (Some(Component::Normal(_)), Some(Component::Normal(_)), None) => {
                    parent.parent() == Some(root) && directory(parent) && file(&parent.join("stack.json"))
                }
                _ => false,
            }
        });
        local && directory(dir) && file(&dir.join("artwork.json"))
    }

    fn earlier_copy_completed(&mut self, destination: String) {
        // Preserve 0060's immediate copy beside its source, but only when we
        // are still viewing that very container. In particular, a copy in A
        // never scans root or changes B just because the worker returned.
        let container = self.folder().unwrap_or_else(|| self.store.root());
        if std::path::Path::new(&destination).parent() == Some(std::path::Path::new(&container))
            && self.earlier_copy_local_destination(&destination)
        {
            let entries = self.store.list(self.folder());
            if entries.iter().any(|e| matches!(e, GalleryEntry::Artwork { artwork } if artwork.dir == destination))
                && self.earlier_copy_local_destination(&destination)
            {
                self.publish_entries(entries);
            }
        }
        self.earlier_copy_destination = Some(destination);
        self.restore_alert.ask(crate::alert::Asking {
            title: tr("Earlier copy made").to_owned(),
            message: tr("A separate artwork is now in the Gallery. The original was not changed.").to_owned(),
            action: tr("Show copy").to_owned(),
            first: Some(tr("Done").to_owned()),
            icon: None,
            destructive: false,
            extra: None,
            alone: false,
        });
    }

    fn show_earlier_copy(&mut self, destination: &str) {
        self.earlier_copy_scroll = None;
        self.earlier_copy_mark = None;
        if self.selecting || !self.picked.is_empty() {
            self.restore_alert.tell(
                tr("Earlier copy made"),
                tr("The copy remains saved. Finish selecting before revealing another artwork."),
                None,
            );
            return;
        }
        // Only an explicit Show copy gets a fresh root listing, and only
        // exact, unique identity in that listing can change the current view.
        let view = self
            .earlier_copy_local_destination(destination)
            .then(|| earlier_copy_view(self.store.list(None), destination))
            .flatten()
            .filter(|_| self.earlier_copy_local_destination(destination));
        let Some(view) = view else {
            self.restore_alert.tell(
                tr("Earlier copy unavailable"),
                tr("The copied artwork is no longer at its saved location. Your Gallery view was not changed."),
                None,
            );
            return;
        };
        self.stack = view.stack;
        self.publish_entries(view.entries);
        self.opening_stack = None;
        self.leaving_stack = None;
        self.swiped = None;
        self.lifts.clear();
        self.pictures.clear();
        self.boxes.clear();
        self.stack_cells.clear();
        self.drawn_cells.clear();
        self.earlier_copy_scroll = Some(destination.to_owned());
        self.earlier_copy_mark = Some((destination.to_owned(), Instant::now() + Duration::from_secs(5)));
    }

    fn earlier_copy_poll(&mut self, ctx: &egui::Context) {
        let Some(job) = self.earlier_copy_job.as_ref() else {
            return;
        };
        if !job.finished() {
            ctx.request_repaint_after(Duration::from_millis(40));
            return;
        }
        if !self.earlier_copy_can_prompt(ctx) {
            return;
        }
        let Some(job) = self.earlier_copy_job.take() else {
            return;
        };
        match job {
            EarlierCopyJob::Checking { dir, task } => {
                if let Some(offer) = task.join().ok().flatten() {
                    self.earlier_copy_offer = Some((dir, offer.clone()));
                    let now = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map_or(0, |d| d.as_millis() as u64);
                    let ago = earlier_ago(now.saturating_sub(offer.kept_ms));
                    self.restore_alert.ask(crate::alert::Asking{
                        title:tr("Copy earlier version?").to_owned(),
                        message:trf("A separate editable artwork will be made from the version kept {0} ({1} verified files). The current artwork and its earlier version stay unchanged. Time-lapse and nested previous versions are not copied. The admitted artwork undo history is preserved.",&[("0",&ago),("1",&offer.files)]),
                        action:tr("Make copy").to_owned(),icon:None,destructive:false,
                        extra:None,first:None,alone:false,
                    });
                } else {
                    self.earlier_copy_notice();
                }
            }
            EarlierCopyJob::Copying(task) => {
                if let Some(destination) = task.join().ok().flatten() {
                    self.earlier_copy_completed(destination);
                } else {
                    self.earlier_copy_notice();
                }
            }
        }
    }

    /// A swiped artwork's (or stack's) actions: Share, Duplicate and Delete as pills across the
    /// middle of its thumbnail's box, the cell faded back under them, `open` of the way in (they
    /// grow from a fifth of their size about their right end, fading in, as the cell fades back);
    /// tappable once `shown`. A stack's act on all its artworks.
    fn swipe_actions(&mut self, ui: &Ui, cell: Rect, on: &Swiped, open: f32, shown: bool) {
        let alpha = open.clamp(0.0, 1.0);
        ui.painter().rect_filled(cell, 0, argb(BACKGROUND).gamma_multiply(SWIPED_FADE * alpha));
        let frame = Self::thumb_box(cell);
        let width = SWIPE_PILL.0 * 3.0 + 6.0;
        let (k, origin) = (0.2 + 0.8 * open, pos2(cell.center().x + width / 2.0, frame.center().y));
        let grown = |r: Rect| Rect::from_min_max(origin + (r.min - origin) * k, origin + (r.max - origin) * k);
        let mut x = cell.center().x - width / 2.0;
        for (label, delete) in [(message!("Share"), false), (message!("Duplicate"), false), (message!("Delete"), true)]
        {
            let pill =
                Rect::from_min_size(pos2(x, frame.center().y - SWIPE_PILL.1 / 2.0), vec2(SWIPE_PILL.0, SWIPE_PILL.1));
            x += SWIPE_PILL.0 + 3.0;
            let drawn = grown(pill);
            let fill = if delete { argb(SWIPE_DELETE_FILL) } else { argb(SWIPE_PILL_FILL) };
            ui.painter().rect_filled(drawn, 12.0 * k, fill.gamma_multiply(alpha));
            let ink = if delete { Color32::WHITE } else { argb(SWIPE_PILL_INK) };
            let words = (15.0 * k).max(1.0);
            text(
                ui.painter(),
                drawn.center(),
                Align2::CENTER_CENTER,
                tr(label),
                words,
                Weight::SemiBold,
                ink.gamma_multiply(alpha),
            );
            if !shown {
                continue;
            }
            if ui.interact(pill, ui.scope_id().with(("swiped", label)), Sense::click()).clicked() {
                match label {
                    "Duplicate" => {
                        self.swiped = None;
                        self.duplicate(vec![on.dir.clone()]);
                    }
                    "Delete" => {
                        self.swiped = None;
                        self.deleting = Some(on.dir.clone());
                        self.delete_offer = self.capture_delete(vec![on.dir.clone()]);
                        let title = trf("Delete \u{201c}{0}\u{201d}?", &[("0", &on.display_name)]);
                        // what goes with it, and where (the system's trash), as Select's Delete says
                        let message = self.pick_of(vec![on.dir.clone()]).delete_message;
                        self.alert.open(&title, &message, tr("Delete"), Some(&icons::TRASH));
                    }
                    _ => {
                        self.swiped = None;
                        self.sharing = Some((on.artworks.clone(), Some(pill), on.name.clone()));
                    }
                }
            }
        }
    }

    /// Share's formats: beside a swiped artwork's Share, pointing at it, on the side with more
    /// room (the other if that one is too narrow), kept 2 inside the window; or under Select's
    /// Share, centred on it, kept 4 inside. A tap on one shares in it, a tap off closes.
    fn formats(&mut self, ctx: &egui::Context, look: &mut Look, screen: Rect) -> Option<Asked> {
        let (list, from, group) = self.sharing.clone()?;
        let (width, n) = (FORMATS_WIDTH, SHARE_ROWS.len() as f32);
        // (the other package holds no model: greyed, as Share is with one open)
        let ids = list.iter().map(|a| a.dir.as_str()).collect::<Vec<_>>();
        if self.share_models.0 != ids {
            let any = list.iter().any(|a| menrva_core::holds_model(a.dir.clone()));
            self.share_models = (ids.into_iter().map(str::to_owned).collect(), any);
        }
        let models = self.share_models.1;
        // Fit the added row without hiding the prior formats in a short
        // desktop window. At ordinary sizes keep the exact existing 40 pt.
        let free = screen.height() - if from.is_some() { 4.0 } else { 69.0 };
        let row_height = ((free - 65.0 - (n - 1.0)) / n).clamp(26.0, 40.0);
        let height = 55.0 + row_height * n + (n - 1.0) + 10.0;
        let (rect, arrow) = match from {
            Some(pill) => {
                let (rect, arrow_y, right) = formats_beside(pill, screen, vec2(width, height));
                (rect, Some((arrow_y, right)))
            }
            None => {
                let centre = self.share_button.center().x;
                let left =
                    crate::panel::within(centre - width / 2.0, screen.left() + 4.0, screen.right() - 4.0 - width);
                (Rect::from_min_size(pos2(left, screen.top() + 69.0), vec2(width, height)), None)
            }
        };
        let (mut chosen, mut close) = (None, false);
        egui::Area::new(Id::unique("share formats")).fixed_pos(screen.min).order(Order::Foreground).show(ctx, |ui| {
            close = ui.allocate_rect(screen, Sense::click()).clicked();
            ui.interact(rect, ui.scope_id().with("panel"), Sense::click_and_drag());
            let rect = match arrow {
                // its arrow on its left when it is right of the pill
                Some((arrow_y, right)) => panel::solid_side_frame(
                    ui,
                    look,
                    "share formats",
                    rect,
                    arrow_y,
                    right,
                    panel::POPOVER_CORNER,
                    POPOVER,
                ),
                None => {
                    let shadow = egui::epaint::Shadow {
                        offset: [0, 0],
                        blur: 51,
                        spread: 0,
                        color: argb(panel::POPOVER_SHADOW),
                    };
                    ui.painter().add(shadow.as_shape(rect, panel::POPOVER_CORNER));
                    ui.painter().rect_filled(rect, panel::POPOVER_CORNER, argb(POPOVER));
                    rect
                }
            };
            let ink = argb(PANEL_TITLE);
            text(
                ui.painter(),
                pos2(rect.left() + 22.0, rect.top() + 27.5),
                Align2::LEFT_CENTER,
                tr("Share Format"),
                24.0,
                Weight::Bold,
                ink,
            );
            let group = Rect::from_min_size(
                pos2(rect.left() + 10.0, rect.top() + 55.0),
                vec2(width - 20.0, row_height * n + n - 1.0),
            );
            ui.painter().rect_filled(group, 18.0, argb(ACTIONS_GROUP));
            for (i, format) in SHARE_ROWS.into_iter().enumerate() {
                let row = Rect::from_min_size(
                    pos2(group.left(), group.top() + (row_height + 1.0) * i as f32),
                    vec2(group.width(), row_height),
                );
                let off = (models
                    && matches!(format, ShareRow::Still(crate::files::Format::Package | crate::files::Format::Ora)))
                    || (matches!(format, ShareRow::NativeBackup) && (models || list.len() != 1));
                if i > 0 {
                    let line = Rect::from_min_size(pos2(row.left(), row.top() - 1.0), vec2(row.width(), 1.0));
                    ui.painter().rect_filled(line, 0, argb(ACTIONS_SEPARATOR));
                }
                text(
                    ui.painter(),
                    pos2(row.left() + 16.0, row.center().y),
                    Align2::LEFT_CENTER,
                    format.name(),
                    17.0,
                    Weight::Regular,
                    if off { argb(ACTIONS_DISABLED) } else { ink },
                );
                if ui.interact(row, ui.scope_id().with(("format", i)), Sense::click()).clicked() && !off {
                    chosen = Some(format);
                }
            }
        });
        if close || chosen.is_some() {
            self.sharing = None;
        }
        match chosen? {
            // how well a PDF keeps its pictures, asked first
            ShareRow::Still(crate::files::Format::Pdf) => {
                self.pdf_for = Some((list, group));
                self.pdf_alert.ask(crate::alert::pdf_quality());
                None
            }
            ShareRow::Still(format) => Some(Asked::Share(list, format)),
            // an animation is made from the first of them
            ShareRow::Animated(format) => {
                let first = list.into_iter().next()?;
                self.end_selecting();
                Some(Asked::ShareAnimated(first, format))
            }
            ShareRow::NativeBackup => list.into_iter().next().map(Asked::NativeBackup),
        }
    }

    /// The box a cell's thumbnail fits in: the cell's width less 40, its height less 82, 39 down.
    fn thumb_box(cell: Rect) -> Rect {
        let (w, h) = (cell.width() - 40.0, cell.height() - 82.0);
        Rect::from_min_size(pos2(cell.center().x - w / 2.0, cell.top() + 39.0), vec2(w, h))
    }

    /// The artwork's picture as large as fits in `frame`, at its bottom middle.
    fn fitted(frame: Rect, a: &GalleryArtwork) -> Rect {
        let ratio = shown_ratio(a);
        let size = if ratio <= frame.width() / frame.height() {
            vec2(frame.height() * ratio, frame.height())
        } else {
            vec2(frame.width(), frame.width() / ratio)
        };
        Rect::from_min_size(pos2(frame.center().x - size.x / 2.0, frame.bottom() - size.y), size)
    }

    /// An artwork's thumbnail: read on the reader's thread the first time (and after it
    /// changes), the one before (or none) shown meanwhile.
    fn texture(&mut self, ctx: &egui::Context, a: &GalleryArtwork) -> Option<egui::TextureId> {
        if self.entry_stamps.get(&a.dir) != Some(&a.modified_ms) {
            return None;
        }
        let now = Instant::now();
        let (fresh, waiting) = self.thumbs.request_state(&a.dir, a.modified_ms, now, self.thumbnail_refresh);
        if let Some(wait) = waiting {
            ctx.request_repaint_after(wait);
        }
        if let Some(pending) = self.reading.get_mut(&a.dir) {
            pending.wanted = a.modified_ms;
        } else if fresh && waiting.is_none() && self.reading.len() < THUMBNAIL_REQUESTS && !self.deletes.under_way() {
            // No wait on the UI thread, even if the bounded worker queue
            // is full or disconnected. Request IDs do not roll over into
            // an earlier asynchronous result.
            if let Some(token) = self.thumbnail_request.checked_add(1) {
                self.thumbnail_request = token;
                let request = ThumbnailRequest {
                    dir: a.dir.clone(),
                    modified: a.modified_ms,
                    token,
                    refresh: self.thumbnail_refresh,
                    hint: self.thumbs.observation_hint(&a.dir, a.modified_ms),
                };
                let reader = self.reader.get_or_insert_with(ThumbnailReader::start);
                match reader.asks.try_send(request) {
                    Ok(()) => {
                        self.reading.insert(
                            a.dir.clone(),
                            ThumbnailPending {
                                token,
                                asked: a.modified_ms,
                                wanted: a.modified_ms,
                                refresh: self.thumbnail_refresh,
                            },
                        );
                        ctx.request_repaint_after(Duration::from_millis(16));
                    }
                    Err(std::sync::mpsc::TrySendError::Full(_)) => (),
                    Err(std::sync::mpsc::TrySendError::Disconnected(_)) => {
                        self.reader = None;
                        self.reading.clear();
                    }
                }
            }
        }
        // A retained old texture is never painted for a different or unverified owner.
        self.thumbs
            .visible(&a.dir, a.modified_ms, self.thumbnail_refresh, self.thumbnail_frame.unwrap_or(0))
            .map(TextureHandle::id)
    }

    /// The artworks in `dirs` duplicated, each beside itself, on a thread of their own (one batch
    /// at a time, so each finds the order the last left); the copies show once made.
    fn duplicate(&mut self, dirs: Vec<String>) {
        static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let (store, (done, duplicating)) = (Arc::clone(&self.store), std::sync::mpsc::channel());
        std::thread::spawn(move || {
            let _one = ONE_AT_A_TIME.lock();
            for dir in dirs {
                store.duplicate(dir);
            }
            let _ = done.send(());
        });
        self.duplicating.push(duplicating);
    }

    /// Duplicates made since the last frame shown (the gallery read again); looked at again soon
    /// while more are being made.
    fn duplicated(&mut self, ctx: &egui::Context) {
        let before = self.duplicating.len();
        self.duplicating.retain(|d| matches!(d.try_recv(), Err(std::sync::mpsc::TryRecvError::Empty)));
        if self.duplicating.len() < before {
            self.refresh();
        }
        if !self.duplicating.is_empty() {
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        }
    }

    /// Those of `dirs` that no other ProCraft has open (nor, of a stack, an artwork in it): that one
    /// goes on saving into the folder. If any is, that is said under `title`.
    fn not_open_elsewhere(&mut self, dirs: Vec<String>, title: &str) -> Vec<String> {
        let (open, free): (Vec<_>, Vec<_>) =
            dirs.into_iter().partition(|dir| crate::held_artwork::open_elsewhere(dir, &self.locks));
        if !open.is_empty() {
            let said = tr("It is open in another Menrva window. Close it there first.");
            self.elsewhere_alert.tell(title, said, None);
        }
        free
    }

    /// Capture only the exact current rows the confirmation names, not whatever is at that path
    /// later. A vanished/unidentifiable row remains a refused offer, never a raw delete pathname.
    fn capture_delete(&self, dirs: Vec<String>) -> Vec<crate::trash::Doomed> {
        let root = self.store.root();
        dirs.into_iter()
            .map(|dir| match self.entries.iter().find(|e| entry_dir(e) == dir) {
                Some(GalleryEntry::Artwork { artwork }) => {
                    crate::trash::Doomed::capture(std::path::Path::new(&root), dir, artwork.display_name(), false)
                }
                Some(GalleryEntry::Stack { name, .. }) => {
                    crate::trash::Doomed::capture(std::path::Path::new(&root), dir, name.clone(), true)
                }
                None => crate::trash::Doomed::unavailable(dir),
            })
            .collect()
    }

    #[cfg(test)]
    fn delete(&mut self, dirs: Vec<String>) {
        let approved = self.capture_delete(dirs);
        self.delete_doomed(approved);
    }

    /// Delete only the question's receipts, letting go of Preview/thumbnails before each operation.
    fn delete_doomed(&mut self, doomed: Vec<crate::trash::Doomed>) {
        self.reader = None;
        self.reading.clear();
        if self.preview.is_none() {
            (self.played, self.sharp) = (None, None);
        }
        self.deletes.start(doomed, Instant::now(), &self.locks);
        self.tell_delete_blocks();
        self.refresh();
    }

    /// These are kept by authorization, not refused by the trash. The separate permanent-delete
    /// question must never include them.
    fn tell_delete_blocks(&mut self) {
        let blocked = self.deletes.take_blocked();
        if blocked.changed {
            self.elsewhere_alert.tell(
                tr("Couldn't be deleted"),
                tr("Some items changed or couldn't be checked. Select them again before deleting."),
                None,
            );
        } else if blocked.busy {
            self.elsewhere_alert.tell(
                tr("Couldn't be deleted"),
                tr("It is open in another Menrva window. Close it there first."),
                None,
            );
        }
    }

    /// The deletes under way gone on with; what the trash won't take is asked about, all together,
    /// once no other question is up.
    fn deleted(&mut self, ctx: &egui::Context) {
        self.deleted_at(ctx, Instant::now());
    }

    fn deleted_at(&mut self, ctx: &egui::Context, now: Instant) {
        if self.deletes.under_way() {
            let held = !self.duplicating.is_empty()
                || self.bringing.as_ref().is_some_and(|b| !b.is_finished())
                || crate::files::still_writing()
                || Arc::strong_count(&self.in_hand) > 1;
            let refused = self.deletes.go_on(now, held, &self.locks);
            self.tell_delete_blocks();
            if self.deletes.under_way() {
                ctx.request_repaint_after(Duration::from_millis(50));
            } else {
                self.refresh();
            }
            self.refused.extend(refused);
        }
        let asking = [&self.alert, &self.restore_alert, &self.pdf_alert, &self.refused_alert, &self.elsewhere_alert];
        if !self.refused.is_empty() && !asking.iter().any(|a| a.is_open()) {
            self.asked_for_good = std::mem::take(&mut self.refused);
            let (title, message) = crate::trash::for_good(&self.asked_for_good);
            self.refused_alert.open(&title, &message, tr("Delete"), Some(&icons::TRASH));
        }
    }

    /// The question about those the trash didn't take answered: those it named erased for good, or
    /// kept. One that couldn't be erased either (a file of it in use, or opened in another ProCraft
    /// meanwhile) is told.
    fn refused_answered(&mut self, answer: crate::alert::Answer) {
        let refused = std::mem::take(&mut self.asked_for_good);
        if answer != crate::alert::Answer::Action || refused.is_empty() {
            return;
        }
        let mut left = false;
        let mut changed = false;
        for d in refused {
            match crate::trash::erase(&self.store, &d, &self.locks) {
                Ok(gone) => left |= !gone,
                Err(crate::trash::Blocked::Busy) => left = true,
                Err(crate::trash::Blocked::Changed) => changed = true,
            }
        }
        self.refresh();
        if changed || left {
            self.refused_alert.tell(
                tr("Couldn't be deleted"),
                if changed {
                    tr("Some items changed or couldn't be checked. Select them again before deleting.")
                } else {
                    tr("Some files are still in use. Try again in a moment.")
                },
                None,
            );
        }
    }

    /// Drain and admit thumbnail textures once at the start of an egui
    /// frame, before they are referenced by that frame's Gallery painters.
    /// Zooming can show the Gallery without the ordinary show call.
    fn thumbnail_begin_frame(&mut self, ctx: &egui::Context) {
        let frame = ctx.cumulative_frame_nr();
        if self.thumbnail_frame == Some(frame) {
            return;
        }
        self.thumbnail_frame = Some(frame);
        self.thumbnails_read(ctx);
    }

    /// The thumbnails read since the last frame made textures; looked at
    /// again soon while more are coming.
    fn thumbnails_read(&mut self, ctx: &egui::Context) {
        let Some(reader) = &self.reader else { return };
        // One completed mailbox slot; receive at most that slot and any
        // one in-progress item this frame. Bounded texture uploads leave
        // the visible canvas and interactions time to render.
        for _ in 0..2 {
            match reader.read.try_recv() {
                Ok(reply) => {
                    let dir = reply.request.dir;
                    let when = reply.request.modified;
                    // A refresh may have published a different revision
                    // before visible cells ran. No Gallery-wide scan in a
                    // reply admission path, including stack children.
                    let actual = self.entry_stamps.get(&dir).copied();
                    if !accept_thumbnail_reply(
                        &mut self.reading,
                        &dir,
                        reply.request.token,
                        when,
                        reply.request.refresh,
                        actual,
                        self.thumbnail_refresh,
                    ) {
                        continue;
                    }
                    let unchanged = matches!(&reply.read, ThumbnailRead::Unchanged { .. });
                    // A different source can also arrive after the
                    // worker's final check, while its reply waited in
                    // the mailbox. Recheck the exact bounded observation
                    // before admitting a positive or a negative.
                    let (image, observation) = match reply.read.current(&dir, when) {
                        Ok(image) => image,
                        Err(()) => {
                            self.thumbs.defer(&dir, when, Instant::now(), self.thumbnail_frame.unwrap_or(0));
                            ctx.request_repaint_after(THUMBNAIL_RETRY);
                            continue;
                        }
                    };
                    // A reverified hit may have been evicted while the request waited. Do not
                    // manufacture a negative in that case; the next visible request decodes.
                    if unchanged {
                        self.thumbs.unchanged_observation(&dir, when, &observation, self.thumbnail_refresh);
                        continue;
                    }
                    let bytes = image.as_ref().map_or(0, |image| image.pixels.len().saturating_mul(4));
                    // Evict old textures (with no references from this
                    // frame) before allocating the new one; cache counts
                    // actual logical RGBA bytes, not an assumed 512².
                    if !self.thumbs.room_for_protected(&dir, bytes, self.thumbnail_frame.map(|f| f.saturating_sub(1))) {
                        continue;
                    }
                    let crisp = egui::TextureOptions {
                        magnification: egui::TextureFilter::Nearest,
                        ..egui::TextureOptions::LINEAR
                    };
                    let texture = image.map(|pixels| ctx.load_texture(format!("thumbnail {dir}"), pixels, crisp));
                    self.thumbs.insert(dir.clone(), when, texture, bytes, self.thumbnail_frame.unwrap_or(0));
                    self.thumbs.record_observation(&dir, observation, self.thumbnail_refresh);
                    if bytes >= 8 << 20 {
                        break;
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.reader = None;
                    self.reading.clear();
                    break;
                }
            }
        }
        if !self.reading.is_empty() {
            ctx.request_repaint_after(Duration::from_millis(30));
        }
    }

    /// An artwork's thumbnail in `rect`, turned `turn` degrees: white under its picture, rounded
    /// 8 (but turned), with a soft shadow.
    fn thumbnail(&mut self, ui: &Ui, rect: Rect, a: &GalleryArtwork, turn: f32) {
        let texture = self.texture(ui.ctx(), a);
        let painter = ui.painter();
        if turn == 0.0 {
            let shadow = egui::epaint::Shadow { offset: [0, 5], blur: 8, spread: 0, color: argb(THUMB_SHADOW) };
            painter.add(shadow.as_shape(rect, 8));
            // a picture with its background hidden shows the gallery through it (white while it loads)
            painter.rect_filled(rect, 8, if texture.is_some() { argb(BACKGROUND) } else { Color32::WHITE });
            if let Some(t) = texture {
                let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                painter.add(egui::epaint::RectShape::filled(rect, 8, Color32::WHITE).with_texture(t, uv));
            }
            painter.rect_stroke(rect, 8, Stroke::new(1.0, argb(THUMB_RIM)), egui::StrokeKind::Inside);
            return;
        }
        let (sin, cos) = turn.to_radians().sin_cos();
        let c = rect.center();
        let turned = |p: Pos2| {
            let d = p - c;
            c + vec2(d.x * cos - d.y * sin, d.x * sin + d.y * cos)
        };
        let corners = [rect.left_top(), rect.right_top(), rect.right_bottom(), rect.left_bottom()].map(turned);
        let uvs = [pos2(0.0, 0.0), pos2(1.0, 0.0), pos2(1.0, 1.0), pos2(0.0, 1.0)];
        let quad = |texture: egui::TextureId| {
            let mut mesh = egui::Mesh::with_texture(texture);
            for (p, uv) in corners.iter().zip(uvs) {
                mesh.vertices.push(egui::epaint::Vertex { pos: *p, uv, color: Color32::WHITE });
            }
            mesh.add_triangle(0, 1, 2);
            mesh.add_triangle(0, 2, 3);
            mesh
        };
        painter.add(egui::Shape::convex_polygon(
            corners.to_vec(),
            Color32::WHITE,
            Stroke::new(1.0, Color32::from_black_alpha(0x30)),
        ));
        if let Some(t) = texture {
            painter.add(egui::Shape::mesh(quad(t)));
        }
    }

    /// Draws an artwork's cell; returns where its name is.
    fn artwork_cell(&mut self, ui: &Ui, cell: Rect, a: &GalleryArtwork, scale: f32) -> Rect {
        let frame = Self::thumb_box(cell);
        let picture = Self::fitted(frame, a);
        self.pictures.insert(a.dir.clone(), picture);
        self.boxes.insert(a.dir.clone(), frame);
        // shrunk or grown about its middle as it is pressed or lifted; spread open, it is drawn
        // where the fingers have it instead
        let picture = Rect::from_center_size(picture.center(), picture.size() * scale);
        if self.spreading.as_ref().is_none_or(|s| s.artwork.dir != a.dir) {
            self.thumbnail(ui, picture, a, 0.0);
        }
        let chosen = self.picked.contains(&a.dir);
        self.select_mark(ui, picture, chosen);
        let ink = if self.selecting && chosen { Color32::WHITE } else { argb(TEXT) };
        let name = one_line(ui, &a.display_name(), 13.0, Weight::SemiBold, ink, frame.width());
        let at = pos2(cell.center().x - name.size().x / 2.0, frame.bottom() + 12.0);
        crate::look::draw_layout(ui.painter(), at, name.clone(), Color32::WHITE);
        let size = format!("{} \u{d7} {}px", a.width, a.height);
        text(
            ui.painter(),
            pos2(cell.center().x, at.y + name.size().y),
            Align2::CENTER_TOP,
            &size,
            10.0,
            Weight::Regular,
            argb(SIZE),
        );
        Rect::from_min_size(at, name.size())
    }

    /// Selecting, the mark at the top right of a `picture` (an artwork's, or a stack's top card):
    /// filled blue with a tick when `chosen`, else a thin light ring; the marks fade in as Select
    /// starts, and out as it ends.
    fn select_mark(&self, ui: &Ui, picture: Rect, chosen: bool) {
        let marks = ui.ctx().animate_bool_with_time_and_easing(
            Id::unique("select marks"),
            self.selecting,
            SELECT_FADE_S,
            |t| crate::look::cubic_bezier(0.42, 0.0, 0.58, 1.0, t),
        );
        if marks > 0.0 {
            let mark = pos2(picture.right() - 12.0 - 7.0, picture.top() + 12.0 + 7.0);
            if chosen {
                ui.painter().circle_filled(mark, 7.0, argb(PICKED).gamma_multiply(marks));
            } else {
                let ring = Stroke::new(1.0, argb(UNPICKED_RING).gamma_multiply(marks));
                ui.painter().circle_stroke(mark, 6.5, ring);
            }
        }
        if chosen {
            tick(ui.painter(), pos2(picture.right() - 19.0, picture.top() + 19.0));
        }
    }

    fn stack_cell(&mut self, ui: &Ui, cell: Rect, dir: &str, name: &str, artworks: &[GalleryArtwork]) {
        let Some(top) = artworks.first() else { return };
        let frame = Self::thumb_box(cell);
        let picture = Self::fitted(frame, top);
        // the top artwork again on two cards under it, a little turned (none for one)
        if artworks.len() > 1 {
            for turn in [5.0, -4.0] {
                self.thumbnail(ui, picture, top, turn);
            }
        }
        self.thumbnail(ui, picture, top, 0.0);
        // selecting, it is picked as an artwork is: the mark on its top card, its name white
        let chosen = self.picked.iter().any(|d| d == dir);
        self.select_mark(ui, picture, chosen);
        let ink = if self.selecting && chosen { Color32::WHITE } else { argb(TEXT) };
        let label = one_line(ui, name, 13.0, Weight::SemiBold, ink, frame.width());
        let at = pos2(cell.center().x - label.size().x / 2.0, frame.bottom() + 12.0);
        crate::look::draw_layout(ui.painter(), at, label.clone(), Color32::WHITE);
        let count = trf("{0} artworks", &[("0", &artworks.len())]);
        text(
            ui.painter(),
            pos2(cell.center().x, at.y + label.size().y),
            Align2::CENTER_TOP,
            &count,
            10.0,
            Weight::Regular,
            argb(SIZE),
        );
    }

    /// While the New canvas list is open, what the system's clipboard holds for its Clipboard row:
    /// looked at as it opens and every [`CLIPBOARD_LOOKS`] after, on a thread; closed, nothing.
    fn follow_clipboard(&mut self, ctx: &egui::Context) {
        if !self.new_open {
            self.clipboard_picture = None;
            self.clipboard_look = None;
            self.clipboard_looked = None;
            return;
        }
        if let Some(look) = &self.clipboard_look {
            match look.try_recv() {
                Ok(picture) => {
                    self.clipboard_picture = picture.map(Arc::new);
                    self.clipboard_look = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(50));
                    return;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => self.clipboard_look = None,
            }
        }
        if self.clipboard_looked.is_none_or(|at| at.elapsed() >= CLIPBOARD_LOOKS) {
            self.clipboard_look = Some(crate::system_clipboard::look_for_picture());
            self.clipboard_looked = Some(Instant::now());
        }
        ctx.request_repaint_after(CLIPBOARD_LOOKS);
    }

    /// The New canvas list hanging from +: the window's size first, and 1 under it, while the
    /// system's clipboard holds a picture, Clipboard (an artwork of that picture, its size); then
    /// the presets (scrolling past 376), each with its colour profile and size. A tap off it closes
    /// it.
    fn new_canvas(&mut self, ctx: &egui::Context, look: &mut Look, screen: Rect) -> Option<Asked> {
        let left = screen.right() - 2.0 - NEW_WIDTH;
        let arrow = screen.right() - 49.0 - left;
        let list_height = presets_height(self.presets.len());
        let clipboard = self.clipboard_picture.clone();
        let height = new_canvas_height(self.presets.len(), self.kinds.len(), clipboard.is_some());
        let rect = Rect::from_min_size(pos2(left, screen.top() + 56.5), vec2(NEW_WIDTH, height));
        let mut asked = None;
        let mut close = false;
        egui::Area::new(Id::unique("new canvas")).fixed_pos(screen.min).order(Order::Foreground).show(ctx, |ui| {
            close = ui.allocate_rect(screen, Sense::click()).clicked();
            ui.interact(rect, ui.scope_id().with("panel"), Sense::click_and_drag());
            let body = panel::solid_frame(ui, look, "new canvas", rect, arrow, false, 32.0, LIGHT_PANEL);
            let ink = argb(LIGHT_TEXT);
            text(
                ui.painter(),
                pos2(body.left() + 23.0, body.top() + 21.0),
                Align2::LEFT_TOP,
                tr("New canvas"),
                26.0,
                Weight::Bold,
                ink,
            );
            // the button that makes a custom canvas: a dark card with a plus
            let custom = Rect::from_min_size(pos2(body.right() - 13.0 - 44.0, body.top() + 18.0), vec2(44.0, 34.0));
            let card = Rect::from_center_size(custom.center(), vec2(27.0, 16.0));
            ui.painter().rect_filled(card, 4.0, ink);
            let plus = pos2(card.left() + 8.0, card.center().y);
            let stroke = Stroke::new(1.6, argb(LIGHT_PANEL));
            ui.painter().line_segment([plus - vec2(3.6, 0.0), plus + vec2(3.6, 0.0)], stroke);
            ui.painter().line_segment([plus - vec2(0.0, 3.6), plus + vec2(0.0, 3.6)], stroke);
            if ui.interact(custom, ui.scope_id().with("custom canvas"), Sense::click()).clicked() {
                self.custom = Some(crate::custom_canvas::CustomCanvas::new(None));
            }
            // the screen's size, a canvas in Display P3
            let (sw, sh) = self.screen_px;
            let row =
                Rect::from_min_size(pos2(body.left() + 9.0, body.top() + NEW_HEADER), vec2(NEW_WIDTH - 18.0, 38.0));
            ui.painter().rect_filled(row, 19.0, argb(LIGHT_ROW_STRONG));
            preset_row(ui, row, tr("Screen Size"), &format!("{sw} \u{d7} {sh}px"), P3);
            if ui.interact(row, ui.scope_id().with("screen size"), Sense::click()).clicked() {
                asked = Some(Asked::ScreenSize(self.folder()));
            }
            // the picture on the system's clipboard, its size, 1 under it
            let row = match &clipboard {
                Some(picture) => {
                    let line = row.translate(vec2(0.0, 38.0 + 1.0));
                    ui.painter().rect_filled(line, 19.0, argb(LIGHT_ROW_STRONG));
                    let size = format!("{} \u{d7} {}px", picture.width, picture.height);
                    preset_row(ui, line, menrva_core::tr("Clipboard"), &size, menrva_core::SRGB);
                    if ui.interact(line, ui.scope_id().with("clipboard"), Sense::click()).clicked() {
                        asked = Some(Asked::Clipboard(picture.clone(), self.folder()));
                    }
                    line
                }
                None => row,
            };
            let list = Rect::from_min_size(pos2(row.left(), row.bottom() + 9.5), vec2(row.width(), list_height));
            ui.painter().rect_filled(list, 24.0, argb(LIGHT_ROW));
            // the plugins' kinds of artwork under the presets, each the screen's size
            for (k, kind) in self.kinds.iter().enumerate() {
                let at = list.bottom() + 9.5 + k as f32 * (9.5 + 38.0);
                let line = Rect::from_min_size(pos2(row.left(), at), vec2(row.width(), 38.0));
                ui.painter().rect_filled(line, 19.0, argb(LIGHT_ROW_STRONG));
                preset_row(ui, line, &kind.label, &format!("{sw} \u{d7} {sh}px"), P3);
                if ui.interact(line, ui.scope_id().with(("plugin kind", k)), Sense::click()).clicked() {
                    asked = Some(Asked::PluginKind(kind.key.clone(), self.folder()));
                }
            }
            let presets = self.presets.clone();
            ui.scope_builder(UiBuilder::new().max_rect(list), |ui| {
                ui.set_clip_rect(list);
                ScrollArea::vertical().id_salt("presets").scroll_child_drags(true).show(ui, |ui| {
                    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                    for (i, p) in presets.iter().enumerate() {
                        let (line, response) =
                            ui.allocate_exact_size(vec2(list.width(), 45.0), Sense::click_and_drag());
                        // slid left under a drag, it shows Edit and Delete behind it
                        let x = match self.preset_drag {
                            Some((d, x)) if d == i => x,
                            _ if self.preset_open == Some(i) => -PRESET_REVEAL,
                            _ => 0.0,
                        };
                        if response.drag_started() {
                            self.preset_drag = Some((i, x));
                        }
                        if let Some((d, x)) = self.preset_drag.as_mut()
                            && *d == i
                        {
                            *x = (*x + response.drag_delta().x).clamp(-PRESET_REVEAL, 0.0);
                        }
                        if response.drag_stopped() {
                            self.preset_open = (x < -PRESET_REVEAL / 2.0).then_some(i);
                            self.preset_drag = None;
                        }
                        if x < 0.0 {
                            ui.painter().rect_filled(line, 0, argb(PRESET_BEHIND));
                            let delete = Rect::from_min_size(
                                pos2(line.right() - 13.0 - 69.0, line.center().y - 16.5),
                                vec2(69.0, 33.0),
                            );
                            let edit = delete.translate(vec2(-72.0, 0.0));
                            for (button, label, fill, ink) in [
                                (edit, "Edit", PRESET_EDIT, argb(PRESET_EDIT_INK)),
                                (delete, "Delete", PRESET_DELETE, Color32::WHITE),
                            ] {
                                ui.painter().rect_filled(button, 7.0, argb(fill));
                                text(
                                    ui.painter(),
                                    button.center(),
                                    Align2::CENTER_CENTER,
                                    label,
                                    15.0,
                                    Weight::SemiBold,
                                    ink,
                                );
                                if ui
                                    .interact(button, ui.scope_id().with(("preset", label, i)), Sense::click())
                                    .clicked()
                                {
                                    self.preset_open = None;
                                    if label == "Edit" {
                                        self.custom =
                                            Some(crate::custom_canvas::CustomCanvas::new(Some((i, p.clone()))));
                                    } else if i < self.presets.len() {
                                        self.presets.remove(i);
                                        self.keep_presets();
                                    }
                                }
                            }
                        }
                        let shown = line.translate(vec2(x, 0.0));
                        if x < 0.0 {
                            ui.painter().rect_filled(shown, 0, argb(LIGHT_ROW));
                        }
                        if i > 0 {
                            let edge = Rect::from_min_size(
                                pos2(shown.left() + 16.0, shown.top()),
                                vec2(shown.width() - 16.0, 1.0),
                            );
                            ui.painter().rect_filled(edge, 0, argb(LIGHT_SEPARATOR));
                        }
                        preset_row(ui, shown, &p.name, &preset_label(p.clone()), &p.profile);
                        // a tap picks it, or puts away a row swiped open
                        if response.clicked() {
                            if self.preset_open.is_some() {
                                self.preset_open = None;
                            } else {
                                asked = Some(Asked::New(p.clone(), self.folder()));
                            }
                        }
                    }
                });
            });
        });
        if asked.is_some() || close {
            self.new_open = false;
        }
        asked
    }
}

/// The folder of what a gallery entry shows.
/// What the alert offering back the earlier version of the artwork named `name`, kept `ago_ms`
/// milliseconds ago, says: its title and message.
fn earlier_ago(ago_ms: u64) -> String {
    let minutes = ago_ms / 60_000;
    match minutes {
        0 => tr("just now").to_owned(),
        1 => tr("a minute ago").to_owned(),
        2..60 => trf("{0} minutes ago", &[("0", &minutes)]),
        60..120 => tr("an hour ago").to_owned(),
        120..2880 => trf("{0} hours ago", &[("0", &(minutes / 60))]),
        _ => trf("{0} days ago", &[("0", &(minutes / 1440))]),
    }
}
fn restore_said(name: &str, ago_ms: u64) -> (String, String) {
    let ago = earlier_ago(ago_ms);
    (
        trf("Restore the earlier version of \u{201c}{0}\u{201d}?", &[("0", &name)]),
        trf(
            "It was kept {0}, before the artwork was last opened or cropped. The version you have now is kept in its \
             place, so restoring again brings it back.",
            &[("0", &ago)],
        ),
    )
}

struct EarlierCopyView {
    stack: Option<(String, String)>,
    entries: Vec<GalleryEntry>,
}

/// Find an exact destination in the fresh authoritative listing, including a
/// direct stack's ordered children. A display name, thumbnail or former index
/// never identifies the copy. Refuse ambiguous observations as well as absence.
fn earlier_copy_view(mut root: Vec<GalleryEntry>, destination: &str) -> Option<EarlierCopyView> {
    if destination.is_empty() {
        return None;
    }
    let mut found = None;
    for (i, entry) in root.iter().enumerate() {
        let artworks = match entry {
            GalleryEntry::Artwork { artwork } => std::slice::from_ref(artwork),
            GalleryEntry::Stack { artworks, .. } => artworks.as_slice(),
        };
        for artwork in artworks {
            if artwork.dir == destination && found.replace(i).is_some() {
                return None;
            }
        }
    }
    match root.get_mut(found?)? {
        GalleryEntry::Artwork { .. } => Some(EarlierCopyView { stack: None, entries: root }),
        GalleryEntry::Stack { dir, name, artworks } => Some(EarlierCopyView {
            stack: Some((dir.clone(), name.clone())),
            entries: std::mem::take(artworks).into_iter().map(|artwork| GalleryEntry::Artwork { artwork }).collect(),
        }),
    }
}

/// A keyboard-focus/click owner is the current artwork in this source root, not
/// the position a different artwork may later occupy. Reorder keeps focus on the
/// same artwork revision; a removed/revised row cannot lend focus to its successor.
fn gallery_cell_id(scope: Id, root: &str, entry: &GalleryEntry) -> Id {
    match entry {
        GalleryEntry::Artwork { artwork } => {
            scope.with(("gallery artwork cell", root, artwork.dir.as_str(), artwork.modified_ms))
        }
        GalleryEntry::Stack { dir, .. } => scope.with(("gallery stack cell", root, dir.as_str())),
    }
}

fn entry_dir(e: &GalleryEntry) -> &str {
    match e {
        GalleryEntry::Artwork { artwork } => &artwork.dir,
        GalleryEntry::Stack { dir, .. } => dir,
    }
}

/// A white tick centred at `c`, in a picked artwork's mark.
fn tick(painter: &egui::Painter, c: Pos2) {
    let stroke = Stroke::new(1.5, Color32::WHITE);
    painter.line_segment([c + vec2(-3.0, 0.0), c + vec2(-1.0, 2.5)], stroke);
    painter.line_segment([c + vec2(-1.0, 2.5), c + vec2(3.5, -2.5)], stroke);
}

/// A preset's row: its name, then chips for its colour profile and size.
fn preset_row(ui: &Ui, row: Rect, name: &str, size: &str, profile: &str) {
    let ink = argb(LIGHT_TEXT);
    let mut x = row.right() - 16.0;
    for label in [size.to_owned(), profile_chip(profile.to_owned())] {
        let galley = one_line(ui, &label, 13.0, Weight::Regular, ink, f32::INFINITY);
        let chip =
            Rect::from_min_max(pos2(x - galley.size().x - 16.0, row.center().y - 9.0), pos2(x, row.center().y + 9.0));
        ui.painter().rect_filled(chip, 9.0, argb(LIGHT_CHIP));
        crate::look::draw_layout(
            ui.painter(),
            pos2(chip.left() + 8.0, chip.center().y - galley.size().y / 2.0),
            galley,
            ink,
        );
        x = chip.left() - 4.0;
    }
    let galley = one_line(ui, name, 17.0, Weight::Regular, ink, x - 8.0 - (row.left() + 17.0));
    crate::look::draw_layout(
        ui.painter(),
        pos2(row.left() + 17.0, row.center().y - galley.size().y / 2.0),
        galley,
        ink,
    );
}

/// `text` on one line at most `max_width` wide, ending in "…" when cut.
fn one_line(
    ui: &Ui,
    text: &str,
    size: f32,
    weight: Weight,
    colour: Color32,
    max_width: f32,
) -> crate::look::TextLayout {
    let mut job = LayoutJob::default();
    let format = TextFormat { font_id: weight.font(size), color: colour, ..Default::default() };
    job.append(text, 0.0, format);
    job.wrap = TextWrapping { max_width, max_rows: 1, break_anywhere: true, overflow_character: Some('\u{2026}') };
    crate::look::layout_job(ui.painter(), job)
}

/// The app's file the canvas sizes of New Canvas are kept in.
const PRESETS: &str = "presets.json";

/// The most memory (bytes) an animation's frames take in Preview: past it they are smaller.
const PLAYED_MOST: f64 = 256e6;

/// The gallery thumbnail's longest side (the core's project.rs): an artwork Preview shows no
/// larger has its thumbnail to show.
const THUMBNAIL_SIDE: u32 = 512;

/// The artwork shown in Preview drawn whole at `side` pixels on its longest side (as large as it
/// shows), as its thumbnail is made: on a thread of its own, the thumbnail shown till then. None
/// is made for one that plays (its frames show) or whose opening ended the app before.
struct Sharp {
    dir: String,
    modified_ms: i64,
    owner: PreviewOwner,
    refresh: u64,
    side: u32,
    read: Option<std::sync::mpsc::Receiver<Option<egui::ColorImage>>>,
    texture: Option<TextureHandle>,
}

impl Sharp {
    /// Starts making it; `in_hand` is let go of once the artwork's files are.
    fn start(a: &GalleryArtwork, side: u32, in_hand: Arc<()>, refresh: u64) -> Option<Sharp> {
        let owner = PreviewOwner::observe(&a.dir, a.modified_ms)?;
        let proof = owner.clone();
        let modified = a.modified_ms;
        let (done, read) = std::sync::mpsc::channel();
        let dir = a.dir.clone();
        let _ = std::thread::Builder::new().name("preview".into()).spawn(move || {
            let left = !proof.still_current(&dir, modified)
                || menrva_core::artwork_plays(dir.clone())
                || menrva_core::opening_ended_app(dir.clone());
            let made = if left { None } else { menrva_core::artwork_preview_png(dir.clone(), side) };
            let made = made.filter(|_| proof.still_current(&dir, modified));
            let image = made
                .and_then(|png| crate::files::png_rgba(&png))
                .filter(|(w, h, rgba)| rgba.len() == *w as usize * *h as usize * 4)
                .map(|(w, h, rgba)| egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba));
            drop(in_hand);
            let _ = done.send(image);
        });
        Some(Sharp {
            dir: a.dir.clone(),
            modified_ms: a.modified_ms,
            owner,
            refresh,
            side,
            read: Some(read),
            texture: None,
        })
    }

    /// The picture once made (looked for again soon until then).
    fn texture(&mut self, ctx: &egui::Context) -> Option<egui::TextureId> {
        if let Some(read) = &self.read {
            match read.try_recv() {
                Ok(image) => {
                    self.read = None;
                    self.texture = image
                        .filter(|_| self.owner.still_current(&self.dir, self.modified_ms))
                        .map(|i| ctx.load_texture("preview", i, egui::TextureOptions::LINEAR));
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => ctx.request_repaint_after(Duration::from_millis(50)),
                Err(std::sync::mpsc::TryRecvError::Disconnected) => self.read = None,
            }
        }
        self.texture.as_ref().map(TextureHandle::id)
    }
}

/// An artwork's frames as read for Preview, and how they play.
struct PlayedFrames {
    pictures: Vec<menrva_core::ThumbnailImage>,
    order: Vec<u32>,
    fps: u32,
    playback: menrva_core::AnimationPlayback,
}

/// An animated artwork in Preview: being read, then played.
struct Played {
    dir: String,
    modified_ms: i64,
    owner: PreviewOwner,
    refresh: u64,
    read: Option<std::sync::mpsc::Receiver<Option<PlayedFrames>>>,
    frames: Vec<TextureHandle>,
    order: Vec<u32>,
    fps: u32,
    playback: menrva_core::AnimationPlayback,
    at: u32,
    step: i32,
    due: Option<Instant>,
}

impl Played {
    /// Starts reading the artwork in `dir`, if it plays, at no more than `side` pixels; `in_hand` is
    /// let go of once its files are.
    fn start(a: &GalleryArtwork, side: u32, in_hand: Arc<()>, refresh: u64) -> Option<Played> {
        let dir = a.dir.clone();
        let modified = a.modified_ms;
        let owner = PreviewOwner::observe(&dir, modified)?;
        let proof = owner.clone();
        let (done, read) = std::sync::mpsc::channel();
        let (from, plays) = (dir.clone(), menrva_core::artwork_plays(dir.clone()));
        if plays {
            std::thread::spawn(move || {
                let frames = if proof.still_current(&from, modified) { read_frames(from.clone(), side) } else { None };
                let frames = frames.filter(|_| proof.still_current(&from, modified));
                drop(in_hand);
                let _ = done.send(frames);
            });
        }
        Some(Played {
            dir,
            modified_ms: modified,
            owner,
            refresh,
            read: plays.then_some(read),
            frames: Vec::new(),
            order: Vec::new(),
            fps: 1,
            playback: menrva_core::AnimationPlayback::Loop,
            at: 0,
            step: 1,
            due: None,
        })
    }

    /// Takes in what was read, and moves on when the time has come.
    fn go_on(&mut self, ctx: &egui::Context) {
        if let Some(read) = &self.read {
            match read.try_recv() {
                Ok(frames) => {
                    self.read = None;
                    if let Some(f) = frames.filter(|_| self.owner.still_current(&self.dir, self.modified_ms)) {
                        self.frames = f
                            .pictures
                            .iter()
                            .enumerate()
                            .map(|(i, t)| {
                                let size = [t.width as usize, t.height as usize];
                                let image = egui::ColorImage::from_rgba_unmultiplied(size, &t.rgba);
                                ctx.load_texture(format!("played {i}"), image, egui::TextureOptions::LINEAR)
                            })
                            .collect();
                        (self.order, self.fps, self.playback) = (f.order, f.fps.max(1), f.playback);
                        self.due = Some(Instant::now());
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => ctx.request_repaint_after(Duration::from_millis(50)),
                Err(std::sync::mpsc::TryRecvError::Disconnected) => self.read = None,
            }
        }
        let Some(due) = self.due else { return };
        let frame = Duration::from_secs_f64(1.0 / f64::from(self.fps));
        let now = Instant::now();
        if now < due {
            ctx.request_repaint_after(due - now);
            return;
        }
        let len = u32::try_from(self.order.len()).unwrap_or(0);
        match menrva_core::animation_next_step(self.playback, len, self.at, self.step) {
            Some(next) => {
                (self.at, self.step) = (next.at, next.step);
                self.due = Some(now + frame);
                ctx.request_repaint_after(frame);
            }
            // a single pass stays on its last frame
            None => self.due = None,
        }
    }

    /// The frame showing, once there are frames.
    fn frame(&self) -> Option<egui::TextureId> {
        let index = *self.order.get(self.at as usize)? as usize;
        self.frames.get(index).map(TextureHandle::id)
    }
}

/// The frames of the artwork in `dir`, at no more than `side` pixels and [`PLAYED_MOST`] together.
fn read_frames(dir: String, side: u32) -> Option<PlayedFrames> {
    let session = menrva_core::CanvasSession::open(dir).ok()?;
    // a model goes round
    if session.model_info().is_some() {
        if !session.draw_without_window() {
            return None;
        }
        let count = session.model_preview_frames();
        let fit = (PLAYED_MOST / 4.0 / f64::from(count.max(1))).sqrt() as u32;
        let pictures: Vec<_> = (0..count).filter_map(|i| session.model_preview_picture(i, side.min(fit))).collect();
        let order = (0..pictures.len() as u32).collect();
        let (fps, playback) = (session.model_preview_fps(), menrva_core::AnimationPlayback::Loop);
        return Some(PlayedFrames { pictures, order, fps, playback });
    }
    let settings = session.animation_settings().filter(|s| !s.pages)?;
    if !session.draw_without_window() {
        return None;
    }
    let count = session.animation_frame_count();
    let fit = (PLAYED_MOST / 4.0 / f64::from(count.max(1))).sqrt() as u32;
    let pictures: Vec<_> = (0..count).filter_map(|i| session.animation_frame(i, false, side.min(fit))).collect();
    Some(PlayedFrames {
        pictures,
        order: session.animation_play_order(),
        fps: settings.fps,
        playback: settings.playback,
    })
}

/// Native Gallery thumbnails are at most 512, exported package QuickLook previews
/// 1024. Preserve every admitted pixel; oversize previews are not decoded here,
/// independently of the full-resolution Sharp/Played Preview and saved artwork.
const THUMBNAIL_MAX_SIDE: u32 = 1024;
const THUMBNAIL_MAX_BYTES: usize = 4 << 20;
const THUMBNAIL_MAX_COMPRESSED: usize = 8 << 20;
const THUMBNAIL_DECODER_SCRATCH: usize = 16 << 20;
const THUMBNAIL_CACHE_BYTES: usize = 64 << 20;
const THUMBNAIL_CACHE_ENTRIES: usize = 256;
const THUMBNAIL_REQUESTS: usize = 8;
const THUMBNAIL_RETRY: Duration = Duration::from_millis(500);

// First match, in the same traversal order as the original find_map.
// Only the lookup data is copied; the artwork/stack listing remains
// authoritative for its order, drawing, selection and drop targets.
fn gallery_entry_stamps(entries: &[GalleryEntry]) -> HashMap<String, i64> {
    let mut stamps = HashMap::with_capacity(entries.len());
    let mut add = |a: &GalleryArtwork| {
        stamps.entry(a.dir.clone()).or_insert(a.modified_ms);
    };
    for entry in entries {
        match entry {
            GalleryEntry::Artwork { artwork } => add(artwork),
            GalleryEntry::Stack { artworks, .. } => {
                for artwork in artworks {
                    add(artwork);
                }
            }
        }
    }
    stamps
}

#[derive(Clone, Copy)]
struct ThumbnailRetry {
    modified: i64,
    due: Instant,
}

struct CachedThumbnail<T> {
    modified: i64,
    texture: Option<T>,
    bytes: usize,
    used: u64,
    // A transient race is not a new owner. Keep the old cache receipt, but hide
    // an unverified texture until its current Gallery generation is admitted.
    retry: Option<ThumbnailRetry>,
    observation: Option<ThumbnailObservation>,
    checked_refresh: u64,
}
struct ThumbnailCache<T> {
    entries: HashMap<String, CachedThumbnail<T>>,
    bytes: usize,
}
impl<T> ThumbnailCache<T> {
    fn new() -> Self {
        Self { entries: HashMap::new(), bytes: 0 }
    }
    fn clear(&mut self) {
        self.entries.clear();
        self.bytes = 0;
    }
    fn remove(&mut self, dir: &str) {
        if let Some(old) = self.entries.remove(dir) {
            self.bytes = self.bytes.saturating_sub(old.bytes);
        }
    }
    // Called only before texture creation at the beginning of a frame.
    // Empty/missing pictures consume an entry even though they use no
    // texture bytes. Ties use the folder name for deterministic eviction.
    #[cfg(test)]
    fn room_for(&mut self, dir: &str, bytes: usize) -> bool {
        self.room_for_protected(dir, bytes, None)
    }
    fn room_for_protected(&mut self, dir: &str, bytes: usize, visible_frame: Option<u64>) -> bool {
        if bytes > THUMBNAIL_CACHE_BYTES {
            return false;
        }
        let mut held = self.bytes.saturating_sub(self.entries.get(dir).map_or(0, |e| e.bytes));
        let mut count = self.entries.len() - (self.entries.contains_key(dir) as usize);
        if count < THUMBNAIL_CACHE_ENTRIES && held <= THUMBNAIL_CACHE_BYTES - bytes {
            self.remove(dir);
            return true;
        }
        let mut oldest: Vec<_> = self
            .entries
            .iter()
            .filter(|(name, entry)| {
                name.as_str() != dir && !(entry.texture.is_some() && visible_frame == Some(entry.used))
            })
            .map(|(name, entry)| (entry.used, name.clone(), entry.bytes))
            .collect();
        oldest.sort_unstable();
        let mut victims = Vec::new();
        for (_, name, b) in oldest {
            if count < THUMBNAIL_CACHE_ENTRIES && held <= THUMBNAIL_CACHE_BYTES - bytes {
                break;
            }
            held = held.saturating_sub(b);
            count -= 1;
            victims.push(name);
        }
        if count >= THUMBNAIL_CACHE_ENTRIES || held > THUMBNAIL_CACHE_BYTES - bytes {
            return false;
        }
        self.remove(dir);
        for name in victims {
            self.remove(&name);
        }
        true
    }
    fn insert(&mut self, dir: String, modified: i64, texture: Option<T>, bytes: usize, used: u64) {
        // room_for is required before actual creation; retain a safe
        // independent guard if a caller ever violates that contract.
        self.remove(&dir);
        if self.entries.len() >= THUMBNAIL_CACHE_ENTRIES
            || bytes > THUMBNAIL_CACHE_BYTES
            || self.bytes > THUMBNAIL_CACHE_BYTES - bytes
        {
            return;
        }
        self.bytes += bytes;
        self.entries.insert(
            dir,
            CachedThumbnail { modified, texture, bytes, used, retry: None, observation: None, checked_refresh: 0 },
        );
    }
    fn request_state(&self, dir: &str, modified: i64, now: Instant, refresh: u64) -> (bool, Option<Duration>) {
        let Some(entry) = self.entries.get(dir) else { return (true, None) };
        let retry = entry.retry.filter(|r| r.modified == modified);
        let waiting = retry.and_then(|r| r.due.checked_duration_since(now)).filter(|d| !d.is_zero());
        let recheck = entry.observation.is_some() && entry.checked_refresh != refresh;
        (entry.modified != modified || retry.is_some() || recheck, waiting)
    }
    fn defer(&mut self, dir: &str, modified: i64, now: Instant, used: u64) {
        let retry = ThumbnailRetry { modified, due: now + THUMBNAIL_RETRY };
        if let Some(entry) = self.entries.get_mut(dir) {
            entry.retry = Some(retry);
            entry.used = used;
            return;
        }
        // A temporary empty slot also counts against the existing bound.
        if self.room_for_protected(dir, 0, Some(used.saturating_sub(1))) {
            self.insert(dir.to_owned(), modified, None, 0, used);
            if let Some(entry) = self.entries.get_mut(dir) {
                entry.retry = Some(retry);
            }
        }
    }
    fn observation_hint(&self, dir: &str, modified: i64) -> Option<ThumbnailObservation> {
        let entry = self.entries.get(dir)?;
        if entry.modified != modified {
            return None;
        }
        entry.observation.clone()
    }
    fn record_observation(&mut self, dir: &str, observation: ThumbnailObservation, refresh: u64) {
        if let Some(entry) = self.entries.get_mut(dir) {
            entry.observation = Some(observation);
            entry.checked_refresh = refresh;
        }
    }
    fn unchanged_observation(
        &mut self,
        dir: &str,
        modified: i64,
        observation: &ThumbnailObservation,
        refresh: u64,
    ) -> bool {
        let Some(entry) = self.entries.get_mut(dir) else { return false };
        if entry.modified != modified || entry.observation.as_ref() != Some(observation) {
            return false;
        }
        entry.checked_refresh = refresh;
        entry.retry = None;
        true
    }
    fn visible(&mut self, dir: &str, modified: i64, refresh: u64, frame: u64) -> Option<&T> {
        let entry = self.entries.get_mut(dir)?;
        if entry.modified != modified
            || entry.checked_refresh != refresh
            || entry.observation.is_none()
            || entry.retry.is_some()
        {
            return None;
        }
        let texture = entry.texture.as_ref()?;
        entry.used = frame;
        Some(texture)
    }
}

#[derive(Clone, Copy)]
struct ThumbnailPending {
    token: u64,
    asked: i64,
    wanted: i64,
    refresh: u64,
}
struct ThumbnailRequest {
    dir: String,
    modified: i64,
    token: u64,
    refresh: u64,
    hint: Option<ThumbnailObservation>,
}
struct ThumbnailReply {
    request: ThumbnailRequest,
    read: ThumbnailRead,
}

enum ThumbnailRead {
    Stable { image: Option<egui::ColorImage>, observation: ThumbnailObservation },
    // A verified existing positive OR negative cache receipt, with no second decode.
    Unchanged { observation: ThumbnailObservation },
    // Source was not a stable instance of the requested document and
    // thumbnail; not a genuine negative for that artwork revision.
    Retry,
}
impl ThumbnailRead {
    fn current(self, dir: &str, modified: i64) -> Result<(Option<egui::ColorImage>, ThumbnailObservation), ()> {
        match self {
            Self::Stable { image, observation } if observation.still_current(dir, modified) => Ok((image, observation)),
            Self::Unchanged { observation } if observation.still_current(dir, modified) => Ok((None, observation)),
            _ => Err(()),
        }
    }
}

fn accept_thumbnail_reply(
    pending: &mut HashMap<String, ThumbnailPending>,
    dir: &str,
    token: u64,
    modified: i64,
    refresh: u64,
    actual: Option<i64>,
    actual_refresh: u64,
) -> bool {
    let Some(p) = pending.get(dir).copied() else { return false };
    // A stale result cannot remove a newer in-flight request.
    if p.token != token || p.asked != modified || p.refresh != refresh {
        return false;
    }
    pending.remove(dir);
    p.wanted == modified && actual == Some(modified) && refresh == actual_refresh
}

type ThumbnailIdentity = (u64, [u8; 16]);

fn open_preview_source(path: &std::path::Path, directory: bool) -> Option<std::fs::File> {
    let before = std::fs::symlink_metadata(path).ok()?;
    if (directory && !before.file_type().is_dir()) || (!directory && !before.file_type().is_file()) {
        return None;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt as _;
        if before.file_attributes() & 0x400 != 0 {
            return None;
        }
    }
    let mut options = std::fs::File::options();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | if directory { libc::O_DIRECTORY } else { 0 });
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt as _;
        // OPEN_REPARSE_POINT, plus BACKUP_SEMANTICS for a directory metadata handle.
        options.custom_flags(0x0020_0000 | if directory { 0x0200_0000 } else { 0 });
        if directory {
            options.access_mode(0x80);
        }
    }
    #[cfg(not(any(unix, windows)))]
    return None;
    let file = options.open(path).ok()?;
    let meta = file.metadata().ok()?;
    if (directory && !meta.is_dir()) || (!directory && !meta.is_file()) {
        return None;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt as _;
        if meta.file_attributes() & 0x400 != 0 {
            return None;
        }
    }
    Some(file)
}

#[cfg(unix)]
fn preview_source_key(file: &std::fs::File) -> Option<(ThumbnailIdentity, (i64, i64))> {
    use std::os::unix::fs::MetadataExt as _;
    let meta = file.metadata().ok()?;
    if meta.ino() == 0 {
        return None;
    }
    Some(((meta.dev(), u128::from(meta.ino()).to_le_bytes()), (meta.ctime(), meta.ctime_nsec())))
}
#[cfg(windows)]
#[allow(unsafe_code)]
fn preview_source_key(file: &std::fs::File) -> Option<(ThumbnailIdentity, (i64, i64))> {
    use std::os::windows::io::AsRawHandle as _;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Storage::FileSystem::{
        FILE_BASIC_INFO, FILE_ID_INFO, FileBasicInfo, FileIdInfo, GetFileInformationByHandleEx,
    };
    let mut id = FILE_ID_INFO::default();
    let mut basic = FILE_BASIC_INFO::default();
    // SAFETY: the File keeps its handle live; initialized correctly sized output records.
    unsafe {
        GetFileInformationByHandleEx(
            HANDLE(file.as_raw_handle()),
            FileIdInfo,
            (&mut id as *mut FILE_ID_INFO).cast(),
            std::mem::size_of::<FILE_ID_INFO>() as u32,
        )
        .ok()?;
        GetFileInformationByHandleEx(
            HANDLE(file.as_raw_handle()),
            FileBasicInfo,
            (&mut basic as *mut FILE_BASIC_INFO).cast(),
            std::mem::size_of::<FILE_BASIC_INFO>() as u32,
        )
        .ok()?;
    }
    if id.FileId.Identifier == [0; 16] {
        return None;
    }
    Some(((id.VolumeSerialNumber, id.FileId.Identifier), (basic.ChangeTime, 0)))
}
#[cfg(not(any(unix, windows)))]
fn preview_source_key(_: &std::fs::File) -> Option<(ThumbnailIdentity, (i64, i64))> {
    None
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ThumbnailFileStamp {
    len: u64,
    modified: std::time::SystemTime,
    key: ThumbnailIdentity,
    changed: (i64, i64),
}
impl ThumbnailFileStamp {
    fn opened(file: &std::fs::File) -> Option<Self> {
        let meta = file.metadata().ok()?;
        if !meta.is_file() {
            return None;
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt as _;
            if meta.file_attributes() & 0x400 != 0 {
                return None;
            }
        }
        let (key, changed) = preview_source_key(file)?;
        Some(Self { len: meta.len(), modified: meta.modified().ok()?, key, changed })
    }
    fn path(path: &std::path::Path) -> Option<Self> {
        Self::opened(&open_preview_source(path, false)?)
    }
    fn gallery_time(&self) -> i64 {
        self.modified.duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PreviewOwner {
    folder: ThumbnailIdentity,
    parent: ThumbnailIdentity,
    document: ThumbnailFileStamp,
}
impl PreviewOwner {
    fn observe(dir: &str, modified: i64) -> Option<Self> {
        let path = std::path::Path::new(dir);
        let folder = preview_source_key(&open_preview_source(path, true)?)?.0;
        let parent = preview_source_key(&open_preview_source(path.parent()?, true)?)?.0;
        let document = ThumbnailFileStamp::path(&path.join("artwork.json"))?;
        if document.gallery_time() != modified {
            return None;
        }
        Some(Self { folder, parent, document })
    }
    fn still_current(&self, dir: &str, modified: i64) -> bool {
        Self::observe(dir, modified).as_ref() == Some(self)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ThumbnailObservation {
    owner: PreviewOwner,
    // None is the stable absence of a regular readable thumbnail source,
    // including a path refused for not being a regular file.
    source: Option<ThumbnailFileStamp>,
}
impl ThumbnailObservation {
    fn observe(dir: &str, modified: i64) -> Option<Self> {
        let root = std::path::Path::new(dir);
        let owner = PreviewOwner::observe(dir, modified)?;
        let source = match std::fs::symlink_metadata(root.join("thumbnail.png")) {
            Ok(meta) if meta.file_type().is_file() => Some(ThumbnailFileStamp::path(&root.join("thumbnail.png"))?),
            Ok(_) => None,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            // Permission failure/unavailable filesystem metadata is not
            // evidence of a stable missing thumbnail.
            Err(_) => return None,
        };
        Some(Self { owner, source })
    }
    fn still_current(&self, dir: &str, modified: i64) -> bool {
        Self::observe(dir, modified).as_ref() == Some(self)
    }
}

/// Decode only a stable instance of the requested owner's thumbnail.
/// A missing/corrupt stable file is cacheable; a disappearing/replaced
/// source or revision mismatch is not. Observe even a negative result
/// before and after, not merely successful decodes. A separate bounded
/// mailbox-admission observation is required when the result is used.
fn read_gallery_thumbnail(dir: &str, modified: i64) -> ThumbnailRead {
    let Some(observation) = ThumbnailObservation::observe(dir, modified) else { return ThumbnailRead::Retry };
    let path = std::path::Path::new(dir).join("thumbnail.png");
    let image = match observation.source.as_ref() {
        Some(source) if source.len <= 128 << 20 => {
            let Some(file) = open_preview_source(&path, false) else { return ThumbnailRead::Retry };
            let actual = ThumbnailFileStamp::opened(&file);
            if actual.as_ref() != Some(source) {
                return ThumbnailRead::Retry;
            }
            match decode_gallery_thumbnail(file) {
                Ok(image) => image,
                Err(()) => return ThumbnailRead::Retry,
            }
        }
        _ => None,
    };
    if !observation.still_current(dir, modified) {
        return ThumbnailRead::Retry;
    }
    ThumbnailRead::Stable { image, observation }
}

/// Imported unused text/ICC metadata cannot inflate a huge allocation:
/// the former reader also displayed its straight RGBA rather than
/// interpreting ICC. Limits apply to Gallery thumbnails alone, never
/// full Preview, import, native paint or export.
fn decode_gallery_thumbnail(mut file: std::fs::File) -> Result<Option<egui::ColorImage>, ()> {
    use std::io::Read as _;
    let len = usize::try_from(file.metadata().map_err(|_| ())?.len()).ok();
    let Some(len) = len.filter(|&n| (33..=THUMBNAIL_MAX_COMPRESSED).contains(&n)) else { return Ok(None) };
    let mut header = [0u8; 33];
    if let Err(e) = file.read_exact(&mut header) {
        return if e.kind() == std::io::ErrorKind::UnexpectedEof { Ok(None) } else { Err(()) };
    }
    // Before PNG's read_info can allocate row/interlace/metadata state, admit the literal IHDR.
    if &header[..8] != b"\x89PNG\r\n\x1a\n" || header[8..12] != [0, 0, 0, 13] || &header[12..16] != b"IHDR" {
        return Ok(None);
    }
    let w = u32::from_be_bytes(header[16..20].try_into().map_err(|_| ())?);
    let h = u32::from_be_bytes(header[20..24].try_into().map_err(|_| ())?);
    if w == 0 || h == 0 || w > THUMBNAIL_MAX_SIDE || h > THUMBNAIL_MAX_SIDE {
        return Ok(None);
    }
    if (w as usize).checked_mul(h as usize).and_then(|n| n.checked_mul(4)).is_none_or(|n| n > THUMBNAIL_MAX_BYTES) {
        return Ok(None);
    }
    // Bounded compressed scratch: do not allow a growing file to expand this read.
    let mut encoded = vec![0u8; len];
    encoded[..header.len()].copy_from_slice(&header);
    file.read_exact(&mut encoded[header.len()..]).map_err(|_| ())?;
    // Probe a single byte without growing the bounded allocation.
    let mut extra = [0u8; 1];
    match file.read_exact(&mut extra) {
        Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => (),
        _ => return Err(()),
    }
    // A short malformed regular file can be a stable negative when its
    // exact source stamp survives the surrounding checks. An unrelated
    // underlying I/O error is not an assertion that the artwork has
    // no thumbnail, even when file metadata happened not to change.
    fn decode<T>(result: Result<T, png::DecodingError>) -> Result<Option<T>, ()> {
        match result {
            Ok(data) => Ok(Some(data)),
            Err(png::DecodingError::IoError(e)) if e.kind() != std::io::ErrorKind::UnexpectedEof => Err(()),
            Err(_) => Ok(None),
        }
    }
    let mut decoder = png::Decoder::new(std::io::Cursor::new(encoded));
    decoder.set_transformations(png::Transformations::normalize_to_color8() | png::Transformations::ALPHA);
    decoder.set_ignore_iccp_chunk(true);
    decoder.set_ignore_text_chunk(true);
    decoder.set_limits(png::Limits { bytes: THUMBNAIL_DECODER_SCRATCH });
    let Some(mut reader) = decode(decoder.read_info())? else { return Ok(None) };
    let info = reader.info();
    if (info.width, info.height) != (w, h) {
        return Ok(None);
    }
    let Some(pixels) = (w as usize).checked_mul(h as usize) else { return Ok(None) };
    if pixels.checked_mul(4).is_none_or(|n| n > THUMBNAIL_MAX_BYTES) {
        return Ok(None);
    }
    let Some(size) = reader.output_buffer_size() else { return Ok(None) };
    if size > THUMBNAIL_MAX_BYTES {
        return Ok(None);
    }
    let mut buf = vec![0; size];
    let Some(frame) = decode(reader.next_frame(&mut buf))? else { return Ok(None) };
    if (frame.width, frame.height) != (w, h) {
        return Ok(None);
    }
    let Some(data) = buf.get(..frame.buffer_size()) else { return Ok(None) };
    let dimensions = [w as usize, h as usize];
    // Ordinary native RGBA requires no intermediate full-frame clone.
    // Its exact pixels enter the one egui ColorImage directly.
    Ok(Some(match frame.color_type {
        png::ColorType::Rgba if data.len() == pixels * 4 => egui::ColorImage::from_rgba_unmultiplied(dimensions, data),
        png::ColorType::GrayscaleAlpha if data.len() == pixels * 2 => egui::ColorImage::new(
            dimensions,
            data.as_chunks::<2>().0.iter().map(|&[g, a]| Color32::from_rgba_unmultiplied(g, g, g, a)).collect(),
        ),
        _ => return Ok(None),
    }))
}

/// Recheck either cached outcome at a real list refresh. An exact unchanged
/// observation skips decode/GPU allocation; a new owner or source must decode again.
fn read_thumbnail_request(request: &ThumbnailRequest, read_one: &impl Fn(&str, i64) -> ThumbnailRead) -> ThumbnailRead {
    if let Some(observation) = request.hint.as_ref()
        && observation.still_current(&request.dir, request.modified)
    {
        ThumbnailRead::Unchanged { observation: observation.clone() }
    } else {
        read_one(&request.dir, request.modified)
    }
}

/// One background thumbnail worker. Fixed request bound plus a single
/// completed reply slot; dropping either end cancels the queued reads
/// after the active decode, without joining an IO worker on the UI thread.
struct ThumbnailReader {
    asks: std::sync::mpsc::SyncSender<ThumbnailRequest>,
    read: std::sync::mpsc::Receiver<ThumbnailReply>,
}
impl ThumbnailReader {
    fn start() -> Self {
        Self::with_read(read_gallery_thumbnail).0
    }
    fn with_read(
        read_one: impl Fn(&str, i64) -> ThumbnailRead + Send + 'static,
    ) -> (Self, Option<std::thread::JoinHandle<()>>) {
        let (asks, asked) = std::sync::mpsc::sync_channel::<ThumbnailRequest>(THUMBNAIL_REQUESTS);
        let (send, read) = std::sync::mpsc::sync_channel(1);
        let worker = std::thread::Builder::new()
            .name("thumbnails".into())
            .spawn(move || {
                for request in asked {
                    let read = read_thumbnail_request(&request, &read_one);
                    if send.send(ThumbnailReply { request, read }).is_err() {
                        break;
                    }
                }
            })
            .ok();
        (Self { asks, read }, worker)
    }
}

#[cfg(test)]
mod bounded_gallery_thumbnail_tests {
    use super::*;
    #[test]
    fn thumbnail_cache_bounds_actual_bytes_entries_and_deterministic_oldest() {
        let mut cache = ThumbnailCache::<u32>::new();
        let half = THUMBNAIL_CACHE_BYTES / 2;
        assert!(cache.room_for("first", half));
        cache.insert("first".into(), 7, Some(1), half, 1);
        assert!(cache.room_for("second", half));
        cache.insert("second".into(), 7, Some(2), half, 3);
        cache.entries.get_mut("first").unwrap().used = 4;
        assert!(cache.room_for("new", half));
        assert!(cache.entries.contains_key("first") && !cache.entries.contains_key("second"));
        cache.insert("new".into(), 8, Some(3), half, 5);
        assert_eq!(cache.bytes, THUMBNAIL_CACHE_BYTES);
        assert!(!cache.room_for("giant", THUMBNAIL_CACHE_BYTES + 1));
        assert!(!cache.room_for_protected("pinned", THUMBNAIL_CACHE_BYTES, Some(4)));
        assert!(cache.entries.contains_key("first"), "a failed budget admission preserves a visible texture");
        for i in 0..10_000 {
            let name = format!("visible-{i}");
            let bytes = if i % 3 == 0 { THUMBNAIL_MAX_BYTES } else { 0 };
            assert!(cache.room_for(&name, bytes));
            cache.insert(name, 9, (bytes != 0).then_some(i as u32), bytes, (i + 10) as u64);
            assert!(cache.entries.len() <= THUMBNAIL_CACHE_ENTRIES && cache.bytes <= THUMBNAIL_CACHE_BYTES);
        }
        assert!(cache.entries.len() <= THUMBNAIL_CACHE_ENTRIES && cache.bytes <= THUMBNAIL_CACHE_BYTES);
        cache.clear();
        assert_eq!(cache.bytes, 0);
        assert!(cache.entries.is_empty());
    }

    #[test]
    fn stale_thumbnail_reply_cannot_replace_or_remove_the_actual_newer_request() {
        let mut p = HashMap::new();
        p.insert("a".to_owned(), ThumbnailPending { token: 8, asked: 33, wanted: 44, refresh: 1 });
        assert!(!accept_thumbnail_reply(&mut p, "a", 7, 33, 1, Some(44), 1));
        assert_eq!(p.get("a").unwrap().token, 8);
        assert!(!accept_thumbnail_reply(&mut p, "a", 8, 33, 1, Some(44), 1));
        assert!(p.is_empty());
        p.insert("a".to_owned(), ThumbnailPending { token: 9, asked: 44, wanted: 44, refresh: 1 });
        assert!(!accept_thumbnail_reply(&mut p, "a", 8, 44, 1, Some(44), 1));
        assert!(accept_thumbnail_reply(&mut p, "a", 9, 44, 1, Some(44), 1));
        assert!(!accept_thumbnail_reply(&mut p, "a", 9, 44, 1, Some(44), 1));
        p.insert("a".to_owned(), ThumbnailPending { token: 10, asked: 44, wanted: 44, refresh: 1 });
        assert!(!accept_thumbnail_reply(&mut p, "a", 10, 44, 1, Some(55), 1));
        p.insert("a".to_owned(), ThumbnailPending { token: 11, asked: 44, wanted: 44, refresh: 1 });
        assert!(!accept_thumbnail_reply(&mut p, "a", 11, 44, 1, Some(44), 2));
        p.insert("a".to_owned(), ThumbnailPending { token: 12, asked: 44, wanted: 44, refresh: 2 });
        assert!(!accept_thumbnail_reply(&mut p, "a", 12, 44, 2, None, 2));
    }

    #[test]
    fn thumbnail_stamp_index_matches_old_first_hit_including_every_stack_child() {
        let art = |dir: &str, modified_ms: i64| GalleryArtwork {
            dir: dir.into(),
            name: dir.into(),
            generated_untitled: false,
            width: 2,
            height: 3,
            modified_ms,
            turns: 0,
        };
        let entries = vec![
            GalleryEntry::Stack {
                dir: "stack".into(),
                name: "Stack".into(),
                artworks: vec![art("other", 1), art("dup", 2)],
            },
            GalleryEntry::Artwork { artwork: art("dup", 9) },
            GalleryEntry::Stack {
                dir: "second".into(),
                name: "Second".into(),
                artworks: vec![art("dup", 11), art("x", 12)],
            },
        ];
        let index = gallery_entry_stamps(&entries);
        for dir in ["other", "dup", "x", "stack", "second", "notthere"] {
            let old = entries.iter().find_map(|entry| match entry {
                GalleryEntry::Artwork { artwork } if artwork.dir == dir => Some(artwork.modified_ms),
                GalleryEntry::Stack { artworks, .. } => artworks.iter().find(|a| a.dir == dir).map(|a| a.modified_ms),
                _ => None,
            });
            assert_eq!(index.get(dir).copied(), old);
        }
        assert_eq!(index.get("dup"), Some(&2));
        let many: Vec<_> =
            (0..25_000).map(|i| GalleryEntry::Artwork { artwork: art(&format!("art-{i}"), i) }).collect();
        let stamps = gallery_entry_stamps(&many);
        assert_eq!(stamps.len(), 25_000);
        assert_eq!(stamps.get("art-24999"), Some(&24999));
    }

    #[test]
    fn transient_thumbnail_race_keeps_old_picture_and_bounded_retry_not_a_negative() {
        let mut cache = ThumbnailCache::<u32>::new();
        let now = Instant::now();
        assert!(cache.room_for("a", 4));
        cache.insert("a".into(), 10, Some(8), 4, 1);
        cache.defer("a", 11, now, 2);
        assert_eq!(cache.entries.get("a").unwrap().texture, Some(8));
        assert_eq!(cache.entries.get("a").unwrap().modified, 10);
        assert_eq!(cache.bytes, 4);
        assert_eq!(cache.request_state("a", 11, now, 1), (true, Some(THUMBNAIL_RETRY)));
        assert_eq!(cache.request_state("a", 12, now, 1), (true, None));
        assert_eq!(cache.request_state("a", 11, now + THUMBNAIL_RETRY, 1), (true, None));
        cache.defer("cold", 20, now, 3);
        assert_eq!(cache.request_state("cold", 20, now, 1), (true, Some(THUMBNAIL_RETRY)));
        // A completed stable negative remains an ordinary negative until
        // the next actual Gallery refresh, unlike transient retry.
        assert!(cache.room_for("missing", 0));
        cache.insert("missing".into(), 30, None, 0, 4);
        assert_eq!(cache.request_state("missing", 30, now, 1), (false, None));
        // A list refresh does not erase actual positive cache entries or
        // remove retry cooldowns. A new revision is independent.
        assert_eq!(cache.request_state("a", 10, now, 2), (false, None));
        assert_eq!(cache.request_state("a", 11, now, 2), (true, Some(THUMBNAIL_RETRY)));
        assert_eq!(cache.entries.get("a").unwrap().texture, Some(8));
        assert_eq!(cache.bytes, 4);
        for i in 0..(THUMBNAIL_CACHE_ENTRIES * 2) {
            cache.defer(&format!("retry-{i}"), 1, now, (i + 5) as u64);
        }
        assert!(cache.entries.len() <= THUMBNAIL_CACHE_ENTRIES);
    }

    #[test]
    fn real_thumbnail_mailbox_admission_refuses_changed_positive_and_negative_source_at_same_document_stamp() {
        let dir = std::env::temp_dir().join(format!("procraft-gallery-thumb-race-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let root = dir.to_string_lossy();
        let doc = dir.join("artwork.json");
        std::fs::write(&doc, br#"{"name":"Gallery test","document":{"width":2,"height":1}}"#).unwrap();
        let when = ThumbnailFileStamp::path(&doc).unwrap().gallery_time();
        let path = dir.join("thumbnail.png");
        let put = |bytes: &[u8]| {
            let stage = dir.join("thumb.next");
            let mut writer = png::Encoder::new(std::fs::File::create(&stage).unwrap(), 2, 1);
            writer.set_color(png::ColorType::Rgba);
            writer.set_depth(png::BitDepth::Eight);
            let mut out = writer.write_header().unwrap();
            out.write_image_data(bytes).unwrap();
            out.finish().unwrap();
            if path.exists() {
                std::fs::remove_file(&path).unwrap();
            }
            std::fs::rename(stage, &path).unwrap();
        };
        // A genuine absent thumbnail is a stable negative; if it is
        // created while the result is in flight, never cache that result.
        let absent = read_gallery_thumbnail(&root, when);
        assert!(matches!(&absent, ThumbnailRead::Stable { image: None, .. }));
        let mut cache = ThumbnailCache::<u32>::new();
        let (_, observed) = read_gallery_thumbnail(&root, when).current(&root, when).unwrap();
        assert!(cache.room_for(&root, 0));
        cache.insert(root.to_string(), when, None, 0, 5);
        cache.record_observation(&root, observed.clone(), 1);
        let now = Instant::now();
        assert_eq!(cache.request_state(&root, when, now, 1), (false, None));
        assert_eq!(cache.request_state(&root, when, now, 2), (true, None));
        let request = ThumbnailRequest {
            dir: root.to_string(),
            modified: when,
            token: 1,
            refresh: 2,
            hint: cache.observation_hint(&root, when),
        };
        let unchanged = read_thumbnail_request(&request, &|_, _| panic!("unchanged negative must not decode"));
        let (image, verified) = unchanged.current(&root, when).unwrap();
        assert!(image.is_none());
        assert!(cache.unchanged_observation(&root, when, &verified, 2));
        assert_eq!(cache.request_state(&root, when, now, 2), (false, None));
        assert_eq!(cache.entries.len(), 1);
        assert_eq!(cache.bytes, 0);
        assert_eq!(cache.entries.get(root.as_ref()).unwrap().used, 5);
        let first = [255, 0, 0, 255, 0, 0, 0, 255];
        put(&first);
        assert!(absent.current(&root, when).is_err());
        let rechecked = read_thumbnail_request(&request, &read_gallery_thumbnail);
        assert!(rechecked.current(&root, when).unwrap().0.is_some(), "new source at same document stamp is decoded");
        let red = read_gallery_thumbnail(&root, when);
        assert!(matches!(&red, ThumbnailRead::Stable { image: Some(_), .. }));
        // Same doc revision, different actual thumbnail file.
        let next = [12, 34, 56, 255, 4, 5, 6, 7];
        put(&next);
        assert!(red.current(&root, when).is_err());
        let actual = read_gallery_thumbnail(&root, when).current(&root, when).unwrap().0.unwrap();
        assert_eq!(actual.pixels, egui::ColorImage::from_rgba_unmultiplied([2, 1], &next).pixels);
        // Stable damaged data is negative, not a transient race; changing
        // it before admission must invalidate that negative as well.
        std::fs::write(&path, b"bad PNG").unwrap();
        let damaged = read_gallery_thumbnail(&root, when);
        assert!(matches!(&damaged, ThumbnailRead::Stable { image: None, .. }));
        put(&first);
        assert!(damaged.current(&root, when).is_err());
        // Same document path is a different actual owner even if the
        // displayed timestamp falls in the same millisecond.
        let loaded = read_gallery_thumbnail(&root, when);
        std::fs::write(&doc, br#"{"name":"changed artwork","document":{"width":3,"height":1}}"#).unwrap();
        assert!(loaded.current(&root, when).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn positive_thumbnail_revalidates_after_refresh_same_timestamp_and_never_draws_stale_owner() {
        use std::fs;
        let parent = std::env::temp_dir().join(format!("menrva-thumb-owner-{}", std::process::id()));
        let _ = fs::remove_dir_all(&parent);
        fs::create_dir_all(&parent).unwrap();
        let dir = parent.join("art");
        fs::create_dir(&dir).unwrap();
        let doc = dir.join("artwork.json");
        fs::write(&doc, br#"{"name":"same","document":{"width":1,"height":1}}"#).unwrap();
        let stamp = ThumbnailFileStamp::path(&doc).unwrap();
        let when = stamp.gallery_time();
        let put = |path: &std::path::Path, rgba: &[u8]| {
            let mut e = png::Encoder::new(fs::File::create(path).unwrap(), 1, 1);
            e.set_color(png::ColorType::Rgba);
            e.set_depth(png::BitDepth::Eight);
            let mut w = e.write_header().unwrap();
            w.write_image_data(rgba).unwrap();
            w.finish().unwrap();
        };
        put(&dir.join("thumbnail.png"), &[255, 0, 0, 255]);
        let root = dir.to_string_lossy().into_owned();
        let (image, observed) = read_gallery_thumbnail(&root, when).current(&root, when).unwrap();
        assert!(image.is_some());
        let mut cache = ThumbnailCache::new();
        assert!(cache.room_for(&root, 4));
        cache.insert(root.clone(), when, Some(1u32), 4, 1);
        cache.record_observation(&root, observed.clone(), 1);
        assert_eq!(cache.visible(&root, when, 1, 1), Some(&1));
        assert!(cache.visible(&root, when, 2, 2).is_none(), "unverified prior generation is hidden");
        let request = ThumbnailRequest {
            dir: root.clone(),
            modified: when,
            token: 1,
            refresh: 2,
            hint: cache.observation_hint(&root, when),
        };
        let hit = read_thumbnail_request(&request, &|_, _| panic!("unchanged positive must not decode"));
        assert!(matches!(&hit, ThumbnailRead::Unchanged { .. }));
        let (_, verified) = hit.current(&root, when).unwrap();
        assert!(cache.unchanged_observation(&root, when, &verified, 2));
        assert_eq!(cache.visible(&root, when, 2, 2), Some(&1));
        let stale = read_gallery_thumbnail(&root, when);
        fs::rename(&dir, parent.join("old-art")).unwrap();
        fs::create_dir(&dir).unwrap();
        fs::copy(parent.join("old-art/artwork.json"), &doc).unwrap();
        fs::File::options().write(true).open(&doc).unwrap().set_modified(stamp.modified).unwrap();
        put(&dir.join("thumbnail.png"), &[0, 255, 0, 255]);
        assert_eq!(ThumbnailFileStamp::path(&doc).unwrap().gallery_time(), when);
        assert!(stale.current(&root, when).is_err());
        assert!(cache.visible(&root, when, 3, 3).is_none());
        let replacement = read_thumbnail_request(&request, &read_gallery_thumbnail);
        let (image, owner) = replacement.current(&root, when).unwrap();
        assert_eq!(image.unwrap().pixels, [Color32::from_rgba_unmultiplied(0, 255, 0, 255)]);
        assert_ne!(owner, observed);
        assert!(!cache.unchanged_observation(&root, when, &owner, 3));
        fs::remove_dir_all(parent).unwrap();
    }

    #[test]
    fn thumbnail_worker_bounds_queued_jobs_and_drops_pending_when_gallery_closes() {
        use std::sync::{
            Barrier,
            atomic::{AtomicUsize, Ordering},
        };
        let entered = Arc::new(Barrier::new(2));
        let release = Arc::new(Barrier::new(2));
        let calls = Arc::new(AtomicUsize::new(0));
        let (e, r, c) = (entered.clone(), release.clone(), calls.clone());
        let (reader, worker) = ThumbnailReader::with_read(move |_, _| {
            c.fetch_add(1, Ordering::SeqCst);
            e.wait();
            r.wait();
            ThumbnailRead::Retry
        });
        let request =
            |token| ThumbnailRequest { dir: format!("test-{token}"), modified: 0, token, refresh: 1, hint: None };
        assert!(reader.asks.try_send(request(0)).is_ok());
        entered.wait();
        for token in 1..=THUMBNAIL_REQUESTS as u64 {
            assert!(reader.asks.try_send(request(token)).is_ok());
        }
        assert!(matches!(reader.asks.try_send(request(99)), Err(std::sync::mpsc::TrySendError::Full(_))));
        drop(reader);
        release.wait();
        worker.unwrap().join().unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), 1, "closed gallery does not decode queued thumbnails");
    }

    #[test]
    fn native_gallery_thumbnail_exact_pixels_and_owner_stamps_with_giant_header_refusal() {
        let dir = std::env::temp_dir().join(format!("procraft-gallery-thumb-bound-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let root = dir.to_string_lossy();
        let doc = dir.join("artwork.json");
        std::fs::write(&doc, br#"{"name":"Gallery test","document":{"width":512,"height":137}}"#).unwrap();
        let when = ThumbnailFileStamp::path(&doc).unwrap().gallery_time();
        let path = dir.join("thumbnail.png");
        let png = |w, h, rgba: &[u8]| {
            let mut e = png::Encoder::new(std::fs::File::create(&path).unwrap(), w, h);
            e.set_color(png::ColorType::Rgba);
            e.set_depth(png::BitDepth::Eight);
            let mut out = e.write_header().unwrap();
            out.write_image_data(rgba).unwrap();
            out.finish().unwrap();
        };
        let actual: Vec<u8> = (0..512 * 137u32).flat_map(|i| [i as u8, (i >> 3) as u8, 68, (i >> 5) as u8]).collect();
        png(512, 137, &actual);
        let old = crate::files::read_png(&path).unwrap();
        let want = egui::ColorImage::from_rgba_unmultiplied([512, 137], &old.rgba);
        let got = read_gallery_thumbnail(&root, when).current(&root, when).unwrap().0.unwrap();
        assert_eq!(got.size, want.size);
        assert_eq!(got.pixels, want.pixels);
        assert!(read_gallery_thumbnail(&root, when.wrapping_add(1)).current(&root, when.wrapping_add(1)).is_err());
        // The largest native package QuickLook remains pixel-for-pixel, not downscaled.
        let square = vec![77; THUMBNAIL_MAX_BYTES];
        png(THUMBNAIL_MAX_SIDE, THUMBNAIL_MAX_SIDE, &square);
        let image = read_gallery_thumbnail(&root, when).current(&root, when).unwrap().0.unwrap();
        assert_eq!(image.size, [1024, 1024]);
        assert_eq!(image.pixels.len() * 4, THUMBNAIL_MAX_BYTES);
        assert!(image.pixels.iter().all(|pixel| *pixel == Color32::from_rgba_unmultiplied(77, 77, 77, 77)));
        // Real IHDR headers claiming excessive extents, refused before PNG read_info or pixel allocation.
        for side in [1025u32, 32768] {
            let mut header = [0u8; 33];
            header[..8].copy_from_slice(b"\x89PNG\r\n\x1a\n");
            header[8..12].copy_from_slice(&13u32.to_be_bytes());
            header[12..16].copy_from_slice(b"IHDR");
            header[16..20].copy_from_slice(&side.to_be_bytes());
            header[20..24].copy_from_slice(&side.to_be_bytes());
            header[24] = 8;
            header[25] = 6;
            std::fs::write(&path, header).unwrap();
            assert!(read_gallery_thumbnail(&root, when).current(&root, when).unwrap().0.is_none());
        }
        // Compressed/file bytes bound independent of image dimensions.
        png(1, 1, &[1, 2, 3, 255]);
        std::fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_len((THUMBNAIL_MAX_COMPRESSED + 1) as u64)
            .unwrap();
        assert!(read_gallery_thumbnail(&root, when).current(&root, when).unwrap().0.is_none());
        #[cfg(unix)]
        {
            let outside = dir.join("elsewhere.png");
            std::fs::rename(&path, &outside).unwrap();
            std::os::unix::fs::symlink(&outside, &path).unwrap();
            assert!(read_gallery_thumbnail(&root, when).current(&root, when).unwrap().0.is_none());
            assert!(outside.is_file());
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

/// Select's action for a button of the title row.
fn select_action(action: GalleryAction) -> SelectAction {
    match action {
        GalleryAction::Stack => SelectAction::Stack,
        GalleryAction::Preview => SelectAction::Preview,
        GalleryAction::Share => SelectAction::Share,
        GalleryAction::Duplicate => SelectAction::Duplicate,
        GalleryAction::Delete => SelectAction::Delete,
        GalleryAction::Select | GalleryAction::Import | GalleryAction::Photo | GalleryAction::More => {
            SelectAction::More
        }
    }
}

/// A title-row button's name, as More's list shows it.
fn action_label(action: GalleryAction) -> &'static str {
    match action {
        GalleryAction::Select => tr("Select"),
        GalleryAction::Import => tr("Import"),
        GalleryAction::Photo => tr("Photo"),
        GalleryAction::Stack => tr("Stack"),
        GalleryAction::Preview => tr("Preview"),
        GalleryAction::Share => tr("Share"),
        GalleryAction::Duplicate => tr("Duplicate"),
        GalleryAction::Delete => tr("Delete"),
        GalleryAction::More => tr("More"),
    }
}

/// Candidate whole rows intersecting the Gallery's existing clip rect.
/// Binary search the exact f32 row coordinates, not a divided estimate:
/// even very distant rows with a fractional pitch use the same rounded
/// arithmetic as Rect::from_min_size. Boundary rows are retained. One
/// conservative neighboring row on each side is cheap insurance; the
/// caller applies its original is_rect_visible predicate to each cell.
fn gallery_visible_range(len: usize, columns: usize, pitch: f32, top: f32, clip: Rect) -> std::ops::Range<usize> {
    if columns == 0
        || !pitch.is_finite()
        || pitch <= 0.0
        || !top.is_finite()
        || !clip.min.y.is_finite()
        || !clip.max.y.is_finite()
        || clip.min.y > clip.max.y
    {
        return 0..len;
    }
    let rows = len.div_ceil(columns);
    let row_y = |row: usize| top + row as f32 * pitch;
    let bound = |before: &dyn Fn(usize) -> bool| {
        let (mut lo, mut hi) = (0, rows);
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            if before(mid) {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        lo
    };
    let first = bound(&|row| row_y(row) + pitch < clip.min.y).saturating_sub(1);
    let last = bound(&|row| row_y(row) <= clip.max.y).saturating_add(1).min(rows);
    let start = first.saturating_mul(columns).min(len);
    let end = last.saturating_mul(columns).min(len).max(start);
    start..end
}

#[cfg(test)]
mod gallery_range_tests {
    use super::*;
    #[test]
    fn visible_gallery_rows_match_the_old_full_rect_walk_and_global_indices() {
        for len in [0, 1, 2, 3, 19, 125, 1025] {
            for columns in 1..=6 {
                for pitch in [13.75, 91.1, 249.0, 320.6] {
                    for top in [-10241.3, -319.5, 0.0, 19.2, 451.0] {
                        for clip in [
                            Rect::from_min_max(pos2(0., 0.), pos2(800., 830.)),
                            Rect::from_min_max(pos2(pitch + 1., 91.), pos2(pitch * 2. - 1., 392.)),
                            Rect::from_min_max(pos2(0., -1000.), pos2(1., -900.)),
                            Rect::from_min_max(pos2(0., top + pitch), pos2(999., top + pitch)),
                        ] {
                            let visible = |i: usize| {
                                let (row, column) = (i / columns, i % columns);
                                Rect::from_min_size(
                                    pos2(column as f32 * pitch, top + row as f32 * pitch),
                                    vec2(pitch, pitch),
                                )
                                .intersects(clip)
                            };
                            let old: Vec<_> = (0..len).filter(|&i| visible(i)).collect();
                            let candidate = gallery_visible_range(len, columns, pitch, top, clip);
                            let new: Vec<_> = candidate.filter(|&i| visible(i)).collect();
                            assert_eq!(new, old, "len {len} columns {columns} pitch {pitch} top {top}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn huge_gallery_far_scroll_walk_is_bounded_by_visible_rows_not_total_entries() {
        let clip = Rect::from_min_max(pos2(0., 0.), pos2(1600., 900.));
        let range = gallery_visible_range(300_001, 4, 400.25, -19_999_201., clip);
        assert!(range.start > 100_000 && range.end <= 300_001);
        assert!(range.len() <= 6 * 4, "only viewport rows and conservative neighbors: {range:?}");
        assert_eq!(gallery_visible_range(31, 0, 0., 0., clip), 0..31);
        assert_eq!(gallery_visible_range(31, 4, f32::NAN, 0., clip), 0..31);
    }
}

/// The title row's `name` placed at `at` by `align` as at its own size (36, bold): at that size
/// as it always was where it fits; else shrunk as `fit` says, about the same middle, on one line
/// cut short past the room it gets. Where it is.
fn title_text(ui: &Ui, at: Pos2, align: Align2, name: &str, ink: Color32, fit: &GalleryHeaderFit) -> Rect {
    let own = crate::look::layout_no_wrap(ui.painter(), name.to_owned(), Weight::Bold.font(36.0), ink).size();
    if fit.title_scale >= 1.0 && own.x <= fit.title_room + 0.5 {
        return text(ui.painter(), at, align, name, 36.0, Weight::Bold, ink);
    }
    let middle = match align.y() {
        egui::Align::Min => at.y + own.y / 2.0,
        egui::Align::Center => at.y,
        egui::Align::Max => at.y - own.y / 2.0,
    };
    let galley = one_line(ui, name, 36.0 * fit.title_scale, Weight::Bold, ink, fit.title_room.max(1.0));
    let rect = Align2::LEFT_CENTER.anchor_size(pos2(at.x, middle), galley.size());
    crate::look::draw_layout(ui.painter(), rect.min, galley, ink);
    rect
}

/// An artwork's width over its height as the gallery shows it (on its side, the other way).
fn shown_ratio(a: &GalleryArtwork) -> f32 {
    let upright = if a.width > 0 && a.height > 0 { a.width as f32 / a.height as f32 } else { 0.75 };
    if a.turns % 2 == 1 { 1.0 / upright } else { upright }
}

#[cfg(test)]
mod tests {
    /// Right-clicking an artwork offers back its earlier version saying how long ago it was kept,
    /// and that the version there now is kept in its place.
    #[test]
    fn the_earlier_version_is_offered_with_how_long_ago_it_was_kept() {
        let said = |ms| super::restore_said("Sketch", ms);
        assert_eq!(said(5_000).0, "Restore the earlier version of \u{201c}Sketch\u{201d}?");
        for (ms, ago) in [
            (5_000, "just now"),
            (61_000, "a minute ago"),
            (25 * 60_000, "25 minutes ago"),
            (70 * 60_000, "an hour ago"),
            (5 * 3_600_000, "5 hours ago"),
            (3 * 86_400_000, "3 days ago"),
        ] {
            let message = said(ms).1;
            assert!(message.starts_with(&format!("It was kept {ago},")), "{ms}: {message}");
            assert!(message.contains("restoring again brings it back"), "{message}");
        }
    }

    use egui::{Event, PointerButton, Pos2, RawInput, Rect, pos2, vec2};

    use super::*;

    /// The Clipboard row adds itself 1 under Screen Size, as tall (38): the list grows by 39 while
    /// the system's clipboard holds a picture, and by nothing else.
    #[test]
    fn the_clipboard_row_adds_its_height_to_the_new_canvas_list() {
        for (presets, kinds) in [(0, 0), (5, 0), (12, 2)] {
            let without = new_canvas_height(presets, kinds, false);
            let with = new_canvas_height(presets, kinds, true);
            assert!((with - without - 39.0).abs() < 1e-4, "{presets} presets, {kinds} kinds: {without} then {with}");
        }
    }

    /// The gallery's grid (and Share's formats once open) shown a frame at a time.
    struct Shown {
        ctx: egui::Context,
        look: Look,
        gallery: Gallery,
        time: f64,
        /// The window's size.
        size: egui::Vec2,
    }

    impl Shown {
        fn frame(&mut self, events: Vec<Event>) -> Option<Asked> {
            self.time += 1.0 / 60.0;
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
                time: Some(self.time),
                events,
                ..RawInput::default()
            };
            let Shown { ctx, look, gallery, .. } = self;
            let mut asked = None;
            let mut output = ctx.clone().run_ui(raw, |ui| {
                let screen = ui.ctx().content_rect();
                asked = gallery.grid(ui, Rect::from_min_max(pos2(0.0, HEADER), screen.max));
                if gallery.sharing.is_some() {
                    asked = gallery.formats(ui.ctx(), look, screen).or(asked.take());
                }
            });
            output.textures_delta.clear();
            asked
        }

        /// The gallery as the window shows it: deletes under way gone on with and what is asked or told
        /// over it too.
        fn whole(&mut self, events: Vec<Event>) {
            let _ = self.whole_asked(events);
        }

        fn whole_asked(&mut self, events: Vec<Event>) -> Option<Asked> {
            self.time += 1.0 / 60.0;
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
                time: Some(self.time),
                events,
                ..RawInput::default()
            };
            let colours = crate::colours::Colours::default();
            let Shown { ctx, look, gallery, .. } = self;
            let mut asked = None;
            let mut output = ctx.clone().run_ui(raw, |ui| {
                asked = gallery.show(ui.ctx(), look, &colours);
            });
            output.textures_delta.clear();
            asked
        }

        /// A frame of the whole page, its header too.
        fn page(&mut self, events: Vec<Event>) {
            self.time += 1.0 / 60.0;
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
                time: Some(self.time),
                events,
                ..RawInput::default()
            };
            let Shown { ctx, look, gallery, .. } = self;
            let mut output = ctx.clone().run_ui(raw, |ui| {
                gallery.page(ui.ctx(), look, Order::Background, 1.0, false);
            });
            output.textures_delta.clear();
        }

        /// Pages shown for `secs` with the pointer at `at` (held down or not).
        fn wait_at(&mut self, at: Pos2, secs: f64) {
            for _ in 0..(secs * 60.0).ceil() as usize {
                self.page(vec![Event::PointerMoved(at)]);
            }
        }

        fn button(at: Pos2, pressed: bool) -> Event {
            Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE }
        }

        fn click(&mut self, at: Pos2) {
            self.frame(vec![Event::PointerMoved(at), Shown::button(at, true)]);
            self.frame(vec![Shown::button(at, false)]);
        }

        /// A quick drag `by` from `from`.
        fn drag(&mut self, from: Pos2, by: egui::Vec2) {
            self.frame(vec![Event::PointerMoved(from), Shown::button(from, true)]);
            for k in 1..=6 {
                self.frame(vec![Event::PointerMoved(from + by * (k as f32 / 6.0))]);
            }
            self.frame(vec![Shown::button(from + by, false)]);
        }

        fn settle(&mut self) {
            for _ in 0..40 {
                self.frame(Vec::new());
            }
        }
    }

    fn key_tap(key: egui::Key, modifiers: egui::Modifiers) -> Vec<Event> {
        [true, false]
            .into_iter()
            .map(|pressed| Event::Key { key, physical_key: Some(key), pressed, repeat: false, modifiers })
            .collect()
    }

    #[test]
    fn native_gallery_cell_focus_follows_same_artwork_not_recycled_position_or_revision() {
        struct Scratch(std::path::PathBuf);
        impl Drop for Scratch {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let root = Scratch(std::env::temp_dir().join(format!("menrva-gallery-keyboard-{}", std::process::id())));
        let _ = std::fs::remove_dir_all(&root.0);
        let store = ArtworkStore::open(root.0.to_string_lossy().into_owned());
        let artwork = || {
            let dir = store.new_folder(None);
            std::fs::write(
                std::path::Path::new(&dir).join("artwork.json"),
                r#"{"name":"Same name","document":{"width":64,"height":32}}"#,
            )
            .unwrap();
            dir
        };
        let (a, b, c) = (artwork(), artwork(), artwork());
        for (i, dir) in [&a, &b, &c].into_iter().enumerate() {
            store.move_entry(dir.clone(), i as i64, None);
        }
        let mut shown = Shown {
            ctx: egui::Context::default(),
            look: Look::default(),
            gallery: Gallery::with_store(store.clone()),
            time: 0.0,
            size: vec2(1200.0, 900.0),
        };
        assert!(shown.frame(Vec::new()).is_none());
        let b_id = shown.gallery.cell_widget_ids[&b];
        assert_ne!(b_id, shown.gallery.cell_widget_ids[&c]);
        let b_entry = shown.gallery.entries.iter().find(|e| entry_dir(e) == b.as_str()).unwrap();
        assert_ne!(
            gallery_cell_id(Id::new("test"), "root A", b_entry),
            gallery_cell_id(Id::new("test"), "root B", b_entry)
        );
        shown.ctx.memory_mut(|m| m.request_focus(b_id));
        let enter = || key_tap(egui::Key::Enter, egui::Modifiers::NONE);
        assert!(matches!(shown.frame(enter()), Some(Asked::Open(path)) if path == b));

        // A current result reordered B; the owner follows B, not its old row index.
        store.move_entry(b.clone(), 0, None);
        shown.gallery.refresh();
        assert_eq!(entry_dir(&shown.gallery.entries[0]), b);
        assert!(matches!(shown.frame(enter()), Some(Asked::Open(path)) if path == b));
        assert_eq!(shown.gallery.cell_widget_ids[&b], b_id);

        store.move_entry(b.clone(), 1, None);
        shown.gallery.refresh();
        assert_eq!(entry_dir(&shown.gallery.entries[1]), b);
        assert!(matches!(shown.frame(enter()), Some(Asked::Open(path)) if path == b));

        // Alt+Enter is the existing fullscreen chord on non-Mac platforms, never a
        // second invitation to open the currently focused artwork.
        if !cfg!(target_os = "macos") {
            let alt = egui::Modifiers { alt: true, ..egui::Modifiers::NONE };
            assert!(shown.frame(key_tap(egui::Key::Enter, alt)).is_none());
            assert!(matches!(shown.frame(enter()), Some(Asked::Open(path)) if path == b));
        }

        // B vanishes while focused; same-named C immediately recycles its slot.
        // This first frame is the important one: egui still has B's previous focus.
        std::fs::remove_dir_all(&b).unwrap();
        shown.gallery.refresh();
        assert_eq!(entry_dir(&shown.gallery.entries[1]), c);
        assert!(shown.frame(enter()).is_none(), "B's focus must never activate C");
        assert!(!shown.gallery.cell_widget_ids.contains_key(&b));
        assert_ne!(shown.gallery.cell_widget_ids[&c], b_id);

        // The visible replacement can be explicitly focused and opened.
        let c_id = shown.gallery.cell_widget_ids[&c];
        shown.ctx.memory_mut(|m| m.request_focus(c_id));
        assert!(matches!(shown.frame(enter()), Some(Asked::Open(path)) if path == c));

        // A new revision of the very same C source cannot retain a stale action.
        let mut revision = shown.gallery.entries.as_ref().clone();
        let artwork = revision
            .iter_mut()
            .find_map(|entry| match entry {
                GalleryEntry::Artwork { artwork } if artwork.dir == c => Some(artwork),
                _ => None,
            })
            .expect("expected artwork");
        artwork.modified_ms += 1;
        shown.gallery.publish_entries(revision);
        assert!(shown.frame(enter()).is_none());
        let refreshed = shown.gallery.cell_widget_ids[&c];
        assert_ne!(refreshed, c_id);
        shown.ctx.memory_mut(|m| m.request_focus(refreshed));
        assert!(matches!(shown.frame(enter()), Some(Asked::Open(path)) if path == c));

        // Existing Escape handling is a separate native overlay action; it does not
        // dispatch Open or mutate the source listing.
        shown.gallery.about = true;
        assert!(shown.whole_asked(key_tap(egui::Key::Escape, egui::Modifiers::NONE)).is_none());
        assert!(!shown.gallery.about);
        assert!(shown.whole_asked(key_tap(egui::Key::Escape, egui::Modifiers::NONE)).is_none());
        assert_eq!(shown.gallery.entries.len(), 2);
    }

    /// A gallery of its own holding a stack, "Pair", of two artworks; the stack's folder.
    fn with_a_stack(name: &str) -> (Shown, String, std::path::PathBuf) {
        let root = std::env::temp_dir().join(format!("procraft-desk-gallery-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let store = ArtworkStore::open(root.to_string_lossy().into_owned());
        let artwork = |name: &str| {
            let dir = store.new_folder(None);
            let json = format!(r#"{{"name":"{name}","document":{{"width":64,"height":32}}}}"#);
            std::fs::write(std::path::Path::new(&dir).join("artwork.json"), json).unwrap();
            dir
        };
        let (a, b) = (artwork("A"), artwork("B"));
        // in a known order (made in the same moment, they may share a time)
        store.move_entry(a.clone(), 0, None);
        store.move_entry(b.clone(), 1, None);
        let stack = store.stack(vec![a, b]);
        store.rename_stack(stack.clone(), "Pair".into());
        let mut shown = Shown {
            ctx: egui::Context::default(),
            look: Look::default(),
            gallery: Gallery::with_store(store),
            time: 0.0,
            size: vec2(1200.0, 900.0),
        };
        shown.gallery.locks = root.join("open");
        (shown, stack, root)
    }

    #[test]
    fn a_stack_swiped_left_shares_all_its_artworks_named_after_it() {
        let (mut shown, stack, root) = with_a_stack("share");
        shown.frame(Vec::new());
        let cell = shown.gallery.drawn_cells.iter().find(|(e, _)| entry_dir(e) == stack).map(|(_, c)| *c).unwrap();
        // dragged left: its actions open
        shown.drag(cell.center(), vec2(-120.0, 0.0));
        assert_eq!(shown.gallery.swiped.as_deref(), Some(stack.as_str()));
        shown.settle();
        // Share, the first pill across the thumbnail's middle
        let frame = Gallery::thumb_box(cell);
        let left = cell.center().x - (SWIPE_PILL.0 * 3.0 + 6.0) / 2.0;
        shown.click(pos2(left + SWIPE_PILL.0 / 2.0, frame.center().y));
        let (list, from, group) = shown.gallery.sharing.clone().expect("Share's formats open");
        let names: Vec<&str> = list.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, ["A", "B"]);
        assert!(from.is_some());
        assert_eq!(group, "Pair");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_stack_swiped_left_is_deleted_whole_after_asking() {
        let (mut shown, stack, root) = with_a_stack("delete");
        shown.frame(Vec::new());
        let cell = shown.gallery.drawn_cells.iter().find(|(e, _)| entry_dir(e) == stack).map(|(_, c)| *c).unwrap();
        shown.drag(cell.center(), vec2(-120.0, 0.0));
        shown.settle();
        let frame = Gallery::thumb_box(cell);
        let left = cell.center().x - (SWIPE_PILL.0 * 3.0 + 6.0) / 2.0;
        // Delete, the third
        shown.click(pos2(left + (SWIPE_PILL.0 + 3.0) * 2.0 + SWIPE_PILL.0 / 2.0, frame.center().y));
        assert_eq!(shown.gallery.deleting.as_deref(), Some(stack.as_str()));
        assert!(shown.gallery.alert.is_open());
        // it says what goes with it, and where: the system's trash (see `trash.rs`)
        let asked = shown.gallery.alert.asking().expect("Delete asks");
        assert_eq!(asked.title, "Delete \u{201c}Pair\u{201d}?");
        assert_eq!(asked.message, format!("Its 2 artworks go with it. {}", crate::trash::DELETED_GO));
        assert!(std::path::Path::new(&stack).exists(), "nothing goes before the answer");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// An artwork another ProCraft has open is neither deleted nor put into a stack, by itself or with
    /// the stack it is in, and that is said; let go of there, it goes.
    #[test]
    fn an_artwork_open_in_another_procraft_is_not_deleted() {
        let (mut shown, stack, root) = with_a_stack("held");
        shown.gallery.locks = std::path::Path::new(&root).join("open");
        let inside =
            shown.gallery.store.list(Some(stack.clone())).first().map(|e| entry_dir(e).to_owned()).expect("an artwork");
        let mut other = crate::held_artwork::Held::default();
        assert!(other.take(&inside, &shown.gallery.locks));
        shown.gallery.delete(vec![stack.clone()]);
        assert!(!shown.gallery.deletes.under_way() && std::path::Path::new(&inside).exists());
        assert!(shown.gallery.elsewhere_alert.is_open(), "nothing is said");
        other.keep_only(&[]);
        assert_eq!(shown.gallery.not_open_elsewhere(vec![stack.clone()], "").len(), 1);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// An artwork open in another ProCraft stays where it is, which that one saves into: neither one let
    /// go onto it nor Select's Stack puts it into a stack. Let go of there, both do.
    #[test]
    fn an_artwork_open_in_another_procraft_is_put_in_no_stack() {
        let (mut shown, _stack, root) = with_a_stack("onto");
        shown.gallery.locks = std::path::Path::new(&root).join("open");
        let store = Arc::clone(&shown.gallery.store);
        let more = |name: &str| {
            let dir = store.new_folder(None);
            let json = format!(r#"{{"name":"{name}","document":{{"width":64,"height":32}}}}"#);
            std::fs::write(std::path::Path::new(&dir).join("artwork.json"), json).unwrap();
            dir
        };
        let (c, d, e) = (more("C"), more("D"), more("E"));
        shown.gallery.refresh();
        let there = |dir: &str| std::path::Path::new(dir).join("artwork.json").exists();
        let mut other = crate::held_artwork::Held::default();
        assert!(other.take(&c, &shown.gallery.locks));
        shown.page(Vec::new());
        shown.page(Vec::new());
        let d_onto_c = |shown: &mut Shown| {
            let cell = |shown: &Shown, dir: &str| {
                let cells = &shown.gallery.drawn_cells;
                Gallery::thumb_box(cells.iter().find(|(e, _)| entry_dir(e) == dir).expect("shown").1).center()
            };
            let (from, onto) = (cell(shown, &d), cell(shown, &c));
            shown.page(vec![Event::PointerMoved(from), Shown::button(from, true)]);
            shown.wait_at(from, HOLD_S + 0.1);
            assert!(shown.gallery.lifted.is_some());
            shown.wait_at(onto, 0.1);
            shown.page(vec![Shown::button(onto, false)]);
        };
        let pick = |shown: &mut Shown| {
            shown.gallery.selecting = true;
            shown.gallery.picked = vec![c.clone(), e.clone()];
            shown.gallery.act(SelectAction::Stack);
        };
        d_onto_c(&mut shown);
        assert!(there(&c) && there(&d), "stacked under the other window");
        assert!(shown.gallery.elsewhere_alert.is_open(), "nothing is said");
        shown.gallery.elsewhere_alert = crate::alert::Alert::default();
        pick(&mut shown);
        assert!(there(&c) && there(&e), "a stack made of the rest");
        assert!(shown.gallery.elsewhere_alert.is_open(), "nothing is said");
        shown.gallery.elsewhere_alert = crate::alert::Alert::default();
        shown.gallery.end_selecting();
        other.keep_only(&[]);
        shown.page(Vec::new());
        d_onto_c(&mut shown);
        assert!(!there(&c) && !there(&d), "not stacked, though no longer open");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Of two deleted together one is open in another ProCraft and the trash refuses the other: OK to
    /// the first being told erases neither. The other is asked about by name, and only that answer
    /// erases it, and it alone; one refused while the question is up waits for its own.
    #[test]
    fn ok_to_an_artwork_open_elsewhere_never_erases_the_one_deleted_with_it() {
        let (mut shown, stack, root) = with_a_stack("ok");
        shown.gallery.locks = std::path::Path::new(&root).join("open");
        let store = Arc::clone(&shown.gallery.store);
        let more = |name: &str| {
            let dir = store.new_folder(None);
            let json = format!(r#"{{"name":"{name}","document":{{"width":64,"height":32}}}}"#);
            std::fs::write(std::path::Path::new(&dir).join("artwork.json"), json).unwrap();
            dir
        };
        let (c, d) = (more("C"), more("D"));
        shown.gallery.refresh();
        let there = |dir: &str| std::path::Path::new(dir).join("artwork.json").exists();
        let mut other = crate::held_artwork::Held::default();
        assert!(other.take(&c, &shown.gallery.locks));
        shown.gallery.deletes =
            crate::trash::Deletes::new(Box::new(|_| Err(crate::trash::Refused::CantTake("a test".into()))));
        shown.gallery.delete(vec![c.clone(), d.clone()]);
        let until = Instant::now() + Duration::from_secs(60);
        while shown.gallery.deletes.under_way() {
            assert!(Instant::now() < until, "never refused");
            std::thread::sleep(Duration::from_millis(20));
            shown.whole(Vec::new());
        }
        // OK clicked, wherever under the middle it is
        assert!(shown.gallery.elsewhere_alert.is_open(), "nothing is said");
        let middle = shown.size / 2.0;
        for y in 0..40 {
            let at = pos2(middle.x, middle.y + y as f32 * 6.0);
            if shown.gallery.elsewhere_alert.is_open() {
                shown.whole(vec![Event::PointerMoved(at), Shown::button(at, true)]);
                shown.whole(vec![Shown::button(at, false)]);
            }
        }
        assert!(!shown.gallery.elsewhere_alert.is_open(), "OK wasn't found");
        assert!(there(&c) && there(&d), "OK erased one");
        // asked about by name
        shown.whole(Vec::new());
        let asked = shown.gallery.refused_alert.asking().expect("asked about").message.clone();
        assert!(asked.starts_with("\u{201c}D\u{201d} couldn't"), "{asked}");
        assert!(there(&d));
        // (another refused with the question up)
        shown.gallery.refused.push(crate::trash::Doomed::capture(
            std::path::Path::new(&store.root()),
            stack.clone(),
            "Pair".into(),
            true,
        ));
        shown.gallery.refused_answered(crate::alert::Answer::Action);
        assert!(!there(&d) && there(&c) && std::path::Path::new(&stack).exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn actual_gallery_confirmation_and_deferred_trash_keep_replacements_and_new_openers() {
        let (mut shown, _, root) = with_a_stack("delete-retry-identity");
        let dir = shown.gallery.store.new_folder(None);
        let file = std::path::Path::new(&dir).join("artwork.json");
        std::fs::write(&file, r#"{"name":"C","document":{"width":64,"height":32}}"#).unwrap();
        shown.gallery.refresh();
        let calls = std::rc::Rc::new(std::cell::Cell::new(0usize));
        let called = calls.clone();
        shown.gallery.deletes = crate::trash::Deletes::new(Box::new(move |_| {
            called.set(called.get() + 1);
            Err(crate::trash::Refused::CantTake("test".into()))
        }));

        // Actual Gallery continuation, deterministic time, no OS Trash operation.
        shown.gallery.delete(vec![dir.clone()]);
        assert_eq!(calls.get(), 1);
        let mut other = crate::held_artwork::Held::default();
        assert!(other.take(&dir, &shown.gallery.locks));
        shown.gallery.deleted_at(&shown.ctx.clone(), Instant::now() + Duration::from_secs(21));
        assert_eq!(calls.get(), 1);
        assert!(!shown.gallery.deletes.under_way());
        assert!(shown.gallery.elsewhere_alert.is_open());
        assert!(shown.gallery.refused.is_empty() && shown.gallery.asked_for_good.is_empty());
        assert!(file.is_file());
        other.keep_only(&[]);
        shown.gallery.elsewhere_alert = crate::alert::Alert::default();

        // The actual Select Delete question freezes its current receipt. Replacement BEFORE
        // answering cannot be substituted by re-reading the selected pathname at the answer.
        shown.gallery.selecting = true;
        shown.gallery.picked = vec![dir.clone()];
        shown.gallery.act(SelectAction::Delete);
        assert!(shown.gallery.alert.is_open() && shown.gallery.delete_offer.len() == 1);
        let kept = root.join("outside-original");
        std::fs::rename(&dir, &kept).unwrap();
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&file, r#"{"name":"Replacement","document":{"width":64,"height":32}}"#).unwrap();
        shown.gallery.alert = crate::alert::Alert::default();
        // Same exact continuation as the alert's Action branch; not a fresh capture.
        let offer = std::mem::take(&mut shown.gallery.delete_offer);
        shown.gallery.delete_doomed(offer);
        assert_eq!(calls.get(), 1);
        assert!(shown.gallery.elsewhere_alert.is_open() && shown.gallery.refused.is_empty());
        assert!(std::fs::read_to_string(&file).unwrap().contains("Replacement"));
        assert!(std::fs::read_to_string(kept.join("artwork.json")).unwrap().contains("C"));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Deletes go to the system's trash (see `trash.rs`), so Select's Delete says that, not that it
    /// can't be undone as a tablet's does: for an artwork, and for an artwork with a stack.
    #[test]
    fn delete_says_deleted_artworks_go_to_the_system_s_trash() {
        let (mut shown, stack, root) = with_a_stack("told");
        let store = Arc::clone(&shown.gallery.store);
        let c = store.new_folder(None);
        std::fs::write(
            std::path::Path::new(&c).join("artwork.json"),
            r#"{"name":"C","document":{"width":64,"height":32}}"#,
        )
        .unwrap();
        shown.gallery.refresh();
        shown.gallery.selecting = true;
        shown.frame(Vec::new());
        let asked = |shown: &mut Shown, picked: &[&String]| {
            shown.gallery.picked = picked.iter().map(|d| (*d).clone()).collect();
            shown.gallery.act(SelectAction::Delete);
            let asked = shown.gallery.alert.asking().expect("Delete asks").clone();
            shown.gallery.alert = crate::alert::Alert::default();
            (asked.title, asked.message)
        };
        let words = crate::trash::DELETED_GO;
        assert_eq!(asked(&mut shown, &[&c]), ("Delete 1 artwork?".to_owned(), words.to_owned()));
        assert_eq!(
            asked(&mut shown, &[&stack, &c]),
            ("Delete 2 items?".to_owned(), format!("The stacks' artworks go with them, 3 artworks in all. {words}"))
        );
        assert!(!words.contains("undone"));
        #[cfg(windows)]
        assert!(words.contains("Recycle Bin"), "{words}");
        #[cfg(target_os = "macos")]
        assert!(words.contains("the Trash"), "{words}");
        assert!(std::path::Path::new(&c).exists(), "nothing goes before the answer");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// What the trash doesn't take stays, and once it was tried for a moment the app's own alert asks
    /// about all of it: Cancel (or a tap beside, or Escape) keeps it, Delete erases it for good.
    #[test]
    fn what_the_trash_does_not_take_is_kept_until_deleting_it_for_good_is_chosen() {
        use crate::alert::Answer;
        let (mut shown, stack, root) = with_a_stack("refused");
        let store = Arc::clone(&shown.gallery.store);
        let c = store.new_folder(None);
        let json = r#"{"name":"C","document":{"width":64,"height":32}}"#;
        std::fs::write(std::path::Path::new(&c).join("artwork.json"), json).unwrap();
        shown.gallery.refresh();
        let there = |dir: &str| std::path::Path::new(dir).join("artwork.json").exists();
        shown.gallery.deletes =
            crate::trash::Deletes::new(Box::new(|_| Err(crate::trash::Refused::CantTake("a test".into()))));
        let deleted = |shown: &mut Shown, dirs: &[&String]| {
            let ctx = shown.ctx.clone();
            shown.gallery.delete(dirs.iter().map(|d| (*d).clone()).collect());
            let until = Instant::now() + Duration::from_secs(60);
            while !shown.gallery.refused_alert.is_open() {
                assert!(Instant::now() < until, "never asked");
                std::thread::sleep(Duration::from_millis(20));
                shown.gallery.deleted(&ctx);
            }
            assert!(!shown.gallery.deletes.under_way());
            let asked = shown.gallery.refused_alert.asking().expect("asked about").message.clone();
            // as answering closes it
            shown.gallery.refused_alert = crate::alert::Alert::default();
            asked
        };
        let asked = deleted(&mut shown, &[&stack, &c]);
        assert!(asked.starts_with("2 items couldn't"), "{asked}");
        assert!(there(&c) && std::path::Path::new(&stack).exists(), "nothing goes before the answer");
        shown.gallery.refused_answered(Answer::Cancel);
        shown.gallery.deleted(&shown.ctx.clone());
        assert!(!shown.gallery.refused_alert.is_open(), "kept, and not asked again");
        assert!(there(&c) && shown.gallery.entries.len() == 2);
        // chosen: gone for good, only that one
        let asked = deleted(&mut shown, &[&c]);
        assert!(asked.starts_with("\u{201c}C\u{201d} couldn't"), "{asked}");
        shown.gallery.refused_answered(Answer::Action);
        assert!(!there(&c) && std::path::Path::new(&stack).exists());
        assert_eq!(shown.gallery.entries.len(), 1);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn selecting_picks_a_stack_with_artworks_and_stacks_them_all_in_it() {
        let (mut shown, stack, root) = with_a_stack("pick");
        // a loose artwork after the stack
        let store = Arc::clone(&shown.gallery.store);
        let c = store.new_folder(None);
        std::fs::write(
            std::path::Path::new(&c).join("artwork.json"),
            r#"{"name":"C","document":{"width":64,"height":32}}"#,
        )
        .unwrap();
        store.move_entry(c.clone(), 1, None);
        shown.gallery.refresh();
        shown.gallery.selecting = true;
        shown.frame(Vec::new());
        let cell_of = |shown: &Shown, dir: &str| {
            shown.gallery.drawn_cells.iter().find(|(e, _)| entry_dir(e) == dir).map(|(_, c)| *c).unwrap()
        };
        // a tap on the stack picks it, as a tap on an artwork does
        shown.click(cell_of(&shown, &stack).center());
        shown.click(cell_of(&shown, &c).center());
        assert_eq!(shown.gallery.picked, [stack.clone(), c.clone()]);
        assert!(shown.gallery.can(SelectAction::Stack));
        assert!(shown.gallery.can(SelectAction::Delete));
        // Preview and Share take the stack's artworks with the loose one
        let names: Vec<String> = shown.gallery.pick().artworks.into_iter().map(|a| a.name).collect();
        assert_eq!(names, ["A", "B", "C"]);
        // Stack: the stack takes the artwork in, keeping its name
        shown.gallery.act(SelectAction::Stack);
        let shown_now: Vec<String> = store
            .list(None)
            .iter()
            .map(|e| match e {
                GalleryEntry::Artwork { artwork } => artwork.name.clone(),
                GalleryEntry::Stack { name, artworks, .. } => format!("{name}{}", artworks.len()),
            })
            .collect();
        assert_eq!(shown_now, ["Pair3"]);
        assert!(!shown.gallery.selecting);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn an_artwork_rested_on_the_way_back_is_carried_out_of_its_stack_into_the_gallery() {
        let (mut shown, stack, root) = with_a_stack("out");
        // a third artwork, loose in the gallery after the stack
        let store = Arc::clone(&shown.gallery.store);
        let c = store.new_folder(None);
        std::fs::write(
            std::path::Path::new(&c).join("artwork.json"),
            r#"{"name":"C","document":{"width":64,"height":32}}"#,
        )
        .unwrap();
        store.move_entry(c.clone(), 1, None);
        shown.gallery.refresh();
        // into the stack
        shown.gallery.stack = Some((stack.clone(), "Pair".into()));
        shown.gallery.refresh();
        // a new area shows from its second frame
        shown.page(Vec::new());
        shown.page(Vec::new());
        let (b, cell) = shown
            .gallery
            .drawn_cells
            .iter()
            .find_map(|(e, c)| match e {
                GalleryEntry::Artwork { artwork } if artwork.name == "B" => Some((artwork.dir.clone(), *c)),
                _ => None,
            })
            .unwrap();
        // held still, it lifts
        let at = cell.center();
        shown.page(vec![Event::PointerMoved(at), Shown::button(at, true)]);
        shown.wait_at(at, HOLD_S + 0.1);
        assert_eq!(shown.gallery.lifted.as_ref().map(|l| l.0.as_str()), Some(b.as_str()));
        // onto the way back (the stack's title): lit, and still in the stack until it has rested
        let way_back = pos2(120.0, 32.0);
        shown.wait_at(way_back, 0.3);
        assert!(shown.gallery.stack.is_some());
        assert_eq!(shown.gallery.rest.resting_on(), Some(""));
        // rested long enough: the gallery, the artwork still held
        shown.wait_at(way_back, 0.4);
        assert!(shown.gallery.stack.is_none(), "the gallery opens");
        assert!(shown.gallery.lifted.is_some(), "the drag goes on");
        // let go after C (the gallery's last cell, on its right half): out of the stack, there
        shown.wait_at(way_back, 0.5);
        let last = shown
            .gallery
            .drawn_cells
            .iter()
            .find_map(|(e, c)| matches!(e, GalleryEntry::Artwork { artwork } if artwork.name == "C").then_some(*c))
            .unwrap();
        let drop = pos2(last.right() - 10.0, last.bottom() - 10.0);
        shown.wait_at(drop, 0.2);
        shown.page(vec![Shown::button(drop, false)]);
        let names: Vec<String> = store
            .list(None)
            .iter()
            .map(|e| match e {
                GalleryEntry::Artwork { artwork } => artwork.name.clone(),
                GalleryEntry::Stack { name, artworks, .. } => format!("{name}{}", artworks.len()),
            })
            .collect();
        assert_eq!(names, ["Pair1", "C", "B"]);
        assert!(!std::path::Path::new(&b).exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn an_artwork_let_go_on_the_way_back_goes_to_the_front_of_the_gallery() {
        let (mut shown, stack, root) = with_a_stack("back");
        shown.gallery.stack = Some((stack.clone(), "Pair".into()));
        shown.gallery.refresh();
        // a new area shows from its second frame
        shown.page(Vec::new());
        shown.page(Vec::new());
        let cell = shown.gallery.drawn_cells.last().map(|(_, c)| *c).unwrap();
        let at = cell.center();
        shown.page(vec![Event::PointerMoved(at), Shown::button(at, true)]);
        shown.wait_at(at, HOLD_S + 0.1);
        assert!(shown.gallery.lifted.is_some());
        // let go at once on the way back
        let way_back = pos2(120.0, 32.0);
        shown.wait_at(way_back, 0.1);
        shown.page(vec![Shown::button(way_back, false)]);
        let store = Arc::clone(&shown.gallery.store);
        let first = store.list(None).into_iter().next();
        assert!(matches!(first, Some(GalleryEntry::Artwork { artwork }) if artwork.name == "B"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_narrow_window_puts_the_buttons_under_more_beside_a_whole_title() {
        let (mut shown, _stack, root) = with_a_stack("narrow");
        // as wide as a phone upright
        shown.size = vec2(400.0, 800.0);
        shown.page(Vec::new());
        shown.page(Vec::new());
        let fit = shown.gallery.header_fit.clone().unwrap();
        assert_eq!(fit.buttons.iter().map(|b| b.action).collect::<Vec<_>>(), [GalleryAction::More]);
        assert_eq!(fit.more, [GalleryAction::Select, GalleryAction::Import, GalleryAction::Photo]);
        assert_eq!(fit.title_scale, 1.0, "the name fits whole beside More and +");
        // More opens its list, inside the window
        let more = shown.gallery.more_button;
        assert!(more.left() > 0.0 && more.right() < 400.0 - 20.0 - 44.0);
        shown.page(vec![Event::PointerMoved(more.center()), Shown::button(more.center(), true)]);
        shown.page(vec![Shown::button(more.center(), false)]);
        assert!(shown.gallery.more_open);
        // as wide as a tablet: Select, Import and Photo, as always
        shown.gallery.more_open = false;
        shown.size = vec2(1200.0, 900.0);
        shown.page(Vec::new());
        let fit = shown.gallery.header_fit.clone().unwrap();
        assert_eq!(fit.buttons.len(), 3);
        assert!(fit.more.is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn actual_desktop_earlier_copy_right_click_separate_worker_confirmation_and_source_unchanged() {
        let root = std::env::temp_dir().join(format!("procraft-desk-earlier-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let store = ArtworkStore::open(root.to_string_lossy().into_owned());
        let dir = store.new_folder(None);
        {
            let s = menrva_core::CanvasSession::new(32, 32);
            assert!(s.prepare_offscreen(), "actual native GPU required");
            assert!(s.set_name("Earlier sketch".into()));
            s.save(dir.clone()).unwrap();
        }
        let path = std::path::Path::new(&dir);
        let old = std::fs::read(path.join("artwork.json")).unwrap();
        {
            let s = menrva_core::CanvasSession::open(dir.clone()).unwrap();
            assert!(s.prepare_offscreen());
            assert!(s.set_name("Current sketch".into()));
            s.save(dir.clone()).unwrap();
        }
        let current = std::fs::read(path.join("artwork.json")).unwrap();
        assert_ne!(current, old);
        assert_eq!(std::fs::read(path.join("previous/artwork.json")).unwrap(), old);
        let mut shown = Shown {
            ctx: egui::Context::default(),
            look: Look::default(),
            gallery: Gallery::with_store(store),
            time: 0.,
            size: vec2(1200., 900.),
        };
        shown.frame(Vec::new());
        let cell = shown.gallery.drawn_cells.iter().find(|(e, _)| entry_dir(e) == dir).unwrap().1;
        let at = Gallery::thumb_box(cell).center();
        let secondary = |pressed| Event::PointerButton {
            pos: at,
            button: PointerButton::Secondary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        shown.frame(vec![Event::PointerMoved(at), secondary(true)]);
        shown.frame(vec![secondary(false)]);
        assert_eq!(shown.gallery.restoring.as_deref(), Some(dir.as_str()));
        let asking = shown.gallery.restore_alert.asking().unwrap();
        assert_eq!(asking.action, "Restore");
        assert_eq!(asking.extra.as_deref(), Some("Earlier copy"));
        // Dispatch the actual modal answer protocol (right-click above is raw native egui input).
        // No copy exists yet, and an independent second confirmation is necessary.
        let answer = |shown: &mut Shown, answer| {
            shown.gallery.restore_alert = crate::alert::Alert::default();
            shown.gallery.restore_answered(answer);
        };
        let wait = |shown: &mut Shown| {
            let until = Instant::now() + Duration::from_secs(90);
            while shown.gallery.earlier_copy_job.is_some() {
                assert!(Instant::now() < until, "actual earlier-copy native worker");
                shown.frame(Vec::new());
                shown.gallery.earlier_copy_poll(&shown.ctx.clone());
                std::thread::sleep(Duration::from_millis(10));
            }
        };
        answer(&mut shown, crate::alert::Answer::Extra);
        wait(&mut shown);
        assert_eq!(shown.gallery.store.list(None).len(), 1);
        assert!(shown.gallery.earlier_copy_offer.is_some());
        assert_eq!(shown.gallery.restore_alert.asking().unwrap().action, "Make copy");
        answer(&mut shown, crate::alert::Answer::Cancel);
        assert!(shown.gallery.earlier_copy_offer.is_none());
        assert_eq!(shown.gallery.store.list(None).len(), 1);
        // Re-open the same actual right-click owner and confirm exact offer.
        shown.frame(vec![Event::PointerMoved(at), secondary(true)]);
        shown.frame(vec![secondary(false)]);
        answer(&mut shown, crate::alert::Answer::Extra);
        wait(&mut shown);
        assert!(shown.gallery.earlier_copy_offer.is_some());
        answer(&mut shown, crate::alert::Answer::Action);
        wait(&mut shown);
        let entries = shown.gallery.store.list(None);
        assert_eq!(entries.len(), 2);
        let copy = entries
            .iter()
            .find_map(|e| match e {
                GalleryEntry::Artwork { artwork } if artwork.dir != dir => Some(artwork),
                _ => None,
            })
            .unwrap();
        assert_eq!(std::fs::read(std::path::Path::new(&copy.dir).join("artwork.json")).unwrap(), old);
        assert_eq!(std::fs::read(path.join("artwork.json")).unwrap(), current);
        assert_eq!(std::fs::read(path.join("previous/artwork.json")).unwrap(), old);
        let destination = copy.dir.clone();
        // 0060 compatibility: a successful root copy appears immediately
        // beside the source when Gallery hasn't navigated elsewhere.
        assert_eq!(
            shown.gallery.entries.iter().position(|e| entry_dir(e) == destination),
            shown.gallery.entries.iter().position(|e| entry_dir(e) == dir).map(|i| i + 1)
        );
        assert_eq!(shown.gallery.entry_stamps.get(&destination), Some(&copy.modified_ms));
        assert_eq!(shown.gallery.earlier_copy_destination.as_deref(), Some(destination.as_str()));
        let asking = shown.gallery.restore_alert.asking().unwrap();
        assert_eq!(asking.action, "Show copy");
        assert_eq!(asking.first.as_deref(), Some("Done"));
        assert!(shown.gallery.earlier_copy_mark.is_none());
        answer(&mut shown, crate::alert::Answer::Action);
        assert!(shown.gallery.earlier_copy_destination.is_none());
        assert!(shown.frame(Vec::new()).is_none(), "reveal must not open or rename");
        let cell = shown.gallery.drawn_cells.iter().find(|(e, _)| entry_dir(e) == destination).unwrap().1;
        assert_eq!(shown.gallery.artwork_at(Gallery::thumb_box(cell).center()), Some(destination.clone()));
        assert_eq!(shown.gallery.earlier_copy_mark.as_ref().map(|(dir, _)| dir), Some(&destination));
        assert!(shown.gallery.renaming.is_none());
        assert!(shown.gallery.earlier_copy_scroll.is_none());
        drop(shown);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn gallery_earlier_copy_exact_show_defers_selection_preserves_navigation_and_refuses_stale() {
        use crate::alert::{Alert, Answer};
        use std::path::Path;
        let (mut shown, stack_a, root) = with_a_stack("earlier-reveal");
        let store = Arc::clone(&shown.gallery.store);
        let artwork = |folder: Option<String>| {
            let dir = store.new_folder(folder);
            // All artwork tiles below have exactly the same title/size and
            // absent thumbnail (identical placeholder). No name-based matching.
            std::fs::write(
                Path::new(&dir).join("artwork.json"),
                r#"{"name":"Same","document":{"width":64,"height":32}}"#,
            )
            .unwrap();
            dir
        };
        let b1 = artwork(None);
        let b2 = artwork(None);
        let stack_b = store.stack(vec![b1, b2]);
        store.rename_stack(stack_a.clone(), "Same stack".into());
        store.rename_stack(stack_b.clone(), "Same stack".into());
        for _ in 0..28 {
            artwork(Some(stack_a.clone()));
        }
        for _ in 0..24 {
            artwork(Some(stack_b.clone()));
        }
        let destination = artwork(Some(stack_a.clone()));
        let decoy = artwork(Some(stack_a.clone()));
        store.move_entry(destination.clone(), 999, None);
        store.move_entry(decoy.clone(), 0, None);
        let root_copy = artwork(None);
        for _ in 0..20 {
            artwork(None);
        }
        store.move_entry(root_copy.clone(), 999, None);
        shown.size = vec2(500., 420.);
        // Completion from A while B is open must not refresh or navigate B.
        shown.gallery.stack = Some((stack_b.clone(), "Same stack".into()));
        shown.gallery.refresh();
        assert!(shown.frame(Vec::new()).is_none());
        let wheel = |y| Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: vec2(0.0, y),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
            modifiers: egui::Modifiers::NONE,
        };
        shown.frame(vec![Event::PointerMoved(pos2(250., 180.))]);
        shown.frame(vec![wheel(-700.)]);
        for _ in 0..60 {
            assert!(shown.frame(Vec::new()).is_none());
        }
        let before = Arc::clone(&shown.gallery.entries);
        assert!(
            !shown.gallery.drawn_cells.iter().any(|(e, _)| entry_dir(e) == entry_dir(&before[0])),
            "B must actually be scrolled before completion"
        );
        let cells_before = shown.gallery.drawn_cells.clone();
        let completed = |shown: &mut Shown, target: String| {
            let task = std::thread::spawn(move || Some(target));
            let until = Instant::now() + Duration::from_secs(5);
            while !task.is_finished() {
                assert!(Instant::now() < until);
                std::thread::yield_now();
            }
            shown.gallery.earlier_copy_job = Some(EarlierCopyJob::Copying(task));
        };
        let answer = |shown: &mut Shown, answer| {
            shown.gallery.restore_alert = Alert::default();
            shown.gallery.restore_answered(answer);
        };
        let pick = entry_dir(&before[0]).to_owned();
        shown.gallery.selecting = true;
        shown.gallery.picked = vec![pick.clone()];
        completed(&mut shown, destination.clone());
        shown.gallery.earlier_copy_poll(&shown.ctx.clone());
        assert!(shown.gallery.earlier_copy_job.is_some());
        assert!(!shown.gallery.restore_alert.is_open());
        assert_eq!(shown.gallery.picked, vec![pick]);
        assert!(Arc::ptr_eq(&shown.gallery.entries, &before));
        // A separate modal also defers success until it is dismissed.
        shown.gallery.selecting = false;
        shown.gallery.picked.clear();
        shown.gallery.alert.tell("Other", "Other modal", None);
        shown.gallery.earlier_copy_poll(&shown.ctx.clone());
        assert!(shown.gallery.earlier_copy_job.is_some());
        shown.gallery.alert = Alert::default();
        shown.gallery.earlier_copy_poll(&shown.ctx.clone());
        assert_eq!(shown.gallery.earlier_copy_destination.as_deref(), Some(destination.as_str()));
        assert_eq!(shown.gallery.folder(), Some(stack_b.clone()));
        assert!(Arc::ptr_eq(&shown.gallery.entries, &before));
        answer(&mut shown, Answer::First);
        assert!(shown.gallery.earlier_copy_destination.is_none());
        assert_eq!(shown.gallery.folder(), Some(stack_b.clone()));
        assert!(Arc::ptr_eq(&shown.gallery.entries, &before));
        for _ in 0..3 {
            assert!(shown.frame(Vec::new()).is_none());
        }
        assert_eq!(shown.gallery.drawn_cells, cells_before, "Done preserves the scrolled B view");

        completed(&mut shown, destination.clone());
        shown.gallery.earlier_copy_poll(&shown.ctx.clone());
        // Fresh ordering and actual stack name must win, not cached names.
        store.rename_stack(stack_a.clone(), "Renamed target stack".into());
        answer(&mut shown, Answer::Action);
        assert_eq!(shown.gallery.stack, Some((stack_a.clone(), "Renamed target stack".into())));
        assert_eq!(shown.gallery.earlier_copy_mark.as_ref().map(|(dir, _)| dir), Some(&destination));
        for _ in 0..3 {
            assert!(shown.frame(Vec::new()).is_none());
        }
        let matching =
            shown.gallery.drawn_cells.iter().filter(|(e, _)| entry_dir(e) == destination).collect::<Vec<_>>();
        assert_eq!(matching.len(), 1, "offscreen exact copy must become visible");
        assert_eq!(shown.gallery.artwork_at(Gallery::thumb_box(matching[0].1).center()), Some(destination.clone()));
        assert!(!shown.gallery.drawn_cells.iter().any(|(e, _)| entry_dir(e) == decoy));
        assert!(shown.gallery.earlier_copy_scroll.is_none());
        assert!(shown.gallery.renaming.is_none() && !shown.gallery.selecting && shown.gallery.picked.is_empty());
        // Manual scroll away cannot snap back to the reveal on later frames.
        shown.frame(vec![Event::PointerMoved(pos2(250., 180.))]);
        shown.frame(vec![wheel(10000.)]);
        for _ in 0..60 {
            assert!(shown.frame(Vec::new()).is_none());
        }
        assert!(!shown.gallery.drawn_cells.iter().any(|(e, _)| entry_dir(e) == destination));
        assert!(shown.gallery.drawn_cells.iter().any(|(e, _)| entry_dir(e) == decoy));

        // A normal next navigation does not carry a new reveal request; a stale
        // destination must never select the same-name decoy or change stack.
        shown.gallery.stack = Some((stack_b.clone(), "Same stack".into()));
        shown.gallery.refresh();
        let before = Arc::clone(&shown.gallery.entries);
        completed(&mut shown, destination.clone());
        shown.gallery.earlier_copy_poll(&shown.ctx.clone());
        std::fs::remove_dir_all(&destination).unwrap();
        answer(&mut shown, Answer::Action);
        assert_eq!(shown.gallery.restore_alert.asking().unwrap().title, "Earlier copy unavailable");
        assert_eq!(shown.gallery.folder(), Some(stack_b.clone()));
        assert!(Arc::ptr_eq(&shown.gallery.entries, &before));
        assert!(shown.gallery.earlier_copy_destination.is_none());
        assert!(shown.gallery.earlier_copy_mark.is_none());
        shown.gallery.restore_alert = Alert::default();

        // Explicit root reveal from B also scrolls to the fresh offscreen row.
        completed(&mut shown, root_copy.clone());
        shown.gallery.earlier_copy_poll(&shown.ctx.clone());
        assert!(Arc::ptr_eq(&shown.gallery.entries, &before));
        answer(&mut shown, Answer::Action);
        assert_eq!(shown.gallery.folder(), None);
        for _ in 0..3 {
            assert!(shown.frame(Vec::new()).is_none());
        }
        assert!(shown.gallery.drawn_cells.iter().any(|(e, _)| entry_dir(e) == root_copy));
        assert_eq!(shown.gallery.earlier_copy_mark.as_ref().map(|(dir, _)| dir), Some(&root_copy));
        assert!(shown.gallery.earlier_copy_scroll.is_none());

        // A moved copy is no longer the exact returned path, even if its
        // name and thumbnail still exist in B. Refuse the old location.
        let before = Arc::clone(&shown.gallery.entries);
        completed(&mut shown, root_copy.clone());
        shown.gallery.earlier_copy_poll(&shown.ctx.clone());
        let before_move = Arc::clone(&shown.gallery.entries);
        store.move_entry(root_copy.clone(), 0, Some(stack_b));
        answer(&mut shown, Answer::Action);
        assert_eq!(shown.gallery.restore_alert.asking().unwrap().title, "Earlier copy unavailable");
        assert_eq!(shown.gallery.folder(), None);
        assert!(Arc::ptr_eq(&shown.gallery.entries, &before_move));
        assert!(shown.gallery.earlier_copy_mark.is_none());
        // On a failed job, old success actions do not survive.
        shown.gallery.restore_alert = Alert::default();
        let task = std::thread::spawn(|| None);
        while !task.is_finished() {
            std::thread::yield_now();
        }
        shown.gallery.earlier_copy_job = Some(EarlierCopyJob::Copying(task));
        shown.gallery.earlier_copy_poll(&shown.ctx.clone());
        assert!(shown.gallery.earlier_copy_destination.is_none());
        assert_eq!(shown.gallery.restore_alert.asking().unwrap().title, "Couldn't copy earlier version");
        assert!(!Arc::ptr_eq(&before, &shown.gallery.entries), "same-container success published its fresh listing");
        drop(shown);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn earlier_copy_view_rejects_ambiguous_exact_identity() {
        let artwork = GalleryArtwork {
            dir: "/gallery/exact".into(),
            name: "Same".into(),
            generated_untitled: false,
            width: 1,
            height: 1,
            modified_ms: 0,
            turns: 0,
        };
        let one = GalleryEntry::Artwork { artwork: artwork.clone() };
        let two = GalleryEntry::Stack { dir: "/gallery/stack".into(), name: "Same".into(), artworks: vec![artwork] };
        assert!(earlier_copy_view(vec![one.clone(), two], "/gallery/exact").is_none());
        assert!(earlier_copy_view(vec![one.clone()], "/gallery/missing").is_none());
        assert!(earlier_copy_view(vec![one], "/gallery/exact").is_some());
    }

    #[test]
    fn actual_gallery_native_backup_row_dispatches_one_artwork_and_rejects_stack_in_short_window() {
        let (mut shown, stack, root) = with_a_stack("native-backup");
        shown.size = vec2(900.0, 550.0);
        let list = shown
            .gallery
            .store
            .list(Some(stack))
            .into_iter()
            .filter_map(|e| match e {
                GalleryEntry::Artwork { artwork } => Some(artwork),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(list.len(), 2);
        let one = list.first().unwrap().clone();
        // Actual native Share area at a compact height. Use the exact
        // source row geometry and actual pointer press/release, not a
        // synthetic direct callback. Multiple artwork scope disables it.
        let centre = 450.0;
        shown.gallery.share_button = Rect::from_center_size(pos2(centre, 30.0), vec2(90.0, 35.0));
        let row_height =
            ((550.0_f32 - 69.0 - 65.0 - (SHARE_ROWS.len() as f32 - 1.0)) / SHARE_ROWS.len() as f32).clamp(26.0, 40.0);
        let at = pos2(centre, 69.0 + 55.0 + (row_height + 1.0) * (SHARE_ROWS.len() - 1) as f32 + row_height * 0.5);
        assert!(at.y < 550.0);
        shown.gallery.sharing = Some((list.clone(), None, "Pair".into()));
        shown.frame(Vec::new());
        let _ = shown.frame(vec![Event::PointerMoved(at), Shown::button(at, true)]);
        assert!(!matches!(shown.frame(vec![Shown::button(at, false)]), Some(Asked::NativeBackup(_))));
        shown.gallery.sharing = Some((vec![one.clone()], None, "One".into()));
        shown.frame(Vec::new());
        let _ = shown.frame(vec![Event::PointerMoved(at), Shown::button(at, true)]);
        assert!(matches!(shown.frame(vec![Shown::button(at,false)]),Some(Asked::NativeBackup(a)) if a.dir==one.dir));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn actual_gallery_openraster_row_routes_layered_exchange() {
        let (mut shown, stack, root) = with_a_stack("openraster-share");
        shown.size = vec2(900.0, 550.0);
        let list = shown
            .gallery
            .store
            .list(Some(stack))
            .into_iter()
            .filter_map(|e| match e {
                GalleryEntry::Artwork { artwork } => Some(artwork),
                _ => None,
            })
            .collect::<Vec<_>>();
        let one = list.first().unwrap().clone();
        let centre = 450.0;
        shown.gallery.share_button = Rect::from_center_size(pos2(centre, 30.0), vec2(90.0, 35.0));
        let row_height =
            ((550.0_f32 - 69.0 - 65.0 - (SHARE_ROWS.len() as f32 - 1.0)) / SHARE_ROWS.len() as f32).clamp(26.0, 40.0);
        let row = SHARE_ROWS.iter().position(|r| matches!(r, ShareRow::Still(crate::files::Format::Ora))).unwrap();
        let at = pos2(centre, 69.0 + 55.0 + (row_height + 1.0) * row as f32 + row_height * 0.5);
        shown.gallery.sharing = Some((vec![one.clone()], None, "ORA".into()));
        // Egui's first Area frame is a sizing pass. Establish hover on
        // the actual native Share row before pressing, as a real cursor
        // entering the popover does. The visible format must remain open.
        shown.frame(Vec::new());
        shown.frame(vec![Event::PointerMoved(at)]);
        shown.frame(Vec::new());
        assert!(shown.gallery.sharing.is_some());
        assert!(!shown.gallery.share_models.1);
        let _ = shown.frame(vec![Shown::button(at, true)]);
        assert!(matches!(shown.frame(vec![Shown::button(at,false)]),
            Some(Asked::Share(a,crate::files::Format::Ora)) if a.len()==1&&a.first().is_some_and(|x|x.dir==one.dir)));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn share_formats_go_where_there_is_room_and_point_at_the_pill() {
        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(1440.0, 900.0));
        let size = vec2(260.0, 515.0);
        // a pill on the left: the list on its right, its arrow at the pill's middle
        let pill = Rect::from_min_size(pos2(40.0, 300.0), vec2(94.0, 56.0));
        let (rect, arrow_y, right) = formats_beside(pill, screen, size);
        assert!(right);
        assert_eq!(rect.left(), pill.right() + 2.0);
        assert!((rect.top() + arrow_y - pill.center().y).abs() < 0.01);
        // a pill near the right edge: on its left, its right end 2 off the pill
        let pill = Rect::from_min_size(pos2(1300.0, 300.0), vec2(94.0, 56.0));
        let (rect, _, right) = formats_beside(pill, screen, size);
        assert!(!right);
        assert!((rect.right() - (pill.left() - 2.0)).abs() < 0.01);
        // a pill at the very top: kept 2 inside, the arrow no nearer its end than the corner allows
        let pill = Rect::from_min_size(pos2(40.0, 0.0), vec2(94.0, 20.0));
        let (rect, arrow_y, _) = formats_beside(pill, screen, size);
        assert_eq!(rect.top(), 2.0);
        assert!(arrow_y >= crate::panel::POPOVER_CORNER + crate::panel::ARROW_HEIGHT);
    }
}
