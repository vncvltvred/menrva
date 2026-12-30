//! The gallery, as the Android app's (ui/GalleryScreen.kt): every artwork as a thumbnail with its
//! name and size, a stack as its top artwork over two turned cards; over them the app's name (in a
//! stack, the way back and its name), Select, Import, Photo and +, which opens the New canvas list
//! (the window's size, then the presets). Select picks artworks and stacks to stack, preview,
//! share, duplicate or delete. The artworks are the core's store (gallery.rs), kept in the app's folder; the presets
//! are the core's too, kept as the Android app keeps them.

use menrva_core::{message, tr, trf};

#[cfg(target_os = "linux")]
#[path = "gallery_finder.rs"]
mod finder_search;

use crate::scroll::ScrollArea;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{Align2, Color32, Id, Order, Pos2, Rect, Sense, Stroke, TextureHandle, Ui, UiBuilder, Vec2, pos2, vec2};
use menrva_core::{
    ArtworkStore, CanvasPreset, DragRest, GalleryAction, GalleryArtwork, GalleryEntry, GalleryHeaderFit, GalleryPick,
    GalleryPickAvailability, P3, gallery_columns, gallery_header_fit, gallery_pick_availability,
    gallery_pick_ending_ref, preset_label, presets_from_json, profile_chip,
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

/// A swipe's visible controls borrow the exact current frame's entry.
/// Painting (including a disappearing swipe animation) does not copy the
/// full stack. Only an explicit Share click materializes its ordered list.
struct Swiped<'a> {
    dir: &'a str,
    name: &'a str,
    display_artwork: Option<&'a GalleryArtwork>,
    artworks: &'a [GalleryArtwork],
}

#[cfg(test)]
std::thread_local! {
    static SWIPE_SHARE_COPIES: std::cell::Cell<(usize, usize)> = const { std::cell::Cell::new((0, 0)) };
}

impl<'a> Swiped<'a> {
    fn artwork(a: &'a GalleryArtwork) -> Self {
        Self { dir: &a.dir, name: &a.name, display_artwork: Some(a), artworks: std::slice::from_ref(a) }
    }

    fn stack(dir: &'a str, name: &'a str, artworks: &'a [GalleryArtwork]) -> Self {
        Self { dir, name, display_artwork: None, artworks }
    }

    fn display_name(&self) -> String {
        self.display_artwork.map_or_else(|| self.name.to_owned(), GalleryArtwork::display_name)
    }

    fn share_artworks(&self) -> Vec<GalleryArtwork> {
        #[cfg(test)]
        SWIPE_SHARE_COPIES.with(|work| {
            let (calls, copied) = work.get();
            work.set((calls + 1, copied + self.artworks.len()));
        });
        self.artworks.to_vec()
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

#[cfg(test)]
std::thread_local! {
    // Lightweight availability queries and full action materializations.
    static PICK_UI_WORK: std::cell::Cell<(usize,usize)> = const { std::cell::Cell::new((0,0)) };
}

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
    /// The exact displayed saved artwork, to open.
    Open(ReviewedOpen),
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
    Share(ReviewedShare, crate::files::Format),
    /// These artworks written as a PDF keeping their pictures at this JPEG quality: one alone as
    /// its own, several as one with a page each, first named as given.
    SharePdf(ReviewedShare, u8, String),
    /// The artwork opened to be shared as this animation, the gallery back after.
    ShareAnimated(ReviewedArtwork, Animated),
    /// A separate exact saved-project archive, from one closed artwork.
    NativeBackup(ReviewedArtwork),
    /// The reviewed artwork originally lifted and dragged out of the window.
    DragOut(ReviewedDragOut),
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

/// One accepted Share operation owns its exact ordered list and source
/// receipts until a format (and, for PDF, quality) is explicitly chosen.
/// Passive format frames neither clone the list nor inspect the filesystem.
struct Sharing {
    artworks: Vec<GalleryArtwork>,
    from: Option<Rect>,
    group: String,
    sources: Vec<ShareSourceReceipt>,
    models: bool,
    checked_refresh: u64,
}

impl Sharing {
    fn capture(
        artworks: Vec<GalleryArtwork>,
        from: Option<Rect>,
        group: String,
        checked_refresh: u64,
        root: &std::path::Path,
        displayed: &HashMap<String, Arc<crate::trash::GalleryTitleObservation>>,
    ) -> Option<Self> {
        let ReviewedShare { artworks, sources } = ReviewedShare::capture_displayed(artworks, root, displayed)?;
        let models = sources.iter().any(|source| source.model);
        Some(Self { artworks, from, group, sources, models, checked_refresh })
    }

    fn still_current(&self) -> bool {
        share_sources_current(&self.artworks, &self.sources)
    }
}

/// The share operation, together with the actual source observations.
/// Move this through file dialogs and workers. A destination choice grants no authority to
/// reread a newer artwork from a reusable source path.
pub struct ReviewedShare {
    artworks: Vec<GalleryArtwork>,
    sources: Vec<ShareSourceReceipt>,
}

impl ReviewedShare {
    fn capture_with(
        artworks: Vec<GalleryArtwork>,
        observe: impl Fn(&GalleryArtwork) -> Option<ShareSourceReceipt>,
    ) -> Option<Self> {
        if artworks.is_empty() {
            return None;
        }
        let sources = artworks.iter().map(observe).collect::<Option<Vec<_>>>()?;
        Some(Self { artworks, sources })
    }

    /// Accept the exact current visible artwork(s) at the deliberate Share
    /// click, not another saved owner newly found at the same path and
    /// millisecond stamp. Upgrade one compact listing witness at a time;
    /// the existing Share receipt then carries that bounded observation
    /// through format, destination and worker without retaining all files.
    fn capture_displayed(
        artworks: Vec<GalleryArtwork>,
        root: &std::path::Path,
        displayed: &HashMap<String, Arc<crate::trash::GalleryTitleObservation>>,
    ) -> Option<Self> {
        Self::capture_with(artworks, |artwork| {
            displayed.get(&artwork.dir)?.capture_offer(
                root,
                std::path::Path::new(&artwork.dir),
                false,
                || ShareSourceReceipt::observe(artwork),
                |_| true, // observe already brackets its own current source/model check
            )
        })
    }

    /// Native file/worker fixtures supply a freshly obtained exact row.
    /// Production Gallery Share must use the observed listing path above.
    #[cfg(test)]
    pub(crate) fn capture(artworks: Vec<GalleryArtwork>) -> Option<Self> {
        Self::capture_with(artworks, ShareSourceReceipt::observe)
    }

    pub(crate) fn artworks(&self) -> &[GalleryArtwork] {
        &self.artworks
    }

    pub(crate) fn still_current(&self) -> bool {
        share_sources_current(&self.artworks, &self.sources)
    }

    pub(crate) fn into_artworks(self) -> impl Iterator<Item = ReviewedArtwork> {
        self.artworks.into_iter().zip(self.sources).map(|(artwork, source)| ReviewedArtwork { artwork, source })
    }
}

/// A normal editor-open carries the exact displayed saved title owner
/// through any crash question, native opener lock, worker and admission.
pub struct ReviewedOpen {
    title: crate::trash::ReviewedCardTitle,
}

impl ReviewedOpen {
    pub(crate) fn path(&self) -> &str {
        self.title.path()
    }

    pub(crate) fn still_current(&self) -> bool {
        self.title.still_current()
    }
}

pub(crate) fn changed_ordinary_open() -> &'static str {
    tr("The selected artwork changed or couldn't be checked. Select it again to open.")
}

/// A single immutable association between one visible Gallery row and its reviewed source.
pub struct ReviewedArtwork {
    artwork: GalleryArtwork,
    source: ShareSourceReceipt,
}

impl ReviewedArtwork {
    /// Capture the model/source stamp for the actual held saved row, not a
    /// new revision that happens to occupy the held path at window exit.
    fn from_lift(artwork: &GalleryArtwork, title: &crate::trash::ReviewedCardTitle) -> Option<Self> {
        if title.path() != artwork.dir || !title.still_current() {
            return None;
        }
        let source = ShareSourceReceipt::observe(artwork)?;
        title.still_current().then_some(Self { artwork: artwork.clone(), source })
    }

    pub(crate) fn artwork(&self) -> &GalleryArtwork {
        &self.artwork
    }

    pub(crate) fn still_current(&self) -> bool {
        self.source.still_current(&self.artwork)
    }
}

/// A native drag moves the original title/directory pins and the source
/// stamp captured when the artwork lifted into the actual export worker.
pub struct ReviewedDragOut {
    artwork: Box<ReviewedArtwork>,
    title: crate::trash::ReviewedCardTitle,
}

impl ReviewedDragOut {
    pub(crate) fn artwork(&self) -> &GalleryArtwork {
        self.artwork.artwork()
    }

    pub(crate) fn still_current(&self) -> bool {
        self.title.still_current() && self.artwork.still_current()
    }
}

pub(crate) fn changed_gallery_drag() -> &'static str {
    tr("The artwork changed or couldn't be checked. Lift it again before dragging it out.")
}

fn share_sources_current(artworks: &[GalleryArtwork], sources: &[ShareSourceReceipt]) -> bool {
    artworks.len() == sources.len()
        && artworks.iter().zip(sources).all(|(artwork, source)| source.still_current(artwork))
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

/// A drag needs only the lifted kind and at most one cover artwork. Keep
/// the original cover for the existing between-container fallback; a frame
/// with the source still present takes its current cover from that listing.
#[derive(Clone)]
enum LiftedEntry {
    Artwork(GalleryArtwork),
    Stack(Option<GalleryArtwork>),
}

/// A current pointer aim between direct visible entries. Hidden physical
/// folders must not turn its visible index into a different insertion.
struct LiftedGap {
    container: String,
    before: Option<String>,
    after: Option<String>,
    pointer: Pos2,
    receipt: Option<GapReceipt>,
}

/// The adjacent displayed saved rows as well as the core's actual native
/// directory/order owners. Only the two visible anchors are pinned.
struct GapReceipt {
    native: menrva_core::GalleryDropGap,
    before: Option<crate::trash::ReviewedCardTitle>,
    after: Option<crate::trash::ReviewedCardTitle>,
}

impl GapReceipt {
    fn still_current(&self) -> bool {
        self.before.as_ref().is_none_or(crate::trash::ReviewedCardTitle::still_current)
            && self.after.as_ref().is_none_or(crate::trash::ReviewedCardTitle::still_current)
    }
}

struct OntoCardReceipt {
    native: menrva_core::GalleryDragSource,
    review: crate::trash::ReviewedCardTitle,
}

/// A card aimed at while held. A negative receipt is also retained so a
/// stationary pointer or unchanged card name never acquires a replacement.
struct LiftedOnto {
    dir: String,
    pointer: Pos2,
    receipt: Option<OntoCardReceipt>,
}

impl LiftedEntry {
    fn from_entry(entry: &GalleryEntry) -> Self {
        match entry {
            GalleryEntry::Artwork { artwork } => Self::Artwork(artwork.clone()),
            GalleryEntry::Stack { artworks, .. } => Self::Stack(artworks.first().cloned()),
        }
    }
}

pub struct Gallery {
    pub store: Arc<ArtworkStore>,
    #[cfg(target_os = "linux")]
    finder: finder_search::FinderSearch,
    #[cfg(target_os = "linux")]
    finder_external_blocked: bool,
    layers_held: bool,
    held_release_input: bool,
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
    duplicating: Vec<std::sync::mpsc::Receiver<DuplicateBatchResult>>,
    duplicate_notice_pending: bool,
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
    // Retained select-time owner for a whole-stack merge. A visual refresh
    // must not replace it with newly published children.
    stack_picks: HashMap<String, menrva_core::GalleryStackPick>,
    // Compact source evidence from the actual native listing read. A deliberate
    // selection retains its original evidence across refresh/reorder.
    title_rows: HashMap<String, Arc<crate::trash::GalleryTitleObservation>>,
    delete_rows: DeleteRows,
    delete_picks: DeleteRows,
    more_open: bool,
    preview: Option<(Vec<GalleryArtwork>, usize, bool, f32)>,
    /// The animation of the artwork shown in Preview, by its folder.
    played: Option<Played>,
    /// The artwork shown in Preview drawn whole, as large as it shows.
    sharp: Option<Sharp>,
    /// An artwork two fingers are spreading open into Preview.
    spreading: Option<Spread>,
    /// A rejected/cancelled pinch cannot acquire another cell until all touches end.
    spread_blocked: bool,
    alert: crate::alert::Alert,
    /// Share's PDF asks how well it keeps its pictures first (for these artworks).
    pdf_alert: crate::alert::Alert,
    pdf_for: Option<Sharing>,
    /// An artwork lifted and dragged out past the window's edge.
    dragged_out: Option<ReviewedDragOut>,
    /// The artwork being renamed, its name as typed, and whether its field has had the focus.
    renaming: Option<(GalleryArtwork, String, bool, String)>,
    /// The exact stack/title being renamed instead, shown as its top artwork.
    renaming_stack: Option<menrva_core::GalleryStackRename>,
    /// The saved artwork and exact displayed revision admitted for the ordinary title field.
    renaming_artwork: Option<menrva_core::GalleryArtworkReceipt>,
    /// When the renaming began (its picture rising from its cell), and one just done, fading
    /// away (its name as kept, since when).
    rename_since: Option<Instant>,
    rename_fading: Option<(GalleryArtwork, String, Instant)>,
    /// The artwork (by folder) whose actions a swipe left shows, and the one asked about deleting.
    swiped: Option<String>,
    swipe_delete_review: Option<(String, Arc<crate::trash::DeleteObservation>)>,
    deleting: Option<String>,
    /// Exact receipt of the items the current delete confirmation named, never a later selection.
    delete_offer: Vec<crate::trash::Doomed>,
    /// Exact current artwork and earlier-version owner offered by the right-click Restore modal;
    /// a later artwork at that path or a later retained version is not the same offer.
    restoring: Option<menrva_core::GalleryRestoreReceipt>,
    restore_alert: crate::alert::Alert,
    earlier_copy_job: Option<EarlierCopyJob>,
    earlier_copy_offer: Option<EarlierCopyConfirmation>,
    // A successful worker's exact publication, offered by the completion alert only.
    earlier_copy_destination: Option<Arc<menrva_core::GalleryArtworkReceipt>>,
    // An explicit reveal scrolls once. Its marker is separate and expires without
    // interfering with subsequent user scrolling or selection.
    earlier_copy_scroll: Option<Arc<menrva_core::GalleryArtworkReceipt>>,
    earlier_copy_mark: Option<(Arc<menrva_core::GalleryArtworkReceipt>, Instant)>,
    /// How far the drag on a cell has gone.
    dragged: egui::Vec2,
    /// Share's formats, open for these artworks, beside a swiped artwork's Share (or under
    /// Select's, where it last was).
    sharing: Option<Sharing>,
    /// Queue an informational refusal separately from destructive Delete
    /// answers; the existing information-only alert has its own OK handler.
    share_notice_pending: bool,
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
    lifted_entry: Option<LiftedEntry>,
    lifted_owner: Option<menrva_core::GalleryDragSource>,
    lifted_onto_source: Option<crate::trash::ReviewedCardTitle>,
    lifted_drag_export: Option<ReviewedArtwork>,
    lifted_onto: Option<LiftedOnto>,
    lifted_into_stack: Option<OntoCardReceipt>,
    lifted_gap: Option<LiftedGap>,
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
    drawn_cells: DrawnCells,
    #[cfg(test)]
    cell_widget_ids: HashMap<String, Id>,
}

/// Visible rectangles retain their exact immutable frame listing. A stack
/// cell refers to its existing child vector instead of copying every child
/// and its strings on every repaint. Indices never resolve against a later
/// refresh (including one made during the drag at the end of this frame).
#[derive(Default)]
#[cfg_attr(test, derive(Clone, Debug))]
struct DrawnCells {
    entries: Arc<Vec<GalleryEntry>>,
    cells: Vec<(usize, Rect)>,
}

impl DrawnCells {
    fn new(entries: Arc<Vec<GalleryEntry>>, cells: Vec<(usize, Rect)>) -> Self {
        if cells.is_empty() { Self::default() } else { Self { entries, cells } }
    }

    fn iter(&self) -> impl DoubleEndedIterator<Item = (&GalleryEntry, &Rect)> + '_ {
        self.cells.iter().filter_map(|(index, cell)| self.entries.get(*index).map(|entry| (entry, cell)))
    }

    fn clear(&mut self) {
        if !self.cells.is_empty() {
            *self = Self::default();
        }
    }

    #[cfg(test)]
    fn last(&self) -> Option<(&GalleryEntry, &Rect)> {
        self.iter().next_back()
    }
}

#[cfg(test)]
impl PartialEq for DrawnCells {
    // Match the old visible-cell equality contract; unrelated hidden entries
    // and the Arc's identity are intentionally irrelevant to this comparison.
    fn eq(&self, other: &Self) -> bool {
        self.iter().eq(other.iter())
    }
}

/// A stack just left: its folder and name, its artworks and where each was, and since when.
struct LeavingStack {
    dir: String,
    name: String,
    cells: DrawnCells,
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
    owner: PreviewOwner,
    refresh: u64,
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

struct EarlierCopyConfirmation {
    original: menrva_core::GalleryRestoreReceipt,
    source_title: String,
    review: menrva_core::EarlierCopyReview,
}

type EarlierCopyChecked = (menrva_core::GalleryRestoreReceipt, Option<menrva_core::EarlierCopyReview>);

enum EarlierCopyJob {
    Checking(std::thread::JoinHandle<EarlierCopyChecked>),
    Copying(std::thread::JoinHandle<Option<menrva_core::GalleryArtworkReceipt>>),
}
impl EarlierCopyJob {
    fn finished(&self) -> bool {
        match self {
            Self::Checking(task) => task.is_finished(),
            Self::Copying(task) => task.is_finished(),
        }
    }
}

// The listing-review evidence is shared by Delete and queued Duplicate.
type DeleteRows = HashMap<String, Arc<crate::trash::DeleteObservation>>;

#[derive(Default)]
struct GalleryRowReviews {
    titles: HashMap<String, Arc<crate::trash::GalleryTitleObservation>>,
    deletion: DeleteRows,
}

static DUPLICATE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[derive(Default)]
struct DuplicateBatchResult {
    published: usize,
    refused: bool,
}

/// Bind receipt creation to the actual native header read, rather than the
/// cached display label. No handles are retained for unselected rows and no
/// passive Gallery frames inspect the filesystem for destructive consent.
fn reviewed_gallery_listing(store: &ArtworkStore, folder: Option<String>) -> (Vec<GalleryEntry>, GalleryRowReviews) {
    let root = std::path::PathBuf::from(store.root());
    let mut pending: HashMap<std::path::PathBuf, crate::trash::GalleryRowObservation> = HashMap::new();
    let mut rows = GalleryRowReviews::default();
    let entries = store.list_observed(folder, |path, stack, entry| {
        if let Some(entry) = entry {
            if let Some(before) = pending.remove(path)
                && let Some(after) = crate::trash::GalleryRowObservation::capture(&root, path, stack)
                && before.title == after.title
            {
                let dir = entry_dir(entry).to_owned();
                rows.titles.insert(dir.clone(), before.title);
                if let (Some(before), Some(after)) = (before.deletion, after.deletion)
                    && before == after
                {
                    rows.deletion.insert(dir, Arc::new(before));
                }
            }
        } else if let Some(before) = crate::trash::GalleryRowObservation::capture(&root, path, stack) {
            pending.insert(path.to_owned(), before);
        } else {
            pending.remove(path);
        }
    });
    (entries, rows)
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
            layers_held: false,
            held_release_input: false,
            #[cfg(target_os = "linux")]
            finder: finder_search::FinderSearch::default(),
            #[cfg(target_os = "linux")]
            finder_external_blocked: false,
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
            duplicate_notice_pending: false,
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
            stack_picks: HashMap::new(),
            title_rows: HashMap::new(),
            delete_rows: HashMap::new(),
            delete_picks: HashMap::new(),
            more_open: false,
            preview: None,
            played: None,
            sharp: None,
            spreading: None,
            spread_blocked: false,
            alert: crate::alert::Alert::default(),
            pdf_alert: crate::alert::Alert::default(),
            pdf_for: None,
            dragged_out: None,
            renaming: None,
            renaming_stack: None,
            renaming_artwork: None,
            rename_since: None,
            rename_fading: None,
            swiped: None,
            swipe_delete_review: None,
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
            share_notice_pending: false,
            share_button: Rect::NOTHING,
            header_fit: None,
            more_button: Rect::NOTHING,
            lifted: None,
            back: Rect::NOTHING,
            lifted_entry: None,
            lifted_owner: None,
            lifted_onto_source: None,
            lifted_drag_export: None,
            lifted_onto: None,
            lifted_into_stack: None,
            lifted_gap: None,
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
            drawn_cells: DrawnCells::default(),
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
        let mut listing = reviewed_gallery_listing(&self.store, self.folder());
        // the stack open is gone (its last artwork taken out): back to the gallery
        if self.stack.is_some() && listing.0.is_empty() {
            self.stack = None;
            listing = reviewed_gallery_listing(&self.store, None);
        }
        self.publish_reviewed_entries(listing.0, listing.1);
    }

    /// Synthetic native layout tests may publish a listing with no saved source.
    /// Such a row never supplies an authorization to delete.
    #[cfg(test)]
    fn publish_entries(&mut self, entries: Vec<GalleryEntry>) {
        self.publish_reviewed_entries(entries, GalleryRowReviews::default());
    }

    /// Publish the listing, source evidence and its thumbnail index together.
    fn publish_reviewed_entries(&mut self, entries: Vec<GalleryEntry>, reviews: GalleryRowReviews) {
        // A pick is a directly displayed row, not a remembered hidden
        // folder. Keep surviving picks through ordinary refresh/reorder;
        // one that disappears must be deliberately picked again if it later
        // returns. Stack children are not direct Gallery rows.
        if !self.picked.is_empty() {
            let present = {
                let mut pending: std::collections::HashSet<&str> = self.picked.iter().map(String::as_str).collect();
                let mut present = std::collections::HashSet::with_capacity(pending.len());
                for entry in &entries {
                    let dir = entry_dir(entry);
                    if pending.remove(dir) {
                        present.insert(dir);
                    }
                    if pending.is_empty() {
                        break;
                    }
                }
                present
            };
            self.picked.retain(|dir| present.contains(dir.as_str()));
            self.stack_picks.retain(|dir, _| present.contains(dir.as_str()));
            self.delete_picks.retain(|dir, _| present.contains(dir.as_str()));
        } else {
            self.stack_picks.clear();
            self.delete_picks.clear();
        }
        self.title_rows = reviews.titles;
        self.delete_rows = reviews.deletion;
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
    #[cfg(test)]
    pub fn artwork_at(&self, at: egui::Pos2) -> Option<String> {
        self.drawn_cells.iter().find(|(_, r)| r.contains(at)).and_then(|(e, _)| match e {
            GalleryEntry::Artwork { artwork } => Some(artwork.dir.clone()),
            GalleryEntry::Stack { .. } => None,
        })
    }

    pub(crate) fn held_input(&mut self, active: bool, terminal: bool) {
        self.layers_held = active;
        self.held_release_input = terminal;
    }

    #[cfg(target_os = "linux")]
    pub(crate) fn finder_window_blocked(&mut self, ctx: &egui::Context, blocked: bool) {
        self.finder_external_blocked = blocked;
        if blocked && self.finder.is_open() {
            self.finder.hide(ctx);
        }
    }

    #[cfg(target_os = "linux")]
    pub(crate) fn close_finder(&mut self) {
        self.finder.close();
    }

    #[cfg(target_os = "linux")]
    fn finder_allowed(&self) -> bool {
        !self.finder_external_blocked
            && !self.layers_held
            && !self.held_release_input
            && !self.selecting
            && self.preview.is_none()
            && self.spreading.is_none()
            && !self.spread_blocked
            && self.opening_stack.is_none()
            && self.leaving_stack.is_none()
            && self.lifted.is_none()
            && self.dragged_out.is_none()
            && self.swiped.is_none()
            && !self.new_open
            && self.custom.is_none()
            && self.renaming.is_none()
            && !self.about
            && !self.more_open
            && self.sharing.is_none()
            && self.pdf_for.is_none()
            && !self.share_notice_pending
            && !self.duplicate_notice_pending
            && !self.deletes.under_way()
            && self.bringing.is_none()
            && self.duplicating.is_empty()
            && self.earlier_copy_job.is_none()
            && ![&self.alert, &self.restore_alert, &self.pdf_alert, &self.refused_alert, &self.elsewhere_alert]
                .iter()
                .any(|alert| alert.is_open())
    }

    /// A held layer may dwell only on a currently drawn, unobstructed
    /// artwork in this Gallery view. A different revision/listing gets its
    /// own spring rather than inheriting the earlier dwell.
    pub(crate) fn held_artwork_at(&self, ctx: &egui::Context, at: Pos2) -> Option<crate::held_layers::Spring> {
        #[cfg(target_os = "linux")]
        if self.finder.is_open() {
            return None;
        }
        if self.selecting
            || self.preview.is_some()
            || self.spreading.is_some()
            || self.opening_stack.is_some()
            || self.leaving_stack.is_some()
            || self.lifted.is_some()
            || self.swiped.is_some()
            || self.new_open
            || self.custom.is_some()
            || self.renaming.is_some()
            || self.about
            || self.more_open
            || self.sharing.is_some()
            || self.pdf_for.is_some()
            || self.share_notice_pending
            || self.duplicate_notice_pending
            || self.deletes.under_way()
            || [&self.alert, &self.restore_alert, &self.pdf_alert, &self.refused_alert, &self.elsewhere_alert]
                .iter()
                .any(|alert| alert.is_open())
            || ctx.layer_id_at(at) != Some(Self::layer())
        {
            return None;
        }
        if !Arc::ptr_eq(&self.drawn_cells.entries, &self.entries) {
            return None;
        }
        let (entry, _) = self.drawn_cells.iter().find(|(_, rect)| rect.contains(at))?;
        let GalleryEntry::Artwork { artwork } = entry else {
            return None;
        };
        if self.entry_stamps.get(&artwork.dir) != Some(&artwork.modified_ms) {
            return None;
        }
        Some(crate::held_layers::Spring::Artwork {
            dir: artwork.dir.clone(),
            modified_ms: artwork.modified_ms,
            refresh: self.thumbnail_refresh,
        })
    }

    /// Upgrade only a direct saved row actually observed in this listing.
    /// Do not capture a replacement solely because its path still exists.
    pub(crate) fn review_open(&self, dir: &str) -> Option<ReviewedOpen> {
        let observation = self.title_rows.get(dir)?.clone();
        let title = crate::trash::ReviewedCardTitle::capture(
            std::path::Path::new(&self.store.root()),
            dir.to_owned(),
            false,
            observation,
        )?;
        Some(ReviewedOpen { title })
    }

    fn refused_ordinary_open(&mut self) {
        self.refresh_stack_titles();
        self.elsewhere_alert.tell(tr("Can't open the artwork"), changed_ordinary_open(), None);
    }

    /// A completed held-layer spring must still designate the actual drawn
    /// artwork in this frame. It gets the same saved-owner admission as Open.
    pub(crate) fn review_held_open(&mut self, dir: &str, modified_ms: i64, refresh: u64) -> Option<ReviewedOpen> {
        let visible = refresh == self.thumbnail_refresh
            && Arc::ptr_eq(&self.drawn_cells.entries, &self.entries)
            && self.drawn_cells.iter().any(|(entry, _)| {
                matches!(entry, GalleryEntry::Artwork { artwork }
                if artwork.dir == dir && artwork.modified_ms == modified_ms)
            });
        if visible && let Some(source) = self.review_open(dir) {
            return Some(source);
        }
        self.refused_ordinary_open();
        None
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
                let tapped = self.header(ui, look, screen, covered);
                #[cfg(target_os = "linux")]
                if self.finder.is_open() && !covered {
                    self.drawn_cells.clear();
                    return None;
                }
                let grid = Rect::from_min_max(pos2(screen.left(), screen.top() + HEADER), screen.max);
                let asked = if self.entries.is_empty() {
                    // The empty page skipped grid entirely: retire its previous visible owner.
                    self.drawn_cells.clear();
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
        #[cfg(target_os = "linux")]
        {
            if self.finder.is_open() && !self.finder_allowed() {
                self.finder.hide(ctx);
            }
            if !self.finder.is_open()
                && self.finder_allowed()
                && ctx.input_mut(|input| input.consume_key(egui::Modifiers::CTRL, egui::Key::F))
            {
                self.finder.open(self.store.root(), self.thumbnail_refresh);
            }
            if self.finder.is_open() {
                self.drawn_cells.clear();
                self.finder.show(ctx, self.store.root(), self.thumbnail_refresh);
                return None;
            }
        }
        let screen = ctx.content_rect();
        // (nothing is touched while artworks are on their way into the trash: a moment, if at all)
        let mut asked = self.page(ctx, look, Order::Background, 1.0, self.deletes.under_way());
        #[cfg(target_os = "linux")]
        if self.finder.is_open() {
            self.drawn_cells.clear();
            self.finder.show(ctx, self.store.root(), self.thumbnail_refresh);
            return None;
        }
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
        if self.layers_held {
            if self.spreading.is_some() || ctx.input(|i| i.multi_touch().is_some()) {
                self.cancel_spread(ctx, ctx.input(|i| i.any_touches()));
            }
        } else if self.spreading.is_some() || self.spread_blocked || ctx.input(|i| i.multi_touch().is_some()) {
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
        self.show_share_notice();
        self.show_duplicate_notice();
        let _ = self.elsewhere_alert.show(ctx, look);
        if let Some(answer) = self.restore_alert.show(ctx, look) {
            self.restore_answered(answer);
            ctx.request_repaint();
        }
        if let Some(answer) = self.pdf_alert.show(ctx, look) {
            asked = self.pdf_share_answered(answer).or(asked);
            ctx.request_repaint();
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
        self.pick_of(&self.picked)
    }

    /// [`Self::pick`] of the folders `picked`, borrowing the immutable
    /// listing and materializing only the chosen artwork rows.
    fn pick_of(&self, picked: &[String]) -> GalleryPick {
        #[cfg(test)]
        PICK_UI_WORK.with(|w| {
            let (queries, picks) = w.get();
            w.set((queries, picks + 1));
        });
        gallery_pick_ending_ref(self.entries.as_slice(), picked, self.stack.is_some(), tr(crate::trash::DELETED_GO))
    }

    fn selection_availability(&self) -> GalleryPickAvailability {
        #[cfg(test)]
        PICK_UI_WORK.with(|w| {
            let (queries, picks) = w.get();
            w.set((queries + 1, picks));
        });
        gallery_pick_availability(self.entries.as_slice(), &self.picked, self.stack.is_some())
    }

    fn action_available(available: GalleryPickAvailability, action: SelectAction) -> bool {
        match action {
            SelectAction::Stack => available.can_stack,
            SelectAction::More => true,
            _ => available.any,
        }
    }

    /// Selecting, a tap on the actual drawn row picks it, or lets it go.
    fn toggle_pick(&mut self, entry: &GalleryEntry) {
        let dir = entry_dir(entry);
        if let Some(at) = self.picked.iter().position(|d| d == dir) {
            self.picked.remove(at);
            self.stack_picks.remove(dir);
            self.delete_picks.remove(dir);
        } else {
            self.picked.push(dir.to_owned());
            if let Some(review) = self.delete_rows.get(dir) {
                self.delete_picks.insert(dir.to_owned(), Arc::clone(review));
            }
            if let Some(receipt) = self.store.capture_stack_pick(entry) {
                self.stack_picks.insert(dir.to_owned(), receipt);
            }
        }
    }

    fn begin_selecting(&mut self) {
        // A swipe owns ordinary Gallery actions, not a Select gesture.
        // Retire it before the first picked cell, regardless of which
        // entrance started Select. Its old animation may fade visually but
        // has no interactive owner.
        self.clear_swipe();
        self.selecting = true;
        self.new_open = false;
    }

    fn clear_picks(&mut self) {
        self.selecting = false;
        self.picked.clear();
        self.stack_picks.clear();
        self.delete_picks.clear();
        self.more_open = false;
    }

    fn end_selecting(&mut self) {
        self.clear_picks();
        self.refresh();
    }

    fn refused_stack_pick(&mut self) {
        // No ordinary maintaining list on this refused merge: show the
        // latest published root rows observationally, leaving the actual
        // source stack, saved order and copies untouched. The user chooses
        // again after reviewing the new membership.
        self.clear_picks();
        self.refresh_stack_titles();
        self.elsewhere_alert.tell(tr("Stack selection changed"),
            tr("The selected artworks or stack contents could not be verified. Nothing was stacked. Review the Gallery and select again."), None);
    }

    /// Stack selection names every displayed row, not just its eventual
    /// path. Hold all the exact artwork locks together through the admitted
    /// native merge; a stale loose artwork or destination stack refuses
    /// before any order update or new stack is created.
    fn stack_selection(&mut self, dirs: Vec<String>) {
        let Some(sources) = self.capture_reviewed_rows(dirs.clone(), |dir| self.delete_picks.get(dir).cloned()) else {
            self.refused_stack_pick();
            return;
        };
        let _lease = match crate::trash::ReviewedGallerySource::lease_all(&sources, &self.locks) {
            Ok(held) => held,
            Err(crate::trash::Blocked::Busy) => {
                self.elsewhere_alert.tell(
                    tr("Menrva"),
                    tr("It is open in another Menrva window. Close it there first."),
                    None,
                );
                return;
            }
            Err(crate::trash::Blocked::Changed) => {
                self.refused_stack_pick();
                return;
            }
        };
        let reviewed: Vec<_> = dirs.iter().filter_map(|dir| self.stack_picks.get(dir)).collect();
        let by_path: HashMap<_, _> =
            sources.iter().map(|source| (std::path::Path::new(source.path()), source)).collect();
        let accepted = self.store.stack_picked_reviewed_sources(
            dirs,
            &reviewed,
            || sources.iter().all(crate::trash::ReviewedGallerySource::still_current),
            |path| {
                by_path
                    .get(path)
                    .or_else(|| path.parent().and_then(|parent| by_path.get(parent)))
                    .is_some_and(|source| source.member_still_current(path))
            },
            |path| by_path.get(path).is_some_and(|source| source.title_still_current()),
        );
        if accepted.is_some() {
            self.end_selecting();
        } else {
            self.refused_stack_pick();
        }
    }

    /// Whether `action` can act on what is picked now.
    fn can(&self, action: SelectAction) -> bool {
        Self::action_available(self.selection_availability(), action)
    }

    fn act(&mut self, action: SelectAction) {
        if action != SelectAction::More && !self.can(action) {
            return;
        }
        if action == SelectAction::Share && !Arc::ptr_eq(&self.drawn_cells.entries, &self.entries) {
            // The header precedes the grid. A newly published listing has
            // not yet been shown to the person who initiated this action.
            self.sharing = None;
            self.share_notice_pending = true;
            self.more_open = false;
            return;
        }
        match action {
            SelectAction::More => self.more_open = !self.more_open,
            // the first stack picked takes in the rest; with none, a new stack
            SelectAction::Stack => self.stack_selection(self.pick().dirs),
            SelectAction::Preview => {
                let pick = self.pick();
                self.more_open = false;
                self.preview = Some((pick.artworks, 0, false, 0.0));
            }
            // a stack whole, beside itself
            SelectAction::Duplicate => {
                let pick = self.pick();
                if let Some(sources) = self.capture_reviewed_rows(pick.dirs, |dir| self.delete_picks.get(dir).cloned())
                {
                    self.duplicate(sources);
                    self.end_selecting();
                } else {
                    self.refused_duplicate_offer();
                }
            }
            SelectAction::Delete => {
                let pick = self.pick();
                if let Some(offer) = self.capture_delete(pick.dirs, |dir| self.delete_picks.get(dir).cloned()) {
                    self.delete_offer = offer;
                    self.alert.open(&pick.delete_title, &pick.delete_message, tr("Delete"), Some(&icons::TRASH));
                } else {
                    self.refused_delete_offer();
                }
            }
            // several go into one PDF, named after the stack they are in (or the one picked alone)
            SelectAction::Share => {
                let pick = self.pick();
                let alone = match pick.dirs.as_slice() {
                    [one] => self.entries.iter().find_map(|e| match e {
                        GalleryEntry::Stack { dir, name, .. } if dir == one => Some(name.clone()),
                        _ => None,
                    }),
                    _ => None,
                };
                let group = alone.or_else(|| self.stack.as_ref().map(|(_, name)| name.clone()));
                self.begin_share(pick.artworks, None, group.unwrap_or_else(|| GROUP.to_owned()));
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
        // One dedicated Linux Search button beside the existing +. Keep
        // the ordinary selection capsule and other platforms unchanged.
        let finder_room = if cfg!(target_os = "linux") && !self.selecting { 52.0 } else { 0.0 };
        let fit = gallery_header_fit(
            screen.width() - finder_room,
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
        let available = self.selection_availability();
        for b in &fit.buttons {
            let action = select_action(b.action);
            let button = Rect::from_min_size(pos2(x, capsule.top()), vec2(b.width, 45.0));
            let ink = if Self::action_available(available, action) { argb(TITLE) } else { argb(SIZE) };
            Self::capsule_label(ui, look, button, &b.label, alone, ink);
            match action {
                SelectAction::Share => {
                    self.share_button = button;
                    shared = true;
                }
                SelectAction::More => self.more_button = button,
                _ => {}
            }
            let id = if action == SelectAction::Share {
                ui.scope_id().with(("select share", self.thumbnail_refresh)) // i18n: literal — widget identity
            } else {
                ui.scope_id().with(("select", b.label.as_str()))
            };
            if ui.interact(button, id, Sense::click()).clicked() {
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
        let available = self.selection_availability();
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
                    || Self::action_available(available, select);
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
                let id = if select == SelectAction::Share {
                    ui.scope_id().with(("more share", self.thumbnail_refresh)) // i18n: literal — widget identity
                } else {
                    ui.scope_id().with(("more", i))
                };
                if on && ui.interact(row, id, Sense::click()).clicked() {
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
                self.begin_selecting();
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

    /// Bind the existing core edit receipt to the exact saved title shown
    /// in this listing, before presenting the field. Equal labels, sizes
    /// and millisecond timestamps are not interchangeable source owners.
    fn capture_displayed_artwork_rename(&self, artwork: &GalleryArtwork) -> Option<menrva_core::GalleryArtworkReceipt> {
        self.title_rows.get(&artwork.dir)?.capture_offer(
            std::path::Path::new(&self.store.root()),
            std::path::Path::new(&artwork.dir),
            false,
            || self.store.capture_artwork_rename(artwork),
            |offer| offer.still_current(&self.store),
        )
    }

    fn capture_displayed_stack_rename(&self, dir: &str, name: &str) -> Option<menrva_core::GalleryStackRename> {
        self.title_rows.get(dir)?.capture_offer(
            std::path::Path::new(&self.store.root()),
            std::path::Path::new(dir),
            true,
            || self.store.capture_stack_rename(dir, name),
            |offer| offer.still_current(&self.store),
        )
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
            if let Some(stack) = self.renaming_stack.take() {
                // Untouched, empty or trim-equivalent text is no edit. It
                // must not replace another window's new stack name.
                let changed = edited && kept != initial;
                if changed && !self.store.rename_stack_reviewed(&stack, &kept) {
                    self.refused_stack_rename();
                } else {
                    self.refreshed_stack_rename(&stack);
                }
            } else if let Some(artwork) = self.renaming_artwork.take() {
                // Hold the same strict artwork lease as other saved Gallery mutations, not a
                // probe that is released before the write. The core also checks the exact revision.
                let saved = !edited || {
                    crate::held_artwork::hold_for_delete(std::iter::once(artwork.path()), &self.locks)
                        .is_ok_and(|_held| self.store.rename_artwork_reviewed(&artwork, &kept))
                };
                if saved {
                    self.rename_fading = None;
                    self.refresh_stack_titles();
                    if let Some(current) = self.store.artwork_after_rename(&artwork) {
                        let title = current.display_name();
                        self.rename_fading = Some((current, title, Instant::now()));
                    }
                } else {
                    self.refused_artwork_rename();
                }
            } else {
                self.refused_artwork_rename();
            }
        } else {
            self.renaming = Some((a, name, focused, initial));
        }
    }

    fn refresh_stack_titles(&mut self) {
        // Reading current titles must not repair or recreate a stale stack.
        let reading = ArtworkStore::for_reading(self.store.root());
        let (entries, reviews) = reviewed_gallery_listing(&reading, self.folder());
        self.publish_reviewed_entries(entries, reviews);
    }

    fn refreshed_stack_rename(&mut self, stack: &menrva_core::GalleryStackRename) {
        self.rename_fading = None;
        self.refresh_stack_titles();
        // Fade the title and cover that actually exist, not the old field
        // text nor any unrelated replacement at the same pathname.
        if self.store.stack_rename_owner_current(stack) {
            self.rename_fading = self.entries.iter().find_map(|entry| match entry {
                GalleryEntry::Stack { dir, name, artworks } if std::path::Path::new(dir) == stack.dir() => {
                    artworks.first().map(|top| (top.clone(), name.clone(), Instant::now()))
                }
                _ => None,
            });
        }
    }

    fn refused_artwork_rename(&mut self) {
        self.renaming = None;
        self.renaming_artwork = None;
        self.renaming_stack = None;
        self.rename_since = None;
        self.rename_fading = None;
        self.refresh_stack_titles();
        self.elsewhere_alert.tell(
            tr("Couldn't rename artwork"),
            tr("The artwork changed, is open, or couldn't be saved. Your edit was not saved. Review the Gallery and try again."),
            None,
        );
    }

    fn refused_stack_rename(&mut self) {
        self.renaming = None;
        self.renaming_stack = None;
        self.renaming_artwork = None;
        self.rename_since = None;
        self.rename_fading = None;
        self.refresh_stack_titles();
        self.elsewhere_alert.tell(tr("Couldn't rename stack"),
            tr("The stack name changed or could not be saved. Your edit was not saved. Review the Gallery and try again."), None);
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

    /// Hit the actual visible cells only. The pictures map also contains old
    /// offscreen/transition rectangles: it is not a current touch target set.
    fn visible_spread_target(&self, at: Pos2) -> Option<(GalleryArtwork, Rect)> {
        if !Arc::ptr_eq(&self.drawn_cells.entries, &self.entries) {
            return None;
        }
        self.drawn_cells.iter().find_map(|(entry, cell)| match entry {
            GalleryEntry::Artwork { artwork } => {
                let picture = Self::fitted(Self::thumb_box(*cell), artwork);
                picture.contains(at).then(|| (artwork.clone(), picture))
            }
            GalleryEntry::Stack { .. } => None,
        })
    }

    fn spread_source_current(&self, source: &Spread) -> bool {
        if self.entry_stamps.get(&source.artwork.dir) != Some(&source.artwork.modified_ms) {
            return false;
        }
        // A root/stack navigation must not accept a hidden child from an
        // unrelated container just because its exact path is indexed.
        let mut matches = self.entries.iter().filter_map(|entry| match entry {
            GalleryEntry::Artwork { artwork } if artwork.dir == source.artwork.dir => Some(artwork),
            _ => None,
        });
        matches.next() == Some(&source.artwork)
            && matches.next().is_none()
            && source.owner.still_current(&source.artwork.dir, source.artwork.modified_ms)
    }

    fn cancel_spread(&mut self, ctx: &egui::Context, any_touches: bool) {
        self.spreading = None;
        self.spread_blocked = any_touches;
        // A suppressed source thumbnail in the just-drawn page can reappear.
        ctx.request_repaint();
    }

    /// The picked artworks one at a time over the whole window, on black: a drag across goes to
    /// the next or the last, a tap shows (or hides) the close button and the arrows.
    /// Two fingers spread on an artwork (a touch screen's): its picture follows them out of its
    /// place as the gallery darkens; let go, it settles fitted over black and opens in Preview
    /// among the gallery's artworks or, spread too little, goes back into its place (as the
    /// tablet's).
    fn spread(&mut self, ctx: &egui::Context, screen: Rect) {
        let (touch, any_touches, cancelled) = ctx.input(|i| {
            (
                i.multi_touch(),
                i.any_touches(),
                i.events
                    .iter()
                    .any(|event| matches!(event, egui::Event::Touch { phase: egui::TouchPhase::Cancel, .. })),
            )
        });
        if self.spread_blocked {
            if !any_touches {
                self.spread_blocked = false;
            }
            return;
        }
        if cancelled || touch.is_some_and(|touch| touch.num_touches != 2) {
            self.cancel_spread(ctx, any_touches);
            return;
        }
        if self.spreading.is_none() {
            let Some(t) = touch else { return };
            if self.selecting
                || self.preview.is_some()
                || self.lifted.is_some()
                || self.opening_stack.is_some()
                || self.leaving_stack.is_some()
            {
                self.cancel_spread(ctx, any_touches);
                return;
            }
            let Some((artwork, from)) = self.visible_spread_target(t.start_pos) else {
                self.cancel_spread(ctx, any_touches);
                return;
            };
            let Some(owner) = PreviewOwner::observe(&artwork.dir, artwork.modified_ms) else {
                self.cancel_spread(ctx, any_touches);
                return;
            };
            let source = Spread {
                artwork,
                owner,
                refresh: self.thumbnail_refresh,
                from,
                scale: 1.0,
                moved: Vec2::ZERO,
                let_go: None,
            };
            if !self.spread_source_current(&source) {
                self.cancel_spread(ctx, any_touches);
                return;
            }
            self.spreading = Some(source);
        }
        // Only a known listing refresh requires an intermediate source
        // check. The eventual open is checked again even without a refresh.
        if self
            .spreading
            .as_ref()
            .is_some_and(|source| source.refresh != self.thumbnail_refresh && !self.spread_source_current(source))
        {
            self.cancel_spread(ctx, any_touches);
            return;
        }
        let Some(s) = self.spreading.as_mut() else { return };
        s.refresh = self.thumbnail_refresh;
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
        if settled == Some(true) && !self.spreading.as_ref().is_some_and(|source| self.spread_source_current(source)) {
            self.cancel_spread(ctx, any_touches);
            return;
        }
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
            self.spread_blocked = any_touches;
            if opens {
                let all: Vec<GalleryArtwork> = self
                    .entries
                    .iter()
                    .filter_map(|e| match e {
                        GalleryEntry::Artwork { artwork } => Some(artwork.clone()),
                        _ => None,
                    })
                    .collect();
                if let Some(index) = all.iter().position(|a| a == &artwork) {
                    self.preview = Some((all, index, false, 0.0));
                }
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
    fn header(&mut self, ui: &Ui, look: &mut Look, screen: Rect, _covered: bool) -> Option<Asked> {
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
                        self.begin_selecting();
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
        #[cfg(target_os = "linux")]
        {
            let button = plus.translate(vec2(-54.0, 0.0));
            let disc = Rect::from_center_size(button.center(), vec2(42.0, 42.0));
            let allowed = !_covered && self.finder_allowed() && asked.is_none();
            let painter = ui.painter();
            painter.rect_filled(disc, 21.0, argb(CAPSULE));
            painter.rect_stroke(disc, 21.0, Stroke::new(1.0, argb(CAPSULE_EDGE)), egui::StrokeKind::Inside);
            let ink = if allowed { argb(TEXT) } else { argb(SIZE) };
            let center = button.center() - vec2(3.0, 3.0);
            painter.circle_stroke(center, 7.0, Stroke::new(1.8, ink));
            painter.line_segment([center + vec2(5.0, 5.0), center + vec2(11.0, 11.0)], Stroke::new(1.8, ink));
            let response = ui.interact(
                button,
                ui.scope_id().with("gallery finder"), // i18n: literal
                if allowed { Sense::click() } else { Sense::hover() },
            );
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, allowed, tr("Search")));
            if response.on_hover_text(tr("Search")).clicked() && allowed {
                self.finder.open(self.store.root(), self.thumbnail_refresh);
            }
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
        // A two-finger sequence owns its input through the final release.
        // It must not also click, lift, swipe or press a Gallery action pill.
        let spread_input = self.spreading.is_some()
            || self.spread_blocked
            || self.held_release_input
            || ui.input(|input| input.multi_touch().is_some());
        #[cfg(test)]
        self.cell_widget_ids.clear();
        // the cells laid out this frame, for where a drag would land
        let mut cells: Vec<(usize, Rect)> = Vec::new();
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
        let reveal =
            self.earlier_copy_scroll.take().filter(|receipt| receipt.still_current(&self.store)).and_then(|receipt| {
                entries.iter().position(|e| {
                    matches!(e,
                GalleryEntry::Artwork { artwork } if artwork.dir == receipt.path())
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
                    if let GalleryEntry::Stack { dir, .. } = entry {
                        self.stack_cells.insert(dir.clone(), cell);
                    }
                    let revision = self.title_rows.get(entry_dir(entry)).map(Arc::as_ref);
                    let response = ui.interact(
                        cell,
                        gallery_cell_id(ui.scope_id(), &root, entry, revision),
                        Sense::click_and_drag(),
                    );
                    #[cfg(test)]
                    self.cell_widget_ids.insert(entry_dir(entry).to_owned(), response.id);
                    cells.push((i, cell));
                    // held still, it lifts; a lift let go where it was is no tap
                    if self.lifted.is_none()
                        && !spread_input
                        && !self.selecting
                        && response.is_pointer_button_down_on()
                        && !response.dragged()
                    {
                        let held = ui.input(|inp| inp.pointer.press_start_time().map_or(0.0, |t| inp.time - t));
                        if held >= HOLD_S {
                            let at = response.interact_pointer_pos().unwrap_or_else(|| cell.center());
                            self.lifted = Some((entry_dir(entry).to_owned(), at));
                            self.lifted_entry = Some(LiftedEntry::from_entry(entry));
                            self.lifted_onto_source = self.review_drawn_card(entry);
                            // Native edge dragging is supported by this
                            // Gallery gesture on Windows. No extra share
                            // observation for an ordinary Linux/macOS lift.
                            self.lifted_drag_export = if cfg!(any(windows, test))
                                && let GalleryEntry::Artwork { artwork } = entry
                            {
                                self.lifted_onto_source
                                    .as_ref()
                                    .and_then(|title| ReviewedArtwork::from_lift(artwork, title))
                            } else {
                                None
                            };
                            self.lifted_owner = self.store.capture_gallery_drag(entry);
                            self.lifted_onto = None;
                            self.lifted_into_stack = None;
                            self.lifted_gap = None;
                            self.rest = DragRest::default();
                            self.clear_swipe();
                        } else {
                            ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(HOLD_S - held));
                        }
                    }
                    let tapped = (response.clicked_by(egui::PointerButton::Primary)
                        || (!fullscreen_enter && response.clicked()))
                        && self.lifted.is_none()
                        && !spread_input;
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
                            if self.earlier_copy_mark.as_ref().is_some_and(|(receipt, _)| {
                                receipt.path() == artwork.dir && receipt.still_current(&self.store)
                            }) {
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
                                && !spread_input
                                && !self.selecting
                                && self.lifted.is_none()
                                && self.dragged.x.abs() > self.dragged.y.abs()
                            {
                                self.swipe_to((self.dragged.x < 0.0).then_some(artwork.dir.as_str()));
                            }
                            // swiped open, it fades back and its actions grow in over it
                            let swiped = self.swiped.as_ref() == Some(&artwork.dir);
                            let id = ui.scope_id().with(("swipe open", &artwork.dir));
                            let open = ui.ctx().animate_bool_with_time_and_easing(id, swiped, SWIPE_S, swipe_ease);
                            if open > 0.0 {
                                self.swipe_actions(ui, cell, &Swiped::artwork(artwork), open, swiped && !spread_input);
                            }
                            // selecting, a tap picks it (or lets it go); a tap puts away actions
                            // showing
                            if tapped && self.swiped.is_some() {
                                self.clear_swipe();
                            } else if tapped && on_name && !self.selecting {
                                if let Some(offer) = self.capture_displayed_artwork_rename(artwork) {
                                    let initial = artwork.display_name();
                                    self.renaming = Some((artwork.clone(), initial.clone(), false, initial));
                                    self.renaming_stack = None;
                                    self.renaming_artwork = Some(offer);
                                } else {
                                    self.refused_artwork_rename();
                                }
                            } else if tapped && self.selecting {
                                self.toggle_pick(entry);
                            } else if tapped {
                                if let Some(source) = self.review_open(&artwork.dir) {
                                    asked = Some(Asked::Open(source));
                                } else {
                                    self.refused_ordinary_open();
                                }
                            }
                            // right-clicked (a mouse's own way, beside what the gallery does), the
                            // version the save before kept is offered back, if one is
                            if response.secondary_clicked() && !spread_input && !self.selecting && self.lifted.is_none()
                            {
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
                                && !spread_input
                                && !self.selecting
                                && self.lifted.is_none()
                                && self.dragged.x.abs() > self.dragged.y.abs()
                            {
                                self.swipe_to((self.dragged.x < 0.0).then_some(dir.as_str()));
                            }
                            let swiped = self.swiped.as_ref() == Some(dir);
                            let id = ui.scope_id().with(("swipe open", dir));
                            let open = ui.ctx().animate_bool_with_time_and_easing(id, swiped, SWIPE_S, swipe_ease);
                            if open > 0.0 {
                                let on = Swiped::stack(dir, name, artworks);
                                self.swipe_actions(ui, cell, &on, open, swiped && !spread_input);
                            }
                            if tapped && self.swiped.is_some() {
                                self.clear_swipe();
                            } else if tapped
                                && on_name
                                && !self.selecting
                                && let Some(top) = artworks.first()
                            {
                                if let Some(offer) = self.capture_displayed_stack_rename(dir, name) {
                                    let shown =
                                        GalleryArtwork { name: name.clone(), generated_untitled: false, ..top.clone() };
                                    self.renaming = Some((shown, name.clone(), false, name.clone()));
                                    self.renaming_stack = Some(offer);
                                    self.renaming_artwork = None;
                                } else {
                                    self.refused_stack_rename();
                                }
                            } else if tapped && self.selecting {
                                // selecting, a tap picks it (or lets it go), as an artwork's
                                self.toggle_pick(entry);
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
        self.drag(ui, entries.as_slice(), &cells, &root);
        self.drawn_cells = DrawnCells::new(entries, cells);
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
                for (entry, cell) in leaving.cells.iter() {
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

    /// Remember exact neighbors at the displayed gap, excluding the row
    /// being carried. Keep its receipt through listing refreshes and avoid
    /// filesystem admission on every held frame at the same gap.
    fn aim_drop_gap(
        &mut self,
        entries: &[GalleryEntry],
        dragged: &str,
        slot: usize,
        pointer: Pos2,
        root: &str,
    ) -> bool {
        let Some(prefix) = entries.get(..slot) else { return false };
        let Some(suffix) = entries.get(slot..) else { return false };
        let before = prefix.iter().rev().find(|e| entry_dir(e) != dragged);
        let after = suffix.iter().find(|e| entry_dir(e) != dragged);
        let container = self.stack.as_ref().map_or(root, |(dir, _)| dir.as_str());
        let before_dir = before.map(entry_dir);
        let after_dir = after.map(entry_dir);
        if let Some(aim) = &mut self.lifted_gap {
            if aim.container == container && aim.before.as_deref() == before_dir && aim.after.as_deref() == after_dir {
                aim.pointer = pointer;
                return aim.receipt.is_some();
            }
            // A different listing under a stationary pointer is not a new
            // deliberate drop. Navigation into/out of a stack by dwell is
            // different: it intentionally adopts the new container.
            if aim.container == container && aim.pointer == pointer {
                return false;
            }
        }
        let receipt = (|| {
            let before_review = match before {
                Some(entry) => Some(self.review_drawn_card(entry)?),
                None => None,
            };
            let after_review = match after {
                Some(entry) => Some(self.review_drawn_card(entry)?),
                None => None,
            };
            let native = self.store.capture_gallery_drop_gap(container, before, after)?;
            let receipt = GapReceipt { native, before: before_review, after: after_review };
            receipt.still_current().then_some(receipt)
        })();
        self.lifted_gap = Some(LiftedGap {
            container: container.to_owned(),
            before: before_dir.map(str::to_owned),
            after: after_dir.map(str::to_owned),
            pointer,
            receipt,
        });
        self.lifted_gap.as_ref().is_some_and(|aim| aim.receipt.is_some())
    }

    fn review_drawn_card(&self, entry: &GalleryEntry) -> Option<crate::trash::ReviewedCardTitle> {
        let dir = entry_dir(entry);
        let review = self.title_rows.get(dir)?.clone();
        crate::trash::ReviewedCardTitle::capture(
            std::path::Path::new(&self.store.root()),
            dir.to_owned(),
            matches!(entry, GalleryEntry::Stack { .. }),
            review,
        )
    }

    /// Capture only on a new deliberate card aim, before release. A later
    /// listing at the same card pathname is not new consent.
    fn aim_onto_card(&mut self, entries: &[GalleryEntry], dir: &str, index: usize, pointer: Pos2) -> bool {
        if let Some(aim) = &mut self.lifted_onto {
            if aim.dir == dir {
                aim.pointer = pointer;
                return aim.receipt.is_some();
            }
            if aim.pointer == pointer {
                return false;
            }
        }
        if self.lifted_gap.as_ref().is_some_and(|aim| aim.pointer == pointer) {
            return false;
        }
        let receipt = entries.get(index).filter(|entry| entry_dir(entry) == dir).and_then(|entry| {
            let review = self.review_drawn_card(entry)?;
            let native = self.store.capture_gallery_drag(entry)?;
            (review.still_current() && native.still_current(&self.store)).then_some(OntoCardReceipt { native, review })
        });
        self.lifted_onto = Some(LiftedOnto { dir: dir.to_owned(), pointer, receipt });
        self.lifted_onto.as_ref().is_some_and(|aim| aim.receipt.is_some())
    }

    fn clear_onto_drag(&mut self) {
        self.lifted_onto_source = None;
        self.lifted_drag_export = None;
        self.lifted_onto = None;
        self.lifted_into_stack = None;
    }

    fn finish_native_drag_out(&mut self) {
        let review = (|| {
            if !self.lifted_owner.as_ref()?.still_current(&self.store) {
                return None;
            }
            let review = ReviewedDragOut {
                artwork: Box::new(self.lifted_drag_export.take()?),
                title: self.lifted_onto_source.take()?,
            };
            review.still_current().then_some(review)
        })();
        self.lifted = None;
        self.lifted_entry = None;
        self.lifted_owner = None;
        self.lifted_gap = None;
        self.clear_onto_drag();
        self.rest = DragRest::default();
        self.dragged_out = review;
        if self.dragged_out.is_none() {
            self.refresh_stack_titles();
            self.elsewhere_alert.tell(tr("Can't drag it out"), changed_gallery_drag(), None);
        }
    }

    #[cfg(test)]
    pub(crate) fn reviewed_drag_fixture(&self, dir: &str) -> Option<ReviewedDragOut> {
        let entry = self.entries.iter().find(|entry| entry_dir(entry) == dir)?;
        let GalleryEntry::Artwork { artwork } = entry else { return None };
        let title = self.review_drawn_card(entry)?;
        let artwork = ReviewedArtwork::from_lift(artwork, &title)?;
        Some(ReviewedDragOut { artwork: Box::new(artwork), title })
    }

    fn finish_onto_drop(
        &self,
        owner: Option<&menrva_core::GalleryDragSource>,
        source: Option<&crate::trash::ReviewedCardTitle>,
        aim: Option<&LiftedOnto>,
        onto: &str,
    ) -> Result<bool, crate::trash::Blocked> {
        use crate::trash::Blocked;
        let owner = owner.ok_or(Blocked::Changed)?;
        let source = source.ok_or(Blocked::Changed)?;
        let target = aim.filter(|aim| aim.dir == onto).and_then(|aim| aim.receipt.as_ref()).ok_or(Blocked::Changed)?;
        let _lease = source.lease_onto(&target.review, &self.locks)?;
        Ok(self.store.put_onto_from_drag(
            owner,
            &target.native,
            || source.still_current() && target.review.still_current(),
            |path| {
                if path == std::path::Path::new(source.path()) {
                    source.member_still_current(path)
                } else {
                    target.review.member_still_current(path)
                }
            },
        ))
    }

    fn finish_gap_drop(
        &self,
        owner: Option<&menrva_core::GalleryDragSource>,
        source: Option<&crate::trash::ReviewedCardTitle>,
        aimed: Option<&LiftedGap>,
        entered: Option<&OntoCardReceipt>,
        back: bool,
    ) -> Result<bool, crate::trash::Blocked> {
        use crate::trash::Blocked;
        let owner = owner.ok_or(Blocked::Changed)?;
        let source = source.ok_or(Blocked::Changed)?;
        let (gap, destination) = if back {
            (None, self.store.root())
        } else {
            let aim = aimed.ok_or(Blocked::Changed)?;
            if self.folder().unwrap_or_else(|| self.store.root()) != aim.container {
                return Err(Blocked::Changed);
            }
            (Some(aim.receipt.as_ref().ok_or(Blocked::Changed)?), aim.container.clone())
        };
        let current = || source.still_current() && gap.is_none_or(GapReceipt::still_current);
        if !current() {
            return Err(Blocked::Changed);
        }
        // Reordering within the same container only changes its order file.
        // A physical artwork move must instead hold its actual opener lock
        // through native publication, including on the direct Way Back route.
        let crosses = std::path::Path::new(source.path()).parent() != Some(std::path::Path::new(&destination));
        let _lease = if crosses { Some(source.lease(&self.locks)?) } else { None };
        Ok(match (gap, entered) {
            (Some(gap), Some(entered)) => {
                self.store.move_gallery_drag_into_reviewed(owner, &gap.native, &entered.native, || {
                    current() && entered.review.still_current()
                })
            }
            _ => self.store.move_gallery_drag_checked(owner, gap.map(|gap| &gap.native), current),
        })
    }

    fn refused_gallery_drop(&mut self) {
        // A refused source or gap does not normalize either saved order.
        let reading = ArtworkStore::for_reading(self.store.root());
        let mut listing = reviewed_gallery_listing(&reading, self.folder());
        if self.stack.is_some() && listing.0.is_empty() {
            self.stack = None;
            listing = reviewed_gallery_listing(&reading, None);
        }
        self.publish_reviewed_entries(listing.0, listing.1);
        self.elsewhere_alert.tell(
            tr("Gallery changed"),
            tr("The artwork or its drop position could not be verified. Try the drag again in the refreshed Gallery."),
            None,
        );
    }

    /// Back from the stack open to the gallery, its artworks flying back into its cell.
    fn leave_stack(&mut self) {
        if let Some((dir, name)) = self.stack.take() {
            // Back changes the owning direct listing. A child's ordinary
            // swipe cannot dismiss a tap or block Finder in the parent.
            self.clear_swipe();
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
    fn drag(&mut self, ui: &Ui, entries: &[GalleryEntry], cells: &[(usize, Rect)], root: &str) {
        let Some((dir, from)) = self.lifted.clone() else { return };
        // shown here, or carried in from where it was lifted (into a stack, or out of one)
        let here = entries.iter().position(|e| entry_dir(e) == dir);
        let Some(entry) =
            here.and_then(|i| entries.get(i)).map(LiftedEntry::from_entry).or_else(|| self.lifted_entry.clone())
        else {
            self.lifted = None;
            self.lifted_entry = None;
            self.lifted_owner = None;
            self.lifted_gap = None;
            self.clear_onto_drag();
            return;
        };
        let (pointer, down) = ui.input(|i| (i.pointer.latest_pos(), i.pointer.any_down()));
        // an artwork taken past the window's edge leaves it, as a file for wherever it is let go
        // (the pointer outside, or gone as the window lost it)
        if matches!(&self.lifted_entry, Some(LiftedEntry::Artwork(_)))
            && down
            && cfg!(windows)
            && pointer.is_none_or(|p| !ui.ctx().content_rect().contains(p))
        {
            self.finish_native_drag_out();
            return;
        }
        let stacking = self.stack.is_none() && matches!(&entry, LiftedEntry::Artwork(_));
        let target = pointer.and_then(|p| Self::drop_at(entries, cells, &dir, p, stacking));
        let back = self.stack.is_some() && pointer.is_some_and(|p| self.back.contains(p));
        let reviewed_onto = if !back && let (Some((Some(dir), index)), Some(at)) = (&target, pointer) {
            self.aim_onto_card(entries, dir, *index, at)
        } else {
            if self.lifted_onto.as_ref().is_some_and(|aim| pointer.is_some_and(|p| p != aim.pointer)) {
                self.lifted_onto = None;
            }
            false
        };
        // If the old card vanished or a different card/gap came under a
        // stationary pointer, that is not a new deliberate drop.
        let lost_onto = self.lifted_onto.as_ref().is_some_and(|aim| {
            pointer == Some(aim.pointer) && !matches!(&target, Some((Some(dir), _)) if dir == &aim.dir)
        });
        let reviewed_gap = if !back
            && !lost_onto
            && let (Some((None, slot)), Some(at)) = (&target, pointer)
        {
            self.aim_drop_gap(entries, &dir, *slot, at, root)
        } else {
            if self.lifted_gap.as_ref().is_some_and(|aim| pointer.is_some_and(|p| p != aim.pointer)) {
                self.lifted_gap = None;
            }
            false
        };
        // what it rests on that opens: the way back, or a stack it would be put in
        let rests_on = if back {
            Some(String::new())
        } else {
            match &target {
                Some((Some(onto), _))
                    if reviewed_onto
                        && entries.iter().any(|e| matches!(e, GalleryEntry::Stack { dir, .. } if dir == onto)) =>
                {
                    Some(onto.clone())
                }
                _ => None,
            }
        };
        let now_ms = (ui.input(|i| i.time) * 1000.0) as i64;
        if down && self.rest.over(rests_on.as_deref(), now_ms) {
            match rests_on.as_deref() {
                Some("") => {
                    // Navigation on a held Way Back gesture is not a new
                    // review of its original row or containing directory.
                    if !self.lifted_onto_source.as_ref().is_some_and(crate::trash::ReviewedCardTitle::still_current)
                        || !self.lifted_owner.as_ref().is_some_and(|source| source.still_current(&self.store))
                    {
                        self.rest = DragRest::default();
                        ui.ctx().request_repaint();
                        return;
                    }
                    self.lifted_onto = None;
                    self.lifted_into_stack = None;
                    self.leave_stack();
                }
                Some(stack) => {
                    let reviewed = self
                        .lifted_onto
                        .as_ref()
                        .filter(|aim| aim.dir == stack)
                        .and_then(|aim| aim.receipt.as_ref())
                        .is_some_and(|target| {
                            target.review.still_current() && target.native.still_current(&self.store)
                        })
                        && self.lifted_onto_source.as_ref().is_some_and(crate::trash::ReviewedCardTitle::still_current)
                        && self.lifted_owner.as_ref().is_some_and(|source| source.still_current(&self.store));
                    if !reviewed {
                        // Keep the invalid aim until explicit pointer motion
                        // or release. Ending the held gesture here could
                        // reacquire a card while its button is still down.
                        if let Some(aim) = &mut self.lifted_onto {
                            aim.receipt = None;
                        }
                        self.rest = DragRest::default();
                        ui.ctx().request_repaint();
                        return;
                    }
                    let opened = cells.iter().find_map(|&(i, cell)| match entries.get(i) {
                        Some(GalleryEntry::Stack { dir, name, .. }) if dir == stack => {
                            Some((dir.clone(), name.clone(), cell))
                        }
                        _ => None,
                    });
                    if let Some((dir, name, cell)) = opened {
                        self.lifted_into_stack = self.lifted_onto.take().and_then(|aim| aim.receipt);
                        self.lifted_gap = None;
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
        let shown = match entry {
            LiftedEntry::Artwork(artwork) => Some(artwork),
            LiftedEntry::Stack(cover) => cover,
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
        let owner = self.lifted_owner.take();
        let source_review = self.lifted_onto_source.take();
        self.lifted_drag_export = None;
        let onto_aim = self.lifted_onto.take();
        let entered = self.lifted_into_stack.take();
        let aimed = self.lifted_gap.take();
        self.rest = DragRest::default();
        let entered_current = entered.as_ref().is_none_or(|entered| {
            self.folder().as_deref() == Some(entered.review.path())
                && entered.review.still_current()
                && entered.native.still_current(&self.store)
        });
        let result: Result<bool, crate::trash::Blocked> = if lost_onto || (!back && !entered_current) {
            Ok(false)
        } else if back {
            self.finish_gap_drop(owner.as_ref(), source_review.as_ref(), None, None, true)
        } else {
            match (target, here) {
                (Some((Some(onto), _)), _) => {
                    self.finish_onto_drop(owner.as_ref(), source_review.as_ref(), onto_aim.as_ref(), &onto)
                }
                // No insertion or move requested. In particular, a stale
                // row released in place must not normalize a new order.
                (Some((None, slot)), Some(at)) if (if slot > at { slot - 1 } else { slot }) == at => return,
                (Some((None, _)), _) if reviewed_gap => self.finish_gap_drop(
                    owner.as_ref(),
                    source_review.as_ref(),
                    aimed.as_ref(),
                    entered.as_ref(),
                    false,
                ),
                (Some((None, _)), _) => Ok(false),
                (None, _) => return,
            }
        };
        let accepted = match result {
            Ok(accepted) => accepted,
            Err(crate::trash::Blocked::Busy) => {
                self.elsewhere_alert.tell(
                    tr("Menrva"),
                    tr("It is open in another Menrva window. Close it there first."),
                    None,
                );
                return;
            }
            Err(crate::trash::Blocked::Changed) => false,
        };
        if accepted {
            self.refresh();
        } else {
            self.refused_gallery_drop();
        }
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
        // The right-click belongs to the actual displayed saved row, not
        // whatever valid current artwork later occupies its path.
        let Some(review) = self.review_drawn_card(&GalleryEntry::Artwork { artwork: artwork.clone() }) else {
            self.refresh_stack_titles();
            self.refused_restore_offer();
            return;
        };
        let offer = self.store.previous_restore_offer(&artwork.dir);
        if !review.still_current() {
            self.refresh_stack_titles();
            self.refused_restore_offer();
            return;
        }
        let Some(offer) = offer else { return }; // current artwork has no available earlier version
        let Some(current) = offer.artwork(&self.store) else {
            self.refresh_stack_titles();
            self.refused_restore_offer();
            return;
        };
        if &current != artwork || !review.still_current() {
            self.refresh_stack_titles();
            self.refused_restore_offer();
            return;
        }
        let (title, message) = restore_said(&current.display_name(), offer.info(), earlier_clock());
        self.clear_swipe();
        self.restoring = Some(offer);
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

    fn refused_restore_offer(&mut self) {
        self.restoring = None;
        self.clear_swipe();
        self.restore_alert.tell(
            tr("Couldn't restore earlier version"),
            tr("The artwork or its earlier version changed or is open. Nothing was restored. Find the artwork again before confirming."),
            None,
        );
    }

    fn earlier_copy_notice(&mut self) {
        self.restore_alert.tell(tr("Couldn't copy earlier version"),
            tr("No complete earlier version could be verified. Earlier copies currently support ordinary 2D artwork up to 1024 × 1024 pixels, 128 layers and 256 MiB. The artwork was not changed."),None);
    }

    fn earlier_copy_source_unavailable(&mut self) {
        self.restore_alert.tell(tr("Couldn't copy earlier version"),
            tr("The artwork or its earlier version changed or could not be found at its checked Gallery location. Find it again before making an earlier copy. Your Gallery view was not changed."),None);
    }

    fn earlier_copy_lease(&mut self, dir: &str) -> Option<Vec<std::fs::File>> {
        match crate::held_artwork::hold_for_delete(std::iter::once(dir), &self.locks) {
            Ok(lease) => Some(lease),
            Err(crate::held_artwork::DeleteLockFailure::Busy) => {
                self.elsewhere_alert.tell(
                    tr("Earlier copy"),
                    tr("It is open in another Menrva window. Close it there first."),
                    None,
                );
                None
            }
            Err(crate::held_artwork::DeleteLockFailure::Unavailable) => {
                self.restore_alert.tell(
                    tr("Couldn't copy earlier version"),
                    tr("The artwork couldn't be locked for making an earlier copy. Nothing was copied. Try again."),
                    None,
                );
                None
            }
        }
    }

    fn ask_earlier_copy(
        &mut self,
        source: GalleryArtwork,
        original: menrva_core::GalleryRestoreReceipt,
        review: menrva_core::EarlierCopyReview,
    ) {
        // Use the actual current saved display title. It can differ from
        // the old tile, or from the historical title of the resulting copy.
        // User-authored braces/Unicode remain literal in the formatted text.
        let source_title = source.display_name();
        let title = trf("Copy the earlier version of “{0}”?", &[("0", &source_title)]);
        let message = earlier_copy_said(review.info, earlier_clock(), review.offer.files);
        self.earlier_copy_offer = Some(EarlierCopyConfirmation { original, source_title, review });
        self.restore_alert.ask(crate::alert::Asking {
            title,
            message,
            action: tr("Make copy").to_owned(),
            icon: None,
            destructive: false,
            extra: None,
            first: None,
            alone: false,
        });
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
        if let Some(checked) = self.earlier_copy_offer.take() {
            if answer != Answer::Action || self.earlier_copy_job.is_some() {
                return;
            }
            let EarlierCopyConfirmation { original, source_title, review } = checked;
            let Some(source) = original.earlier_copy_artwork(&self.store) else {
                self.earlier_copy_source_unavailable();
                return;
            };
            if source.display_name() != source_title {
                // The exact source still exists, but the question's label
                // became stale while it was visible. Show the new title
                // before going ahead, without changing the offered bytes.
                self.ask_earlier_copy(source, original, review);
                return;
            }
            let Some(lease) = self.earlier_copy_lease(original.path()) else { return };
            let store = self.store.clone();
            match std::thread::Builder::new().name("earlier-copy".into()).spawn(move || {
                let _lease = lease;
                store.copy_earlier_version_from_restore(&original, review.offer)
            }) {
                Ok(task) => self.earlier_copy_job = Some(EarlierCopyJob::Copying(task)),
                Err(_) => self.earlier_copy_notice(),
            }
            return;
        }
        let Some(restore) = self.restoring.take() else {
            return;
        };
        let dir = restore.path().to_owned();
        if answer == Answer::Extra && self.earlier_copy_job.is_none() {
            // Transfer the actual Restore question's original location
            // and earlier-version receipt into the second-stage worker.
            // Its historical bytes are independently manifest-checked.
            if restore.earlier_copy_artwork(&self.store).is_none() {
                self.earlier_copy_source_unavailable();
                return;
            }
            let Some(lease) = self.earlier_copy_lease(&dir) else { return };
            let store = self.store.clone();
            match std::thread::Builder::new().name("earlier-copy-check".into()).spawn(move || {
                let _lease = lease;
                let review = store.earlier_copy_review_from_restore(&restore);
                (restore, review)
            }) {
                Ok(task) => self.earlier_copy_job = Some(EarlierCopyJob::Checking(task)),
                Err(_) => self.earlier_copy_notice(),
            }
        } else if answer == Answer::Action {
            use menrva_core::GalleryRestoreOutcome;
            // The real desktop opener lock stays held through the entire
            // native restore, rather than a probe released before the swap.
            // The native receipt then checks the current and previous owners
            // inside its own in-process source and Gallery leases.
            let restored = match crate::held_artwork::hold_for_delete(std::iter::once(dir.as_str()), &self.locks) {
                Ok(_lease) => match self.store.restore_previous_version_checked(restore) {
                    GalleryRestoreOutcome::Restored => true,
                    GalleryRestoreOutcome::Refused => {
                        self.refused_restore_offer();
                        false
                    }
                    GalleryRestoreOutcome::Failed => {
                        self.restore_alert.tell(
                            tr("Couldn't restore earlier version"),
                            tr("The restore couldn't finish. Check the artwork and its earlier version before trying again."),
                            None,
                        );
                        false
                    }
                },
                Err(crate::held_artwork::DeleteLockFailure::Busy) => {
                    self.elsewhere_alert.tell(
                        tr("Menrva"),
                        tr("It is open in another Menrva window. Close it there first."),
                        None,
                    );
                    false
                }
                Err(crate::held_artwork::DeleteLockFailure::Unavailable) => {
                    self.restore_alert.tell(
                        tr("Couldn't restore earlier version"),
                        tr("The artwork couldn't be locked for restoring. Nothing was restored. Try again."),
                        None,
                    );
                    false
                }
            };
            self.thumbs.remove(&dir);
            if restored {
                self.refresh();
            } else {
                // A refused or incomplete restore isn't authority to repair
                // a stale listing. Observe the actual saved state instead.
                self.refresh_stack_titles();
            }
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
            && !self.layers_held
            && !ctx.input(|i| i.pointer.any_down() || i.multi_touch().is_some())
            && !self.selecting
            && self.picked.is_empty()
            && self.lifted.is_none()
            && self.spreading.is_none()
            && self.renaming.is_none()
            && self.preview.is_none()
            && self.sharing.is_none()
            && !self.share_notice_pending
            && !self.duplicate_notice_pending
            && !self.new_open
            && self.custom.is_none()
            && !self.about
            && !self.more_open
            && !self.deletes.under_way()
            && ![&self.alert, &self.restore_alert, &self.pdf_alert, &self.refused_alert, &self.elsewhere_alert]
                .iter()
                .any(|a| a.is_open())
    }

    fn earlier_copy_destination_unavailable(&mut self) {
        self.restore_alert.tell(
            tr("Earlier copy unavailable"),
            tr("The copied artwork is no longer at its saved location. Your Gallery view was not changed."),
            None,
        );
    }

    fn earlier_copy_completed(&mut self, receipt: menrva_core::GalleryArtworkReceipt) {
        // The published worker receipt must still own that exact directory and
        // document, not a valid-looking row at its reusable pathname.
        let Some(artwork) = receipt.artwork(&self.store) else {
            self.earlier_copy_destination_unavailable();
            return;
        };
        // Preserve the immediate copy beside its source, but only when we
        // are still viewing that very container. No repair/pruning on this
        // observational completion, and never scan or navigate another one.
        let container = self.folder().unwrap_or_else(|| self.store.root());
        if std::path::Path::new(receipt.path()).parent() == Some(std::path::Path::new(&container)) {
            let reading = ArtworkStore::for_reading(self.store.root());
            let (entries, reviews) = reviewed_gallery_listing(&reading, self.folder());
            if !receipt.still_current(&self.store) {
                self.earlier_copy_destination_unavailable();
                return;
            }
            if entries.iter().any(|e| matches!(e, GalleryEntry::Artwork { artwork: row } if row == &artwork)) {
                self.publish_reviewed_entries(entries, reviews);
            }
        }
        let title = artwork.display_name();
        let message =
            trf("“{0}” is now a separate artwork in the Gallery. The original was not changed.", &[("0", &title)]);
        self.earlier_copy_destination = Some(Arc::new(receipt));
        self.restore_alert.ask(crate::alert::Asking {
            title: tr("Earlier copy made").to_owned(),
            message,
            action: tr("Show copy").to_owned(),
            first: Some(tr("Done").to_owned()),
            icon: None,
            destructive: false,
            extra: None,
            alone: false,
        });
    }

    fn show_earlier_copy(&mut self, receipt: &Arc<menrva_core::GalleryArtworkReceipt>) {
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
        // Only an explicit Show copy gets a fresh observational root listing.
        // The admitted native owner and an exact unique visible row must both
        // still match before navigation can change.
        let Some(artwork) = receipt.artwork(&self.store) else {
            self.earlier_copy_destination_unavailable();
            return;
        };
        let reading = ArtworkStore::for_reading(self.store.root());
        let (entries, reviews) = reviewed_gallery_listing(&reading, None);
        let view = earlier_copy_view(entries, receipt.path())
            .filter(|v| {
                v.entries.iter().any(|e| matches!(e, GalleryEntry::Artwork { artwork: row } if row == &artwork))
            })
            .filter(|_| receipt.still_current(&self.store));
        let Some(view) = view else {
            self.earlier_copy_destination_unavailable();
            return;
        };
        self.stack = view.stack;
        self.publish_reviewed_entries(view.entries, reviews);
        self.opening_stack = None;
        self.leaving_stack = None;
        self.clear_swipe();
        self.lifts.clear();
        self.pictures.clear();
        self.boxes.clear();
        self.stack_cells.clear();
        self.drawn_cells.clear();
        self.earlier_copy_scroll = Some(Arc::clone(receipt));
        self.earlier_copy_mark = Some((Arc::clone(receipt), Instant::now() + Duration::from_secs(5)));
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
            EarlierCopyJob::Checking(task) => match task.join() {
                Ok((original, review)) => match (original.earlier_copy_artwork(&self.store), review) {
                    (None, _) => self.earlier_copy_source_unavailable(),
                    (Some(source), Some(review)) => self.ask_earlier_copy(source, original, review),
                    (Some(_), None) => self.earlier_copy_notice(),
                },
                Err(_) => self.earlier_copy_notice(),
            },
            EarlierCopyJob::Copying(task) => {
                if let Some(destination) = task.join().ok().flatten() {
                    self.earlier_copy_completed(destination);
                } else {
                    self.earlier_copy_notice();
                }
            }
        }
    }

    /// Swipe Share keeps its established current-row semantics. Delete and
    /// queued Duplicate may only upgrade the source reviewed when the swipe opened.
    fn swipe_to(&mut self, dir: Option<&str>) {
        self.swiped = dir.map(str::to_owned);
        self.swipe_delete_review =
            dir.and_then(|dir| self.delete_rows.get(dir).map(|r| (dir.to_owned(), Arc::clone(r))));
    }

    fn clear_swipe(&mut self) {
        self.swiped = None;
        self.swipe_delete_review = None;
    }

    /// A swiped artwork's (or stack's) actions: Share, Duplicate and Delete as pills across the
    /// middle of its thumbnail's box, the cell faded back under them, `open` of the way in (they
    /// grow from a fifth of their size about their right end, fading in, as the cell fades back);
    /// tappable once `shown`. A stack's act on all its artworks.
    fn swipe_actions(&mut self, ui: &Ui, cell: Rect, on: &Swiped<'_>, open: f32, shown: bool) {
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
            let id = if label == message!("Share") {
                ui.scope_id().with(("swiped share", on.dir, self.thumbnail_refresh)) // i18n: literal — widget identity
            } else {
                ui.scope_id().with(("swiped", label))
            };
            if ui.interact(pill, id, Sense::click()).clicked() {
                match label {
                    "Duplicate" => {
                        let sources = self.capture_reviewed_rows(vec![on.dir.to_owned()], |dir| {
                            self.swipe_delete_review
                                .as_ref()
                                .filter(|(picked, _)| picked == dir)
                                .map(|(_, r)| Arc::clone(r))
                        });
                        self.clear_swipe();
                        if let Some(sources) = sources {
                            self.duplicate(sources);
                        } else {
                            self.refused_duplicate_offer();
                        }
                    }
                    "Delete" => {
                        let offer = self.capture_delete(vec![on.dir.to_owned()], |dir| {
                            self.swipe_delete_review
                                .as_ref()
                                .filter(|(picked, _)| picked == dir)
                                .map(|(_, r)| Arc::clone(r))
                        });
                        self.clear_swipe();
                        if let Some(offer) = offer {
                            self.deleting = Some(on.dir.to_owned());
                            self.delete_offer = offer;
                            let title = trf("Delete \u{201c}{0}\u{201d}?", &[("0", &on.display_name())]);
                            // what goes with it, and where (the system's trash), as Select's Delete says
                            let message = self.pick_of(std::slice::from_ref(&on.dir.to_owned())).delete_message;
                            self.alert.open(&title, &message, tr("Delete"), Some(&icons::TRASH));
                        } else {
                            self.refused_delete_offer();
                        }
                    }
                    _ => {
                        self.clear_swipe();
                        self.begin_share(on.share_artworks(), Some(pill), on.name.to_owned());
                    }
                }
            }
        }
    }

    fn begin_share(&mut self, artworks: Vec<GalleryArtwork>, from: Option<Rect>, group: String) {
        self.sharing = Sharing::capture(
            artworks,
            from,
            group,
            self.thumbnail_refresh,
            std::path::Path::new(&self.store.root()),
            &self.title_rows,
        );
        if self.sharing.is_none() {
            self.share_notice_pending = true;
            // Observe the actual current rows for an explicit retry;
            // refusing to share isn't authorization to normalize order.
            self.refresh_stack_titles();
        }
    }

    fn show_share_notice(&mut self) {
        if self.share_notice_pending
            && self.sharing.is_none()
            && self.pdf_for.is_none()
            && ![&self.alert, &self.restore_alert, &self.refused_alert, &self.pdf_alert, &self.elsewhere_alert]
                .iter()
                .any(|alert| alert.is_visible())
        {
            self.share_notice_pending = false;
            // Unlike self.alert (Delete), this alert's answer changes nothing.
            self.elsewhere_alert.tell(
                tr("Can't share"),
                tr("The selected artwork changed or couldn't be checked. Select it again to share."),
                None,
            );
        }
    }

    fn pdf_share_answered(&mut self, answer: crate::alert::Answer) -> Option<Asked> {
        let share = self.pdf_for.take()?;
        let quality = crate::alert::pdf_jpeg(answer)?;
        // The quality prompt does not authorize a different saved source.
        if !share.still_current() {
            self.share_notice_pending = true;
            return None;
        }
        let Sharing { artworks, sources, group, .. } = share;
        Some(Asked::SharePdf(ReviewedShare { artworks, sources }, quality, group))
    }

    /// Share's formats: beside a swiped artwork's Share, pointing at it, on the side with more
    /// room (the other if that one is too narrow), kept 2 inside the window; or under Select's
    /// Share, centred on it, kept 4 inside. A tap on one shares in it, a tap off closes.
    fn formats(&mut self, ctx: &egui::Context, look: &mut Look, screen: Rect) -> Option<Asked> {
        // A known Gallery refresh validates this operation once; idle frames
        // don't walk its paths. Even without a refresh, dispatch rechecks all
        // selected source receipts, including model-kind inventory.
        if self.sharing.as_ref()?.checked_refresh != self.thumbnail_refresh {
            if !self.sharing.as_ref()?.still_current() {
                self.sharing = None;
                self.share_notice_pending = true;
                return None;
            }
            self.sharing.as_mut()?.checked_refresh = self.thumbnail_refresh;
        }
        let share = self.sharing.as_ref()?;
        let (from, models, count) = (share.from, share.models, share.artworks.len());
        let (width, n) = (FORMATS_WIDTH, SHARE_ROWS.len() as f32);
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
                    || (matches!(format, ShareRow::NativeBackup) && (models || count != 1));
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
        let Some(chosen) = chosen else {
            if close {
                self.sharing = None;
            }
            return None;
        };
        let share = self.sharing.take()?;
        if !share.still_current() {
            self.share_notice_pending = true;
            return None;
        }
        match chosen {
            // Keep the same owner through the later quality choice.
            ShareRow::Still(crate::files::Format::Pdf) => {
                self.pdf_for = Some(share);
                self.pdf_alert.ask(crate::alert::pdf_quality());
                None
            }
            ShareRow::Still(format) => {
                let Sharing { artworks, sources, .. } = share;
                Some(Asked::Share(ReviewedShare { artworks, sources }, format))
            }
            // An animation is made from the first of them. Keep the exact
            // reviewed row through Open Anyway and opening its edit session.
            ShareRow::Animated(format) => {
                let Sharing { artworks, sources, .. } = share;
                let first = ReviewedShare { artworks, sources }.into_artworks().next()?;
                self.end_selecting();
                Some(Asked::ShareAnimated(first, format))
            }
            ShareRow::NativeBackup => {
                let Sharing { artworks, sources, .. } = share;
                ReviewedShare { artworks, sources }.into_artworks().next().map(Asked::NativeBackup)
            }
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

    /// Upgrade only the exact reviewed rows. In particular, neither a
    /// queued duplicate nor selected merge can refresh a reusable pathname
    /// into a new original owner at dispatch.
    fn capture_reviewed_rows(
        &self,
        dirs: Vec<String>,
        review: impl Fn(&str) -> Option<Arc<crate::trash::DeleteObservation>>,
    ) -> Option<Vec<crate::trash::ReviewedGallerySource>> {
        let root = self.store.root();
        dirs.into_iter()
            .map(|dir| {
                let receipt = review(&dir)?;
                let stack = matches!(self.entries.iter().find(|e| entry_dir(e) == dir)?, GalleryEntry::Stack { .. });
                crate::trash::ReviewedGallerySource::capture(std::path::Path::new(&root), dir, stack, receipt)
            })
            .collect()
    }

    /// One batch at a time, so every successful copy is placed beside its
    /// originally reviewed source in the established Gallery order. The
    /// exact strict opener locks live through actual native publication.
    fn duplicate(&mut self, sources: Vec<crate::trash::ReviewedGallerySource>) {
        let (store, (done, duplicating)) = (Arc::clone(&self.store), std::sync::mpsc::channel());
        let locks = self.locks.clone();
        std::thread::spawn(move || {
            let _one = DUPLICATE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let mut result = DuplicateBatchResult::default();
            for source in sources {
                let copy = source
                    .lease(&locks)
                    .ok()
                    .and_then(|_lease| store.duplicate_reviewed(source.path().to_owned(), || source.still_current()));
                if copy.is_some() {
                    result.published += 1;
                } else {
                    result.refused = true;
                }
            }
            let _ = done.send(result);
        });
        self.duplicating.push(duplicating);
    }

    fn refused_duplicate_offer(&mut self) {
        self.clear_picks();
        self.clear_swipe();
        self.refresh_stack_titles();
        self.duplicate_notice_pending = true;
    }

    fn show_duplicate_notice(&mut self) {
        if self.duplicate_notice_pending
            && self.sharing.is_none()
            && self.pdf_for.is_none()
            && ![&self.alert, &self.restore_alert, &self.refused_alert, &self.pdf_alert, &self.elsewhere_alert]
                .iter()
                .any(|alert| alert.is_visible())
        {
            self.duplicate_notice_pending = false;
            self.elsewhere_alert.tell(
                tr("Duplicate"),
                tr("Some items could not be duplicated. Close any open artworks and select the current items again."),
                None,
            );
        }
    }

    /// Report actual completed publications and refusals, never a successful
    /// receipt for an uncreated legacy fallback path or a vanished worker.
    fn duplicated(&mut self, ctx: &egui::Context) {
        let before = self.duplicating.len();
        let mut finished = DuplicateBatchResult::default();
        self.duplicating.retain(|d| match d.try_recv() {
            Ok(result) => {
                finished.published += result.published;
                finished.refused |= result.refused;
                false
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                finished.refused = true;
                false
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => true,
        });
        if self.duplicating.len() < before {
            if finished.published != 0 {
                self.refresh();
            } else {
                self.refresh_stack_titles();
            }
            self.duplicate_notice_pending |= finished.refused;
        }
        if !self.duplicating.is_empty() {
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        }
    }

    /// Advisory lock probe retained only for testing the historical lock
    /// names, not as authority for a production mutation.
    #[cfg(test)]
    fn not_open_elsewhere(&mut self, dirs: Vec<String>, title: &str) -> Vec<String> {
        let (open, free): (Vec<_>, Vec<_>) =
            dirs.into_iter().partition(|dir| crate::held_artwork::open_elsewhere(dir, &self.locks));
        if !open.is_empty() {
            let said = tr("It is open in another Menrva window. Close it there first.");
            self.elsewhere_alert.tell(title, said, None);
        }
        free
    }

    /// The confirmation may only pin the exact listing-time owner from the
    /// user's selection or swipe. A stale member refuses the entire question;
    /// no later path-only recapture can grant consent.
    fn capture_delete(
        &self,
        dirs: Vec<String>,
        review: impl Fn(&str) -> Option<Arc<crate::trash::DeleteObservation>>,
    ) -> Option<Vec<crate::trash::Doomed>> {
        let root = self.store.root();
        dirs.into_iter()
            .map(|dir| {
                let receipt = review(&dir)?;
                let (name, stack) = match self.entries.iter().find(|e| entry_dir(e) == dir)? {
                    GalleryEntry::Artwork { artwork } => (artwork.display_name(), false),
                    GalleryEntry::Stack { name, .. } => (name.clone(), true),
                };
                crate::trash::Doomed::capture_reviewed(std::path::Path::new(&root), dir, name, stack, receipt)
            })
            .collect()
    }

    fn refused_delete_offer(&mut self) {
        self.delete_offer.clear();
        self.deleting = None;
        self.clear_swipe();
        self.picked.clear();
        self.delete_picks.clear();
        self.stack_picks.clear();
        self.more_open = false;
        // Do not repair or normalize the ordering of an uncertain source.
        self.refresh_stack_titles();
        self.elsewhere_alert.tell(
            tr("Couldn't be deleted"),
            tr("Some items changed or couldn't be checked. Select them again before deleting."),
            None,
        );
    }

    #[cfg(test)]
    fn delete(&mut self, dirs: Vec<String>) {
        let approved =
            self.capture_delete(dirs, |dir| self.delete_rows.get(dir).cloned()).expect("current displayed rows"); // i18n: literal — native test fixture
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

/// Describe a known nonnegative age. The source note and clock are checked before this is called.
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
fn earlier_clock() -> Option<u64> {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .and_then(|d| u64::try_from(d.as_millis()).ok())
}

/// Describe only what the actual keeper note establishes, with an independently valid age.
/// A last-saved version before a canvas-wide edit doesn't imply unsaved pre-edit paint.
fn earlier_kept_said(info: menrva_core::PreviousVersionInfo, now_ms: Option<u64>) -> String {
    use menrva_core::PreviousVersionCause;
    let age = match info.age_at(now_ms) {
        Some(ms) => trf("It was kept {0}.", &[("0", &earlier_ago(ms))]),
        None => tr("The time it was kept couldn't be determined.").to_owned(),
    };
    let cause = match info.cause {
        PreviousVersionCause::Opened => tr("This is the saved version from when the artwork was opened."),
        PreviousVersionCause::BeforeCropResize => tr("This is the version last saved before Crop & Resize."),
        PreviousVersionCause::BeforeFlatten => tr("This is the version last saved before Flatten."),
        PreviousVersionCause::BeforeRestore => tr("This is the saved version that an earlier restore replaced."),
        PreviousVersionCause::Unknown => tr("The reason this version was kept couldn't be determined."),
    };
    format!("{age} {cause}")
}

fn restore_said(name: &str, info: menrva_core::PreviousVersionInfo, now_ms: Option<u64>) -> (String, String) {
    let kept = earlier_kept_said(info, now_ms);
    let undo = tr("The version you have now is kept in its place, so restoring again brings it back.");
    (trf("Restore the earlier version of \u{201c}{0}\u{201d}?", &[("0", &name)]), format!("{kept} {undo}"))
}

fn earlier_copy_said(info: menrva_core::PreviousVersionInfo, now_ms: Option<u64>, files: u32) -> String {
    let kept = earlier_kept_said(info, now_ms);
    let copy = trf(
        "A separate editable artwork will be made from {0} verified files. The current artwork and its earlier version stay unchanged. Time-lapse and nested previous versions are not copied. The admitted artwork undo history is preserved.",
        &[("0", &files)],
    );
    format!("{kept} {copy}")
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
/// The actual saved-marker witness distinguishes same-millisecond substitutions
/// even if the displayed title, dimensions and timestamp are unchanged.
fn gallery_cell_id(
    scope: Id,
    root: &str,
    entry: &GalleryEntry,
    revision: Option<&crate::trash::GalleryTitleObservation>,
) -> Id {
    match entry {
        GalleryEntry::Artwork { artwork } => {
            scope.with(("gallery artwork cell", root, artwork.dir.as_str(), artwork.modified_ms, revision))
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
    crate::look::layout_job(ui.painter(), one_line_job(text, size, weight, colour, max_width))
}

fn one_line_job(text: &str, size: f32, weight: Weight, colour: Color32, max_width: f32) -> LayoutJob {
    let mut job = LayoutJob::default();
    let format = TextFormat { font_id: weight.font(size), color: colour, ..Default::default() };
    job.append(text, 0.0, format);
    job.wrap = TextWrapping { max_width, max_rows: 1, break_anywhere: true, overflow_character: Some('\u{2026}') };
    job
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
#[cfg(test)]
#[derive(Debug, Default, PartialEq, Eq)]
struct ThumbnailEvictionWork {
    minimum_candidates: usize,
    sorted_candidates: usize,
    candidate_capacity: usize,
    victim_capacity: usize,
    names_cloned: usize,
    name_bytes: usize,
}

struct ThumbnailCache<T> {
    entries: HashMap<String, CachedThumbnail<T>>,
    bytes: usize,
    #[cfg(test)]
    eviction_work: ThumbnailEvictionWork,
}
impl<T> ThumbnailCache<T> {
    fn new() -> Self {
        Self {
            entries: HashMap::new(),
            bytes: 0,
            #[cfg(test)]
            eviction_work: ThumbnailEvictionWork::default(),
        }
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
        #[cfg(test)]
        let scanned = std::cell::Cell::new(0usize);
        let candidates = self
            .entries
            .iter()
            .filter(|(name, entry)| {
                name.as_str() != dir && !(entry.texture.is_some() && visible_frame == Some(entry.used))
            })
            .map(|(name, entry)| {
                #[cfg(test)]
                scanned.set(scanned.get() + 1);
                (entry.used, name.as_str(), entry.bytes)
            });
        // Usually one victim does it (in particular a full entry-count cache receiving another
        // zero-byte result). The minimum of the same ordered tuples is the first of the old
        // sorted list, without copying every folder name or allocating a list to sort.
        let first = candidates.clone().min();
        #[cfg(test)]
        {
            self.eviction_work.minimum_candidates += scanned.get();
        }
        let Some((_, name, b)) = first else { return false };
        if count - 1 < THUMBNAIL_CACHE_ENTRIES && held.saturating_sub(b) <= THUMBNAIL_CACHE_BYTES - bytes {
            let victim = name.to_owned();
            #[cfg(test)]
            {
                self.eviction_work.names_cloned += 1;
                self.eviction_work.name_bytes += victim.len();
            }
            self.remove(dir);
            self.remove(&victim);
            return true;
        }
        // Several victims: the same deterministic oldest prefix, still a read-only plan. Sort
        // borrowed names and own just the committed prefix after proving that all limits fit.
        let mut oldest: Vec<_> = candidates.collect();
        oldest.sort_unstable();
        #[cfg(test)]
        {
            self.eviction_work.sorted_candidates += oldest.len();
            self.eviction_work.candidate_capacity += oldest.capacity();
        }
        let mut needed = 0;
        for &(_, _, b) in &oldest {
            if count < THUMBNAIL_CACHE_ENTRIES && held <= THUMBNAIL_CACHE_BYTES - bytes {
                break;
            }
            held = held.saturating_sub(b);
            count -= 1;
            needed += 1;
        }
        if count >= THUMBNAIL_CACHE_ENTRIES || held > THUMBNAIL_CACHE_BYTES - bytes {
            return false;
        }
        let victims: Vec<_> = oldest.into_iter().take(needed).map(|(_, name, _)| name.to_owned()).collect();
        #[cfg(test)]
        {
            self.eviction_work.victim_capacity += victims.capacity();
            self.eviction_work.names_cloned += victims.len();
            self.eviction_work.name_bytes += victims.iter().map(String::len).sum::<usize>();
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

#[cfg(test)]
std::thread_local! {
    // Actual guarded open attempts (all, thumbnail.png), local to each native test.
    static PREVIEW_OPEN_COUNTS: std::cell::Cell<(usize,usize)> = const { std::cell::Cell::new((0,0)) };
}

pub(crate) fn open_preview_source(path: &std::path::Path, directory: bool) -> Option<std::fs::File> {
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
    #[cfg(test)]
    PREVIEW_OPEN_COUNTS.with(|count| {
        let (all, thumbnail) = count.get();
        count.set((all + 1, thumbnail + usize::from(path.file_name().is_some_and(|n| n == "thumbnail.png"))));
    });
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

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct ThumbnailFileStamp {
    len: u64,
    modified: std::time::SystemTime,
    key: ThumbnailIdentity,
    changed: (i64, i64),
}
impl ThumbnailFileStamp {
    pub(crate) fn opened(file: &std::fs::File) -> Option<Self> {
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
    pub(crate) fn path(path: &std::path::Path) -> Option<Self> {
        Self::opened(&open_preview_source(path, false)?)
    }

    /// Compact listing-time marker evidence on Unix. The native listing brackets
    /// its actual read with this observation; later Delete holds directory pins.
    #[cfg(unix)]
    pub(crate) fn named_metadata(meta: std::fs::Metadata) -> Option<Self> {
        use std::os::unix::fs::MetadataExt as _;
        if !meta.is_file() || meta.ino() == 0 {
            return None;
        }
        Some(Self {
            len: meta.len(),
            modified: meta.modified().ok()?,
            key: (meta.dev(), u128::from(meta.ino()).to_le_bytes()),
            changed: (meta.ctime(), meta.ctime_nsec()),
        })
    }
    fn gallery_time(&self) -> i64 {
        self.modified.duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PreviewOwner {
    folder: ThumbnailIdentity,
    parent: ThumbnailIdentity,
    document: ThumbnailFileStamp,
}
impl PreviewOwner {
    pub(crate) fn observe(dir: &str, modified: i64) -> Option<Self> {
        let path = std::path::Path::new(dir);
        let folder = preview_source_key(&open_preview_source(path, true)?)?.0;
        let parent = preview_source_key(&open_preview_source(path.parent()?, true)?)?.0;
        let document = ThumbnailFileStamp::path(&path.join("artwork.json"))?;
        if document.gallery_time() != modified {
            return None;
        }
        Some(Self { folder, parent, document })
    }
    pub(crate) fn still_current(&self, dir: &str, modified: i64) -> bool {
        Self::observe(dir, modified).as_ref() == Some(self)
    }
}

/// Saved source identity plus directory membership revision (the model marker
/// can be added or removed without touching artwork.json). This is an exact
/// Gallery admission witness, not an atomic lock through later file dialogs.
#[derive(Debug, PartialEq, Eq)]
struct ShareSourceStamp {
    owner: PreviewOwner,
    directory_changed: (i64, i64),
    directory_modified: std::time::SystemTime,
}

impl ShareSourceStamp {
    fn observe(artwork: &GalleryArtwork) -> Option<Self> {
        let path = std::path::Path::new(&artwork.dir);
        let directory = open_preview_source(path, true)?;
        let (folder, directory_changed) = preview_source_key(&directory)?;
        let directory_modified = directory.metadata().ok()?.modified().ok()?;
        let parent = preview_source_key(&open_preview_source(path.parent()?, true)?)?.0;
        let document = ThumbnailFileStamp::path(&path.join("artwork.json"))?;
        if document.gallery_time() != artwork.modified_ms {
            return None;
        }
        Some(Self { owner: PreviewOwner { folder, parent, document }, directory_changed, directory_modified })
    }
}

#[derive(Debug, PartialEq, Eq)]
struct ShareSourceReceipt {
    stamp: ShareSourceStamp,
    model: bool,
}

#[cfg(test)]
std::thread_local! {
    static SHARE_SOURCE_CHECKS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

impl ShareSourceReceipt {
    fn observe(artwork: &GalleryArtwork) -> Option<Self> {
        #[cfg(test)]
        SHARE_SOURCE_CHECKS.with(|checks| checks.set(checks.get() + 1));
        let before = ShareSourceStamp::observe(artwork)?;
        let model = menrva_core::gallery_share_model_kind(std::path::Path::new(&artwork.dir)).ok()?;
        let after = ShareSourceStamp::observe(artwork)?;
        (before == after).then_some(Self { stamp: before, model })
    }

    fn still_current(&self, artwork: &GalleryArtwork) -> bool {
        Self::observe(artwork).as_ref() == Some(self)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ThumbnailObservation {
    owner: PreviewOwner,
    // None is the stable absence of a regular readable thumbnail source,
    // including a path refused for not being a regular file.
    source: Option<ThumbnailFileStamp>,
}
// The worker may immediately consume the guarded read handle that supplied
// its source stamp. Never retain the handle in a cached or mailbox receipt.
struct ThumbnailInput {
    observation: ThumbnailObservation,
    file: Option<std::fs::File>,
}
impl ThumbnailObservation {
    fn capture(dir: &str, modified: i64) -> Option<ThumbnailInput> {
        let root = std::path::Path::new(dir);
        let owner = PreviewOwner::observe(dir, modified)?;
        let path = root.join("thumbnail.png");
        let (source, file) = match std::fs::symlink_metadata(&path) {
            Ok(meta) if meta.file_type().is_file() => {
                let file = open_preview_source(&path, false)?;
                (Some(ThumbnailFileStamp::opened(&file)?), Some(file))
            }
            Ok(_) => (None, None),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (None, None),
            // Permission failure/unavailable filesystem metadata is not
            // evidence of a stable missing thumbnail.
            Err(_) => return None,
        };
        Some(ThumbnailInput { observation: Self { owner, source }, file })
    }
    fn observe(dir: &str, modified: i64) -> Option<Self> {
        Some(Self::capture(dir, modified)?.observation)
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
fn read_thumbnail_observed(
    dir: &str,
    modified: i64,
    hint: Option<&ThumbnailObservation>,
    decode: &impl Fn(std::fs::File) -> Result<Option<egui::ColorImage>, ()>,
) -> ThumbnailRead {
    // One initial observation for both a cache hit and a cold/changed source.
    // The exact captured read handle is consumed only on the decode path.
    let Some(ThumbnailInput { observation, file }) = ThumbnailObservation::capture(dir, modified) else {
        return ThumbnailRead::Retry;
    };
    if hint == Some(&observation) {
        return ThumbnailRead::Unchanged { observation };
    }
    let image = match observation.source.as_ref() {
        Some(source) if source.len <= 128 << 20 => {
            let Some(file) = file else { return ThumbnailRead::Retry };
            // The file's contents can still change after open. Verify the
            // captured inode immediately before decoding and re-observe the
            // current owner/name after decoding, as well as at admission.
            let actual = ThumbnailFileStamp::opened(&file);
            if actual.as_ref() != Some(source) {
                return ThumbnailRead::Retry;
            }
            match decode(file) {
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
    let (prefix, rest) = encoded.split_at_mut_checked(header.len()).ok_or(())?;
    prefix.copy_from_slice(&header);
    file.read_exact(rest).map_err(|_| ())?;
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
fn read_thumbnail_request(
    request: &ThumbnailRequest,
    decode: &impl Fn(std::fs::File) -> Result<Option<egui::ColorImage>, ()>,
) -> ThumbnailRead {
    read_thumbnail_observed(&request.dir, request.modified, request.hint.as_ref(), decode)
}

/// A native drag's optional image comes from the same bounded,
/// receipt-checked Gallery thumbnail reader, inside its source worker.
/// Never look up a reusable artwork pathname after the completed export.
pub(crate) fn drag_thumbnail(artwork: &GalleryArtwork) -> Option<egui::ColorImage> {
    let (image, _) = read_thumbnail_observed(&artwork.dir, artwork.modified_ms, None, &decode_gallery_thumbnail)
        .current(&artwork.dir, artwork.modified_ms)
        .ok()?;
    image
}

#[cfg(test)]
fn read_gallery_thumbnail(dir: &str, modified: i64) -> ThumbnailRead {
    read_thumbnail_observed(dir, modified, None, &decode_gallery_thumbnail)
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
        Self::with_read(|request| read_thumbnail_request(request, &decode_gallery_thumbnail)).0
    }
    fn with_read(
        read_one: impl Fn(&ThumbnailRequest) -> ThumbnailRead + Send + 'static,
    ) -> (Self, Option<std::thread::JoinHandle<()>>) {
        let (asks, asked) = std::sync::mpsc::sync_channel::<ThumbnailRequest>(THUMBNAIL_REQUESTS);
        let (send, read) = std::sync::mpsc::sync_channel(1);
        let worker = std::thread::Builder::new()
            .name("thumbnails".into())
            .spawn(move || {
                for request in asked {
                    let read = read_one(&request);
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

    // The former eviction routine, with counts of the actual allocations/copies it requests.
    // It is compiled only into the same-artifact comparison fixture.
    fn former_thumbnail_room<T>(
        cache: &mut ThumbnailCache<T>,
        dir: &str,
        bytes: usize,
        visible_frame: Option<u64>,
    ) -> (bool, ThumbnailEvictionWork) {
        let mut work = ThumbnailEvictionWork::default();
        if bytes > THUMBNAIL_CACHE_BYTES {
            return (false, work);
        }
        let mut held = cache.bytes.saturating_sub(cache.entries.get(dir).map_or(0, |e| e.bytes));
        let mut count = cache.entries.len() - (cache.entries.contains_key(dir) as usize);
        if count < THUMBNAIL_CACHE_ENTRIES && held <= THUMBNAIL_CACHE_BYTES - bytes {
            cache.remove(dir);
            return (true, work);
        }
        let mut oldest: Vec<_> = cache
            .entries
            .iter()
            .filter(|(name, entry)| {
                name.as_str() != dir && !(entry.texture.is_some() && visible_frame == Some(entry.used))
            })
            .map(|(name, entry)| (entry.used, name.clone(), entry.bytes))
            .collect();
        work.sorted_candidates = oldest.len();
        work.candidate_capacity = oldest.capacity();
        work.names_cloned = oldest.len();
        work.name_bytes = oldest.iter().map(|(_, name, _)| name.len()).sum();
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
        work.victim_capacity = victims.capacity();
        if count >= THUMBNAIL_CACHE_ENTRIES || held > THUMBNAIL_CACHE_BYTES - bytes {
            return (false, work);
        }
        cache.remove(dir);
        for name in victims {
            cache.remove(&name);
        }
        (true, work)
    }

    fn same_thumbnail_cache(a: &ThumbnailCache<u32>, b: &ThumbnailCache<u32>) {
        assert_eq!(a.bytes, b.bytes);
        assert_eq!(a.entries.len(), b.entries.len());
        for (name, x) in &a.entries {
            let y = b.entries.get(name).unwrap_or_else(|| panic!("different eviction victim: {name}"));
            assert_eq!((x.modified, x.texture, x.bytes, x.used), (y.modified, y.texture, y.bytes, y.used));
            assert_eq!(x.retry.map(|r| (r.modified, r.due)), y.retry.map(|r| (r.modified, r.due)));
            assert_eq!(x.observation, y.observation);
            assert_eq!(x.checked_refresh, y.checked_refresh);
        }
    }

    #[test]
    fn native_gallery_thumbnail_single_victim_avoids_candidate_name_copies_and_sort() {
        let now = Instant::now();
        let name = |i| format!("gallery/folder-{i:04}-文-é");
        let seed = || {
            let mut cache = ThumbnailCache::<u32>::new();
            for i in 0..THUMBNAIL_CACHE_ENTRIES {
                let positive = i % 2 != 0;
                let used = if i < 3 { 0 } else { 4 };
                cache.insert(name(i), i as i64, positive.then_some(i as u32), if positive { 16 } else { 0 }, used);
                cache.entries.get_mut(&name(i)).unwrap().checked_refresh = 2 + i as u64;
            }
            // A pending negative is still a valid count-bound victim, even if its used frame is
            // the protected frame; a real texture used in that frame cannot be evicted.
            cache.defer(&name(0), -1, now, 0);
            assert_eq!(cache.entries.len(), THUMBNAIL_CACHE_ENTRIES);
            cache
        };
        let mut old = seed();
        let mut new = seed();
        same_thumbnail_cache(&old, &new);
        let (was, former_work) = former_thumbnail_room(&mut old, "incoming", 0, Some(0));
        assert!(was && new.room_for_protected("incoming", 0, Some(0)));
        let work = std::mem::take(&mut new.eviction_work);
        let eligible = THUMBNAIL_CACHE_ENTRIES - 1;
        assert_eq!(former_work.sorted_candidates, eligible);
        assert_eq!(former_work.names_cloned, eligible);
        assert!(former_work.candidate_capacity >= eligible && former_work.victim_capacity >= 1);
        assert_eq!(work.minimum_candidates, eligible);
        assert_eq!((work.sorted_candidates, work.candidate_capacity, work.victim_capacity), (0, 0, 0));
        assert_eq!((work.names_cloned, work.name_bytes), (1, name(0).len()));
        assert!(former_work.name_bytes > work.name_bytes);
        assert!(!new.entries.contains_key(&name(0)), "same used-frame tie broken by exact folder bytes");
        assert_eq!(new.entries[&name(1)].texture, Some(1), "prior visible positive kept");
        assert!(new.entries.contains_key(&name(2)), "next tied negative remains");
        same_thumbnail_cache(&old, &new);
        for cache in [&mut old, &mut new] {
            cache.insert("incoming".into(), 7, None, 0, 9);
        }

        // Warm saturated entry-count admissions. The actual production minimum path never makes
        // either former heap vector. Keep source counters rather than a wall-clock threshold.
        let (mut before_copies, mut after_copies, mut before_bytes, mut after_bytes) = (0, 0, 0, 0);
        for i in 0..128 {
            let incoming = format!("new/negative-{i:04}");
            let (ok, before) = former_thumbnail_room(&mut old, &incoming, 0, Some(0));
            assert!(ok && new.room_for_protected(&incoming, 0, Some(0)));
            let after = std::mem::take(&mut new.eviction_work);
            assert_eq!((before.names_cloned, before.sorted_candidates), (eligible, eligible));
            assert_eq!((after.names_cloned, after.minimum_candidates), (1, eligible));
            assert_eq!((after.sorted_candidates, after.candidate_capacity, after.victim_capacity), (0, 0, 0));
            before_copies += before.names_cloned;
            after_copies += after.names_cloned;
            before_bytes += before.name_bytes;
            after_bytes += after.name_bytes;
            for cache in [&mut old, &mut new] {
                cache.insert(incoming.clone(), 8, None, 0, 10 + i);
            }
            same_thumbnail_cache(&old, &new);
        }
        assert_eq!((before_copies, after_copies), (128 * eligible, 128));
        assert!(before_bytes > after_bytes);
        println!(
            "NATIVE GALLERY SINGLE EVICTION: source-owned names {before_copies}/{after_copies}, copied UTF-8 bytes {before_bytes}/{after_bytes}, 128 admissions"
        );
    }

    #[test]
    fn native_gallery_thumbnail_eviction_keeps_ordered_prefix_and_atomic_refusal() {
        let now = Instant::now();
        let seed = |all_protected, negatives| {
            let mut cache = ThumbnailCache::<u32>::new();
            for i in 0..(THUMBNAIL_CACHE_BYTES / THUMBNAIL_MAX_BYTES) {
                let used = if i == 0 || all_protected { 7 } else { 1 };
                cache.insert(format!("positive-{i:02}"), i as i64, Some(i as u32), THUMBNAIL_MAX_BYTES, used);
            }
            if negatives {
                cache.insert("a/negative".into(), 7, None, 0, 0);
                cache.insert("ä/negative".into(), 8, None, 0, 0);
                cache.defer("a/negative", 10, now, 0);
                cache.entries.get_mut("ä/negative").unwrap().checked_refresh = 17;
            }
            assert_eq!(cache.bytes, THUMBNAIL_CACHE_BYTES);
            cache
        };
        // Byte shortage: the old ordered prefix includes two zero-byte candidates even though
        // skipping them would be possible. The replacement preserves that exact policy.
        let mut old = seed(false, true);
        let mut new = seed(false, true);
        let (ok, before) = former_thumbnail_room(&mut old, "incoming", THUMBNAIL_MAX_BYTES, Some(7));
        assert!(ok && new.room_for_protected("incoming", THUMBNAIL_MAX_BYTES, Some(7)));
        same_thumbnail_cache(&old, &new);
        let work = std::mem::take(&mut new.eviction_work);
        assert_eq!(work.minimum_candidates, before.sorted_candidates);
        assert_eq!(work.sorted_candidates, before.sorted_candidates);
        assert_eq!(work.names_cloned, 3);
        assert_eq!(work.name_bytes, "a/negative".len() + "ä/negative".len() + "positive-01".len());
        assert!(work.candidate_capacity >= work.sorted_candidates && work.victim_capacity >= 3);
        for victim in ["a/negative", "ä/negative", "positive-01"] {
            assert!(!new.entries.contains_key(victim), "{victim}");
        }
        assert!(new.entries.contains_key("positive-00") && new.entries.contains_key("positive-02"));
        assert_eq!(new.bytes + THUMBNAIL_MAX_BYTES, THUMBNAIL_CACHE_BYTES);

        // A byte-bound single victim with spare entry capacity also avoids both vectors.
        let mut old = seed(false, false);
        let mut new = seed(false, false);
        assert!(former_thumbnail_room(&mut old, "incoming", THUMBNAIL_MAX_BYTES, Some(7)).0);
        assert!(new.room_for_protected("incoming", THUMBNAIL_MAX_BYTES, Some(7)));
        same_thumbnail_cache(&old, &new);
        let work = std::mem::take(&mut new.eviction_work);
        assert_eq!((work.names_cloned, work.candidate_capacity, work.victim_capacity), (1, 0, 0));
        assert!(!new.entries.contains_key("positive-01"));

        // All actual texture bytes protected. The only eligible other name is negative. A
        // refused replacement must keep the incoming old negative/retry and every other entry.
        let mut old = seed(true, true);
        let mut new = seed(true, true);
        let (ok, former_work) = former_thumbnail_room(&mut old, "a/negative", THUMBNAIL_MAX_BYTES, Some(7));
        assert!(!ok && !new.room_for_protected("a/negative", THUMBNAIL_MAX_BYTES, Some(7)));
        same_thumbnail_cache(&old, &new);
        same_thumbnail_cache(&new, &seed(true, true));
        assert_eq!(former_work.names_cloned, 1);
        let work = std::mem::take(&mut new.eviction_work);
        assert_eq!((work.minimum_candidates, work.sorted_candidates, work.names_cloned, work.name_bytes), (1, 1, 0, 0));
        assert_eq!(new.request_state("a/negative", 10, now, 0), (true, Some(THUMBNAIL_RETRY)));
        // Oversize refusal and the replacement's own protected bytes are unchanged.
        assert!(!new.room_for_protected("positive-00", THUMBNAIL_CACHE_BYTES + 1, Some(7)));
        assert!(!former_thumbnail_room(&mut old, "positive-00", THUMBNAIL_CACHE_BYTES + 1, Some(7)).0);
        assert!(new.room_for_protected("positive-00", THUMBNAIL_MAX_BYTES, Some(7)));
        assert!(former_thumbnail_room(&mut old, "positive-00", THUMBNAIL_MAX_BYTES, Some(7)).0);
        same_thumbnail_cache(&old, &new);
        assert_eq!(new.eviction_work, ThumbnailEvictionWork::default());

        // Bounded diverse exact comparisons: varying count/byte pressure, UTF-8 ties, target
        // replacements, and protected frames. Seed separate HashMaps to vary traversal order.
        let mut state = 0x8ad5_9c47_482d_1257u64;
        let next = |state: &mut u64| {
            *state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            (*state >> 32) as usize
        };
        for trial in 0..128 {
            let mut old = ThumbnailCache::<u32>::new();
            let mut new = ThumbnailCache::<u32>::new();
            let count = next(&mut state) % (THUMBNAIL_CACHE_ENTRIES + 1);
            // Include full count cases independent of the otherwise uniformly distributed count.
            let count = if trial % 4 == 0 { THUMBNAIL_CACHE_ENTRIES } else { count };
            let mut remaining = THUMBNAIL_CACHE_BYTES;
            let mut names = Vec::new();
            for i in 0..count {
                let name = format!("row-{i:03}-{}", if i % 2 == 0 { "文" } else { "é" });
                let bytes = if i % 3 == 0 { 0 } else { (next(&mut state) % (THUMBNAIL_MAX_BYTES + 1)).min(remaining) };
                remaining -= bytes;
                let used = (next(&mut state) % 7) as u64;
                for cache in [&mut old, &mut new] {
                    cache.insert(name.clone(), i as i64, (bytes != 0).then_some(i as u32), bytes, used);
                    if i % 5 == 0 {
                        cache.defer(&name, -7, now, used);
                    }
                }
                names.push(name);
            }
            let target = if trial % 3 == 0 && !names.is_empty() {
                names[next(&mut state) % names.len()].clone()
            } else {
                "new-result".to_owned()
            };
            let bytes =
                if trial % 7 == 0 { THUMBNAIL_CACHE_BYTES + 1 } else { next(&mut state) % (THUMBNAIL_MAX_BYTES + 1) };
            let visible = (trial % 3 != 1).then_some((next(&mut state) % 7) as u64);
            let (ok, _) = former_thumbnail_room(&mut old, &target, bytes, visible);
            assert_eq!(new.room_for_protected(&target, bytes, visible), ok, "admission {trial}");
            same_thumbnail_cache(&old, &new);
            if ok {
                for cache in [&mut old, &mut new] {
                    cache.insert(target.clone(), 99, (bytes != 0).then_some(999), bytes, 11);
                    assert!(cache.entries.len() <= THUMBNAIL_CACHE_ENTRIES && cache.bytes <= THUMBNAIL_CACHE_BYTES);
                }
                same_thumbnail_cache(&old, &new);
            }
        }
    }

    #[test]
    fn native_gallery_thumbnail_single_eviction_retires_only_the_actual_old_texture() {
        let ctx = egui::Context::default();
        let crisp =
            egui::TextureOptions { magnification: egui::TextureFilter::Nearest, ..egui::TextureOptions::LINEAR };
        let make = |name: &str, pixel: [u8; 4]| {
            ctx.load_texture(name, egui::ColorImage::from_rgba_unmultiplied([1, 1], &pixel), crisp)
        };
        let mut cache = ThumbnailCache::<TextureHandle>::new();
        let old = make("old", [255, 0, 0, 255]);
        let old_id = old.id();
        let visible = make("visible", [0, 255, 0, 255]);
        let visible_id = visible.id();
        cache.insert("old".into(), 1, Some(old), 4, 1);
        cache.insert("visible".into(), 2, Some(visible), 4, 0);
        for i in 0..(THUMBNAIL_CACHE_ENTRIES - 2) {
            cache.insert(format!("negative-{i:03}"), 3, None, 0, 5);
        }
        let mut first = ctx.clone().run_ui(egui::RawInput::default(), |_| {});
        // This fixture observes the actual texture commands without a screen painter.
        let first_uploads = std::mem::take(&mut first.textures_delta.set);
        let first_frees = std::mem::take(&mut first.textures_delta.free);
        assert!(first.textures_delta.is_empty());
        assert!(first_uploads.contains_key(&old_id));
        assert!(first_uploads.contains_key(&visible_id));
        for (id, color) in [(old_id, Color32::RED), (visible_id, Color32::GREEN)] {
            assert!(!first_frees.contains(&id));
            let deltas = &first_uploads[&id];
            assert_eq!(deltas.len(), 1);
            assert!(deltas[0].is_whole());
            assert_eq!(deltas[0].options, crisp);
            let egui::ImageData::Color(image) = &deltas[0].image;
            assert_eq!(image.size, [1, 1]);
            assert_eq!(image.pixels, [color]);
        }
        assert!(cache.room_for_protected("incoming", 4, Some(0)));
        let incoming = make("incoming", [0, 0, 255, 255]);
        let incoming_id = incoming.id();
        cache.insert("incoming".into(), 4, Some(incoming), 4, 2);
        let mut next = ctx.clone().run_ui(egui::RawInput::default(), |_| {});
        let next_uploads = std::mem::take(&mut next.textures_delta.set);
        let next_frees = std::mem::take(&mut next.textures_delta.free);
        assert!(next.textures_delta.is_empty());
        assert!(next_frees.contains(&old_id));
        assert!(!next_frees.contains(&visible_id));
        assert!(!next_uploads.contains_key(&visible_id));
        let deltas = &next_uploads[&incoming_id];
        assert_eq!(deltas.len(), 1);
        assert!(deltas[0].is_whole());
        assert_eq!(deltas[0].options, crisp);
        let egui::ImageData::Color(image) = &deltas[0].image;
        assert_eq!(image.size, [1, 1]);
        assert_eq!(image.pixels, [Color32::BLUE]);
        assert_eq!(cache.entries["visible"].texture.as_ref().unwrap().id(), visible_id);
        assert!(!cache.entries.contains_key("old"));
        assert_eq!(cache.entries.len(), THUMBNAIL_CACHE_ENTRIES);
        assert_eq!(cache.bytes, 8);
        assert_eq!(cache.entries.values().filter(|e| e.texture.is_none()).count(), THUMBNAIL_CACHE_ENTRIES - 2);
    }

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
        let unchanged = read_thumbnail_request(&request, &|_| panic!("unchanged negative must not decode"));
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
        let rechecked = read_thumbnail_request(&request, &decode_gallery_thumbnail);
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
        let hit = read_thumbnail_request(&request, &|_| panic!("unchanged positive must not decode"));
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
        let replacement = read_thumbnail_request(&request, &decode_gallery_thumbnail);
        let (image, owner) = replacement.current(&root, when).unwrap();
        assert_eq!(image.unwrap().pixels, [Color32::from_rgba_unmultiplied(0, 255, 0, 255)]);
        assert_ne!(owner, observed);
        assert!(!cache.unchanged_observation(&root, when, &owner, 3));
        fs::remove_dir_all(parent).unwrap();
    }

    #[test]
    fn thumbnail_worker_reuses_guarded_capture_and_preserves_every_mailbox_check() {
        use std::cell::Cell;
        use std::fs;
        let parent = std::env::temp_dir().join(format!(
            "menrva-thumb-open-count-{}-{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        fs::create_dir(&parent).unwrap();
        struct Clean(std::path::PathBuf);
        impl Drop for Clean {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let _clean = Clean(parent.clone());
        let art = parent.join("art");
        fs::create_dir(&art).unwrap();
        let doc = art.join("artwork.json");
        let document = br#"{"name":"count exact reads","document":{"width":2,"height":1}}"#;
        fs::write(&doc, document).unwrap();
        let when = ThumbnailFileStamp::path(&doc).unwrap().gallery_time();
        let path = art.join("thumbnail.png");
        let put = |path: &std::path::Path, rgba: &[u8]| {
            let mut e = png::Encoder::new(fs::File::create(path).unwrap(), 2, 1);
            e.set_color(png::ColorType::Rgba);
            e.set_depth(png::BitDepth::Eight);
            let mut w = e.write_header().unwrap();
            w.write_image_data(rgba).unwrap();
            w.finish().unwrap();
        };
        let red = [255, 0, 0, 255, 41, 22, 13, 67];
        let blue = [0, 0, 255, 255, 17, 59, 91, 233];
        let green = [0, 255, 0, 255, 48, 12, 25, 177];
        put(&path, &red);
        let dir = art.to_string_lossy().into_owned();
        let request = |hint| ThumbnailRequest { dir: dir.clone(), modified: when, token: 1, refresh: 1, hint };
        let reset = || PREVIEW_OPEN_COUNTS.with(|c| c.set((0, 0)));
        let counts = || PREVIEW_OPEN_COUNTS.with(|c| c.get());
        let decodes = Cell::new(0);
        let decode = |file| {
            decodes.set(decodes.get() + 1);
            decode_gallery_thumbnail(file)
        };
        reset();
        let (red_image, red_observation) = read_thumbnail_request(&request(None), &decode).current(&dir, when).unwrap();
        assert_eq!(red_image.unwrap().pixels, egui::ColorImage::from_rgba_unmultiplied([2, 1], &red).pixels);
        assert_eq!(decodes.get(), 1);
        // Each complete observation opens folder, parent, document and PNG.
        // Initial + post-decode + mailbox = 12 guarded opens, versus 13
        // in the old worker (the extra PNG reopen).
        assert_eq!(counts(), (12, 3));
        reset();
        let hit = read_thumbnail_request(&request(Some(red_observation.clone())), &decode);
        assert!(matches!(&hit, ThumbnailRead::Unchanged { .. }));
        assert_eq!(hit.current(&dir, when).unwrap().1, red_observation);
        assert_eq!(decodes.get(), 1);
        assert_eq!(counts(), (8, 2)); // unchanged cache hit still requires two observations

        // Changed source with the same document time: the old worker did
        // 17 guarded opens (hint miss, cold read, PNG reopen, two checks).
        fs::rename(&path, art.join("red.png")).unwrap();
        put(&path, &blue);
        reset();
        let (image, blue_observation) =
            read_thumbnail_request(&request(Some(red_observation)), &decode).current(&dir, when).unwrap();
        assert_eq!(image.unwrap().pixels, egui::ColorImage::from_rgba_unmultiplied([2, 1], &blue).pixels);
        assert_eq!(decodes.get(), 2);
        assert_eq!(counts(), (12, 3));

        // Replace the current pathname while the older captured handle is
        // being consumed. Its bytes remain the older exact PNG, and neither
        // that decoded image nor a negative can be published for the new name.
        let stale = read_thumbnail_request(&request(None), &|file| {
            fs::rename(&path, art.join("blue.png")).unwrap();
            put(&path, &green);
            let image = decode_gallery_thumbnail(file)?;
            assert_eq!(image.as_ref().unwrap().pixels, egui::ColorImage::from_rgba_unmultiplied([2, 1], &blue).pixels);
            Ok(image)
        });
        assert!(matches!(stale, ThumbnailRead::Retry));
        let (image, green_observation) =
            read_thumbnail_request(&request(Some(blue_observation)), &decode).current(&dir, when).unwrap();
        assert_eq!(image.unwrap().pixels, egui::ColorImage::from_rgba_unmultiplied([2, 1], &green).pixels);
        assert_eq!(decodes.get(), 3);
        // If a source changes after the worker check but before the UI
        // mailbox is admitted, the separately checked observation still refuses.
        let pending = read_thumbnail_request(&request(Some(green_observation)), &decode);
        fs::remove_file(&path).unwrap();
        assert!(pending.current(&dir, when).is_err());
        reset();
        let (none, absent) = read_thumbnail_request(&request(None), &decode).current(&dir, when).unwrap();
        assert!(none.is_none());
        assert_eq!(counts(), (9, 0));
        reset();
        let hit = read_thumbnail_request(&request(Some(absent)), &decode);
        assert!(matches!(&hit, ThumbnailRead::Unchanged { .. }));
        assert!(hit.current(&dir, when).unwrap().0.is_none());
        assert_eq!(counts(), (6, 0));
        assert_eq!(decodes.get(), 3);
        assert_eq!(fs::read(&doc).unwrap().as_slice(), document);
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
        let (reader, worker) = ThumbnailReader::with_read(move |_| {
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
    /// The exact recorded cause and time determine what the native question says. Unknown/future
    /// dates must not turn into an epoch age or "just now"; the historical undo explanation stays.
    #[test]
    fn the_earlier_version_is_offered_with_actual_cause_and_optional_valid_age() {
        use menrva_core::{PreviousVersionCause as Cause, PreviousVersionInfo as Info};
        let now = 1_800_000_000_000;
        let said = |cause, ms| super::restore_said("Sketch", Info { cause, kept_ms: ms }, Some(now));
        assert_eq!(said(Cause::Opened, Some(now)).0, "Restore the earlier version of \u{201c}Sketch\u{201d}?");
        for (ms, ago) in [
            (0, "just now"),
            (59_999, "just now"),
            (60_000, "a minute ago"),
            (119_999, "a minute ago"),
            (120_000, "2 minutes ago"),
            (25 * 60_000, "25 minutes ago"),
            (3_599_999, "59 minutes ago"),
            (3_600_000, "an hour ago"),
            (7_199_999, "an hour ago"),
            (7_200_000, "2 hours ago"),
            (48 * 3_600_000 - 1, "47 hours ago"),
            (48 * 3_600_000, "2 days ago"),
            (3 * 86_400_000, "3 days ago"),
        ] {
            let message = said(Cause::Opened, Some(now - ms)).1;
            assert!(message.starts_with(&format!("It was kept {ago}.")), "{ms}: {message}");
            assert!(message.contains("saved version from when the artwork was opened"));
            assert!(message.contains("restoring again brings it back"), "{message}");
        }
        for (cause, expected) in [
            (Cause::Opened, "saved version from when the artwork was opened"),
            (Cause::BeforeCropResize, "version last saved before Crop & Resize"),
            (Cause::BeforeFlatten, "version last saved before Flatten"),
            (Cause::BeforeRestore, "saved version that an earlier restore replaced"),
            (Cause::Unknown, "reason this version was kept couldn't be determined"),
        ] {
            let good = said(cause, Some(now - 75_000)).1;
            assert!(good.contains(expected) && good.starts_with("It was kept a minute ago."));
            for ms in [None, Some(0), Some(now + 1), Some(u64::MAX)] {
                let message = said(cause, ms).1;
                assert!(message.starts_with("The time it was kept couldn't be determined."));
                assert!(message.contains(expected));
                assert!(!message.contains("just now") && !message.contains("days ago"));
                assert!(message.contains("restoring again brings it back"));
            }
        }
        let no_clock = super::earlier_kept_said(Info { cause: Cause::BeforeFlatten, kept_ms: Some(1) }, None);
        assert!(no_clock.contains("time it was kept couldn't be determined"));
        assert!(no_clock.contains("version last saved before Flatten"));
        let copied =
            super::earlier_copy_said(Info { cause: Cause::BeforeRestore, kept_ms: Some(now + 1) }, Some(now), 7);
        assert!(copied.contains("time it was kept couldn't be determined"));
        assert!(copied.contains("saved version that an earlier restore replaced"));
        assert!(copied.contains("7 verified files"));
        assert!(copied.contains("current artwork and its earlier version stay unchanged"));
        assert!(!copied.contains("restoring again brings it back"));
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
            gallery_cell_id(Id::unique("test"), "root A", b_entry, None),
            gallery_cell_id(Id::unique("test"), "root B", b_entry, None)
        );
        shown.ctx.memory_mut(|m| m.request_focus(b_id));
        let enter = || key_tap(egui::Key::Enter, egui::Modifiers::NONE);
        assert!(matches!(shown.frame(enter()), Some(Asked::Open(source)) if source.path() == b));

        // A current result reordered B; the owner follows B, not its old row index.
        store.move_entry(b.clone(), 0, None);
        shown.gallery.refresh();
        assert_eq!(entry_dir(&shown.gallery.entries[0]), b);
        assert!(matches!(shown.frame(enter()), Some(Asked::Open(source)) if source.path() == b));
        assert_eq!(shown.gallery.cell_widget_ids[&b], b_id);

        store.move_entry(b.clone(), 1, None);
        shown.gallery.refresh();
        assert_eq!(entry_dir(&shown.gallery.entries[1]), b);
        assert!(matches!(shown.frame(enter()), Some(Asked::Open(source)) if source.path() == b));

        // Alt+Enter is the existing fullscreen chord on non-Mac platforms, never a
        // second invitation to open the currently focused artwork.
        if !cfg!(target_os = "macos") {
            let alt = egui::Modifiers { alt: true, ..egui::Modifiers::NONE };
            assert!(shown.frame(key_tap(egui::Key::Enter, alt)).is_none());
            assert!(matches!(shown.frame(enter()), Some(Asked::Open(source)) if source.path() == b));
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
        assert!(matches!(shown.frame(enter()), Some(Asked::Open(source)) if source.path() == c));

        // A real new saved owner at the same path, with the same title,
        // dimensions, exact original bytes and preserved modified time.
        let doc = std::path::Path::new(&c).join("artwork.json");
        let bytes = std::fs::read(&doc).unwrap();
        let modified = std::fs::metadata(&doc).unwrap().modified().unwrap();
        let displayed = store.published_artwork_at(&c).unwrap();
        let replace = |retained: &str| {
            std::fs::rename(&doc, root.0.join(retained)).unwrap();
            std::fs::write(&doc, &bytes).unwrap();
            std::fs::File::options().write(true).open(&doc).unwrap().set_modified(modified).unwrap();
            assert_eq!(store.published_artwork_at(&c), Some(displayed.clone()));
        };
        // Old visible evidence refuses even without a listing refresh.
        replace("retained-before-open.json");
        assert!(shown.frame(enter()).is_none());
        assert!(shown.gallery.elsewhere_alert.is_open());
        shown.gallery.elsewhere_alert = crate::alert::Alert::default();
        shown.frame(Vec::new());
        let refreshed = shown.gallery.cell_widget_ids[&c];
        assert_ne!(refreshed, c_id);
        shown.ctx.memory_mut(|m| m.request_focus(refreshed));
        let Some(Asked::Open(reviewed)) = shown.frame(enter()) else { panic!("fresh exact source must open") };
        assert_eq!(reviewed.path(), c);
        assert!(reviewed.still_current());

        // Refresh is allowed while a real press is held, but the same
        // displayed projection must not lend the old pointer or focus to B.
        let picture = *shown.gallery.drawn_cells.iter().find(|(entry, _)| entry_dir(entry) == c).unwrap().1;
        let point = Gallery::thumb_box(picture).center();
        assert!(shown.frame(vec![Event::PointerMoved(point), Shown::button(point, true)]).is_none());
        replace("retained-during-press.json");
        assert!(!reviewed.still_current());
        shown.gallery.refresh();
        assert!(shown.frame(vec![Shown::button(point, false)]).is_none());
        let latest = shown.gallery.cell_widget_ids[&c];
        assert_ne!(latest, refreshed);
        assert!(shown.frame(enter()).is_none());

        // The current exact record can be explicitly clicked again.
        shown.ctx.memory_mut(|m| m.request_focus(latest));
        assert!(matches!(shown.frame(enter()), Some(Asked::Open(source)) if source.path() == c));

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

    /// Enter the actual stack, settle its existing transition, and open an
    /// ordinary swipe on A. Return the exact child owners, not positions.
    fn swipe_child_for_mode_change(shown: &mut Shown, stack: &str) -> (String, String) {
        shown.whole(Vec::new());
        shown.whole(Vec::new());
        let cell = shown.gallery.drawn_cells.iter().find(|(e, _)| entry_dir(e) == stack).map(|(_, c)| *c).unwrap();
        let at = cell.center();
        shown.whole(vec![Event::PointerMoved(at), Shown::button(at, true)]);
        shown.whole(vec![Shown::button(at, false)]);
        assert_eq!(shown.gallery.folder().as_deref(), Some(stack));
        // Only advance the pre-existing native transition, not input state.
        if let Some((_, since)) = shown.gallery.opening_stack.as_mut() {
            *since = Instant::now() - Duration::from_secs(1);
        }
        shown.whole(Vec::new());
        let child = |name| {
            shown
                .gallery
                .entries
                .iter()
                .find_map(|e| match e {
                    GalleryEntry::Artwork { artwork } if artwork.name == name => Some(artwork.dir.clone()),
                    _ => None,
                })
                .unwrap()
        };
        let (a, b) = (child("A"), child("B"));
        let cell = shown.gallery.drawn_cells.iter().find(|(e, _)| entry_dir(e) == a).map(|(_, c)| *c).unwrap();
        let distance = (cell.center().x - 8.0).clamp(30.0, 120.0);
        let from = cell.center();
        let by = vec2(-distance, 0.0);
        shown.whole(vec![Event::PointerMoved(from), Shown::button(from, true)]);
        for k in 1..=6 {
            shown.whole(vec![Event::PointerMoved(from + by * (k as f32 / 6.0))]);
        }
        shown.whole(vec![Shown::button(from + by, false)]);
        for _ in 0..40 {
            shown.whole(Vec::new());
        }
        assert_eq!(shown.gallery.swiped.as_deref(), Some(a.as_str()));
        (a, b)
    }

    #[test]
    fn native_gallery_select_from_header_and_more_retires_swipe_before_one_pick() {
        for narrow in [false, true] {
            let (mut shown, stack, root) =
                with_a_stack(if narrow { "swipe-select-more" } else { "swipe-select-header" });
            if narrow {
                shown.size = vec2(400.0, 800.0);
            }
            let (a, b) = swipe_child_for_mode_change(&mut shown, &stack);
            // Ordinary refresh of a surviving owner does not implicitly
            // dismiss it or consume its action prematurely.
            shown.gallery.refresh();
            shown.whole(Vec::new());
            assert_eq!(shown.gallery.swiped.as_deref(), Some(a.as_str()));
            let click = |shown: &mut Shown, at: Pos2| {
                assert!(shown.whole_asked(vec![Event::PointerMoved(at), Shown::button(at, true)]).is_none());
                assert!(shown.whole_asked(vec![Shown::button(at, false)]).is_none());
            };
            if narrow {
                let fit = shown.gallery.header_fit.as_ref().unwrap();
                assert_eq!(fit.more.first(), Some(&GalleryAction::Select));
                let more = shown.gallery.more_button.center();
                click(&mut shown, more);
                shown.whole(Vec::new());
                assert!(shown.gallery.more_open);
                let left = crate::panel::within(more.x - 125.0, 4.0, shown.size.x - 4.0 - 250.0);
                click(&mut shown, pos2(left + 125.0, 57.0 + panel::ARROW_HEIGHT + 14.0 + 29.0 + 12.0 + 22.0));
            } else {
                let fit = shown.gallery.header_fit.as_ref().unwrap();
                let mut left = fit.capsule_left;
                let mut select = None;
                for button in &fit.buttons {
                    if button.action == GalleryAction::Select {
                        select = Some(pos2(left + button.width / 2.0, 32.5));
                        break;
                    }
                    left += button.width;
                }
                click(&mut shown, select.expect("actual Select header button"));
            }
            assert!(shown.gallery.selecting);
            assert!(shown.gallery.swiped.is_none());
            assert!(shown.gallery.picked.is_empty());
            shown.whole(Vec::new());
            let at =
                shown.gallery.drawn_cells.iter().find(|(e, _)| entry_dir(e) == b).map(|(_, c)| c.center()).unwrap();
            click(&mut shown, at);
            assert_eq!(shown.gallery.picked, [b], "one deliberate pick, not a swallowed swipe dismissal");
            assert!(shown.gallery.preview.is_none() && shown.gallery.sharing.is_none());
            let _ = std::fs::remove_dir_all(root);
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn native_gallery_stack_back_retires_child_swipe_and_first_eligible_finder_shortcut() {
        let (mut shown, stack, root) = with_a_stack("swipe-stack-back");
        let (a, _) = swipe_child_for_mode_change(&mut shown, &stack);
        shown.whole(Vec::new());
        assert_eq!(shown.gallery.swiped.as_deref(), Some(a.as_str()));
        let back = pos2(40.0, 32.0);
        assert!(shown.gallery.back.contains(back));
        assert!(shown.whole_asked(vec![Event::PointerMoved(back), Shown::button(back, true)]).is_none());
        assert!(shown.whole_asked(vec![Shown::button(back, false)]).is_none());
        assert!(shown.gallery.stack.is_none());
        assert!(shown.gallery.swiped.is_none(), "Back retires the child's direct swipe owner immediately");
        // Finder intentionally remains gated during the actual stack flight.
        if let Some(leaving) = shown.gallery.leaving_stack.as_mut() {
            leaving.since = Instant::now() - Duration::from_secs(1);
        }
        shown.whole(Vec::new());
        assert!(shown.gallery.leaving_stack.is_none());
        assert!(shown.whole_asked(key_tap(egui::Key::F, egui::Modifiers::CTRL)).is_none());
        assert!(shown.gallery.finder.is_open(), "first eligible Ctrl+F, no extra artwork tap");
        shown.gallery.close_finder();
        let _ = std::fs::remove_dir_all(root);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn native_gallery_finder_header_and_shortcut_never_open_an_artwork_or_steal_modal_input() {
        let (mut shown, _, root) = with_a_stack("finder-entry");
        shown.whole(Vec::new());
        shown.whole(Vec::new());
        let entries = Arc::clone(&shown.gallery.entries);
        let search = pos2(shown.size.x - 20.0 - 22.0 - 54.0, 32.5);
        assert!(shown.whole_asked(vec![Event::PointerMoved(search), Shown::button(search, true)]).is_none());
        assert!(shown.whole_asked(vec![Shown::button(search, false)]).is_none());
        assert!(shown.gallery.finder.is_open());
        assert!(Arc::ptr_eq(&entries, &shown.gallery.entries));
        assert!(shown.gallery.drawn_cells.cells.is_empty());
        assert!(shown.gallery.artwork_at(search).is_none());
        assert!(shown.whole_asked(key_tap(egui::Key::Enter, egui::Modifiers::NONE)).is_none());
        assert!(shown.whole_asked(key_tap(egui::Key::Escape, egui::Modifiers::NONE)).is_none());
        assert!(!shown.gallery.finder.is_open());
        shown.whole(Vec::new());
        shown.gallery.new_open = true;
        assert!(shown.whole_asked(key_tap(egui::Key::F, egui::Modifiers::CTRL)).is_none());
        assert!(!shown.gallery.finder.is_open());
        shown.gallery.new_open = false;
        shown.gallery.finder_window_blocked(&shown.ctx, true);
        assert!(shown.whole_asked(key_tap(egui::Key::F, egui::Modifiers::CTRL)).is_none());
        assert!(!shown.gallery.finder.is_open());
        shown.gallery.finder_window_blocked(&shown.ctx, false);
        assert!(shown.whole_asked(key_tap(egui::Key::F, egui::Modifiers::CTRL)).is_none());
        assert!(shown.gallery.finder.is_open());
        shown.gallery.finder_window_blocked(&shown.ctx, true);
        assert!(!shown.gallery.finder.is_open());
        assert!(Arc::ptr_eq(&entries, &shown.gallery.entries));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn native_gallery_rename_refuses_same_display_marker_and_directory_before_edit_field() {
        use std::{fs, path::Path};
        let (mut shown, _, root) = with_a_stack("rename-before-field");
        let outside = root.with_extension("original-title-owners");
        let _ = fs::remove_dir_all(&outside);
        fs::create_dir(&outside).unwrap();
        let store = Arc::clone(&shown.gallery.store);
        let dir = store.new_folder(None);
        let path = Path::new(&dir);
        let file = path.join("artwork.json");
        let json = |revision, tag| {
            format!(
                r#"{{"name":"Same visible title","document":{{"width":64,"height":32}},"changes":{revision},"tag":"{tag}"}}"#
            )
        };
        let old = json(1, "A");
        let next = json(2, "B");
        let replacement = json(3, "C");
        fs::write(&file, &old).unwrap();
        fs::write(path.join("retained-pixels"), b"first saved source").unwrap();
        let modified = fs::metadata(&file).unwrap().modified().unwrap();
        let preserve_time = |file: &Path| {
            fs::File::options()
                .write(true)
                .open(file)
                .unwrap()
                .set_times(fs::FileTimes::new().set_modified(modified))
                .unwrap();
        };
        let read = ArtworkStore::for_reading(store.root());
        let row = || read.list(None).into_iter().find(|e| entry_dir(e) == dir).unwrap();
        shown.gallery.refresh();
        shown.frame(Vec::new());
        let displayed = row();
        let title_point = |shown: &Shown| {
            let cell = *shown.gallery.drawn_cells.iter().find(|(e, _)| entry_dir(e) == dir).unwrap().1;
            pos2(cell.center().x, Gallery::thumb_box(cell).bottom() + 18.0)
        };
        let refusal = |shown: &Shown| {
            assert!(shown.gallery.renaming.is_none() && shown.gallery.renaming_artwork.is_none());
            assert!(shown.gallery.elsewhere_alert.is_open());
            assert!(shown.gallery.rename_fading.is_none());
        };
        // Real drawn A, then a valid replacement of only its saved marker
        // before tapping the title. The listing projection cannot tell.
        fs::rename(&file, outside.join("original-artwork.json")).unwrap();
        fs::write(&file, &next).unwrap();
        preserve_time(&file);
        assert_eq!(row(), displayed);
        shown.click(title_point(&shown));
        refusal(&shown);
        assert_eq!(fs::read_to_string(&file).unwrap(), next);
        assert_eq!(fs::read_to_string(outside.join("original-artwork.json")).unwrap(), old);

        // Review B's refreshed row, then substitute an entire same-visible
        // artwork folder before opening the next title field.
        shown.gallery.elsewhere_alert = crate::alert::Alert::default();
        shown.frame(Vec::new());
        fs::rename(path, outside.join("retained-B")).unwrap();
        fs::create_dir(path).unwrap();
        fs::write(&file, &replacement).unwrap();
        preserve_time(&file);
        fs::write(path.join("retained-pixels"), b"distinct current source").unwrap();
        assert_eq!(row(), displayed);
        shown.click(title_point(&shown));
        refusal(&shown);
        assert_eq!(fs::read_to_string(&file).unwrap(), replacement);
        assert_eq!(fs::read_to_string(outside.join("retained-B/artwork.json")).unwrap(), next);
        assert_eq!(fs::read(outside.join("retained-B/retained-pixels")).unwrap(), b"first saved source");

        // The newly reviewed C can still use the actual native field and
        // validated title transaction, changing only the intended source.
        shown.gallery.elsewhere_alert = crate::alert::Alert::default();
        shown.frame(Vec::new());
        shown.click(title_point(&shown));
        assert!(shown.gallery.renaming_artwork.is_some());
        shown.whole(Vec::new());
        shown.whole(Vec::new());
        shown.whole(vec![Event::Text("Reviewed current title".into())]); // i18n: literal — native fixture title
        shown.whole(key_tap(egui::Key::Enter, egui::Modifiers::NONE));
        shown.whole(Vec::new());
        assert!(shown.gallery.renaming.is_none() && !shown.gallery.elsewhere_alert.is_open());
        let actual: serde_json::Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
        assert_eq!(actual["name"], "Reviewed current title"); // i18n: literal — native fixture title
        assert_eq!(actual["changes"], 4);
        assert_eq!(actual["tag"], "C");
        assert_eq!(actual["document"]["width"], 64);
        assert_eq!(fs::read(path.join("retained-pixels")).unwrap(), b"distinct current source");
        assert_eq!(fs::read_to_string(outside.join("retained-B/artwork.json")).unwrap(), next);
        assert_eq!(fs::read_to_string(outside.join("original-artwork.json")).unwrap(), old);
        drop(shown);
        drop(store);
        drop(read);
        fs::remove_dir_all(root).unwrap();
        fs::remove_dir_all(outside).unwrap();
    }

    #[test]
    fn native_gallery_stack_title_admits_only_displayed_descriptor_not_unrelated_child_inventory() {
        use std::{fs, path::Path};
        let (mut shown, stack, root) = with_a_stack("stack-title-before-field");
        let outside = root.with_extension("original-stack-title");
        let _ = fs::remove_dir_all(&outside);
        fs::create_dir(&outside).unwrap();
        let store = Arc::clone(&shown.gallery.store);
        let path = Path::new(&stack);
        let file = path.join("stack.json");
        let old = fs::read(&file).unwrap();
        let next = br#"{"name":"Pair","annotation":"retained new descriptor"}"#;
        let modified = fs::metadata(&file).unwrap().modified().unwrap();
        let read = ArtworkStore::for_reading(store.root());
        let row = || read.list(None).into_iter().find(|e| entry_dir(e) == stack).unwrap();
        let title_point = |shown: &Shown| {
            let cell = *shown.gallery.drawn_cells.iter().find(|(e, _)| entry_dir(e) == stack).unwrap().1;
            pos2(cell.center().x, Gallery::thumb_box(cell).bottom() + 18.0)
        };
        shown.frame(Vec::new());
        let displayed = row();
        fs::rename(&file, outside.join("stack.json")).unwrap();
        fs::write(&file, next).unwrap();
        fs::File::options()
            .write(true)
            .open(&file)
            .unwrap()
            .set_times(fs::FileTimes::new().set_modified(modified))
            .unwrap();
        assert_eq!(row(), displayed);
        shown.click(title_point(&shown));
        assert!(shown.gallery.renaming_stack.is_none() && shown.gallery.renaming.is_none());
        assert!(shown.gallery.elsewhere_alert.is_open() && shown.gallery.rename_fading.is_none());
        assert_eq!(fs::read(&file).unwrap(), next);
        assert_eq!(fs::read(outside.join("stack.json")).unwrap(), old);

        // An incompletely saved child cannot authorize deletion/copy of
        // the whole stack. It does not prevent a safe exact title edit.
        shown.gallery.elsewhere_alert = crate::alert::Alert::default();
        let incomplete = path.join("incomplete-child");
        fs::create_dir_all(incomplete.join("artwork.json")).unwrap();
        shown.gallery.refresh_stack_titles();
        assert!(shown.gallery.title_rows.contains_key(&stack));
        assert!(!shown.gallery.delete_rows.contains_key(&stack));
        shown.frame(Vec::new());
        // A real new child may also arrive after the latest display, with
        // no change to the exact descriptor being named.
        let new_child = store.new_folder(Some(stack.clone()));
        let child_doc = Path::new(&new_child).join("artwork.json");
        let child = br#"{"name":"New member","document":{"width":64,"height":32}}"#;
        fs::write(&child_doc, child).unwrap();
        shown.click(title_point(&shown));
        assert!(shown.gallery.renaming_stack.is_some());
        shown.whole(Vec::new());
        shown.whole(Vec::new());
        shown.whole(vec![Event::Text("Reviewed stack title".into())]); // i18n: literal — native fixture
        shown.whole(key_tap(egui::Key::Enter, egui::Modifiers::NONE));
        shown.whole(Vec::new());
        assert!(shown.gallery.renaming.is_none() && !shown.gallery.elsewhere_alert.is_open());
        let actual: serde_json::Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
        assert_eq!(actual["name"], "Reviewed stack title"); // i18n: literal — native fixture
        assert_eq!(actual["annotation"], "retained new descriptor");
        assert_eq!(fs::read(&child_doc).unwrap(), child);
        assert!(incomplete.join("artwork.json").is_dir());
        assert_eq!(fs::read(outside.join("stack.json")).unwrap(), old);
        drop(shown);
        drop(store);
        drop(read);
        fs::remove_dir_all(root).unwrap();
        fs::remove_dir_all(outside).unwrap();
    }

    #[test]
    fn native_gallery_artwork_rename_retains_other_editor_title_and_requires_review_after_conflict() {
        let root = std::env::temp_dir().join(format!("menrva-desk-artwork-title-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let store = ArtworkStore::open(root.to_string_lossy().into_owned());
        let dir = store.new_folder(None);
        let file = std::path::Path::new(&dir).join("artwork.json");
        std::fs::write(&file, br#"{"name":"Original","document":{"width":64,"height":32},"changes":0}"#).unwrap();
        let mut shown = Shown {
            ctx: egui::Context::default(),
            look: Look::default(),
            gallery: Gallery::with_store(store),
            time: 0.0,
            size: vec2(1200., 900.),
        };
        shown.gallery.locks = root.join(".fixture-locks");
        let store = Arc::clone(&shown.gallery.store);
        let open = |shown: &mut Shown| {
            shown.gallery.rename_fading = None;
            shown.frame(Vec::new());
            let cell = *shown.gallery.drawn_cells.iter().find(|(e, _)| entry_dir(e) == dir).map(|(_, c)| c).unwrap();
            let at = pos2(cell.center().x, Gallery::thumb_box(cell).bottom() + 18.0);
            assert!(cell.contains(at));
            shown.click(at);
            assert!(shown.gallery.renaming_artwork.is_some());
            shown.whole(Vec::new());
            shown.whole(Vec::new());
            assert!(shown.gallery.renaming.as_ref().is_some_and(|(_, _, focused, _)| *focused));
        };
        let enter = |shown: &mut Shown| {
            shown.whole(key_tap(egui::Key::Enter, egui::Modifiers::NONE));
            shown.whole(Vec::new());
            assert!(shown.gallery.renaming.is_none() && shown.gallery.renaming_artwork.is_none());
        };
        let title = |shown: &Shown| {
            shown
                .gallery
                .entries
                .iter()
                .find_map(|e| match e {
                    GalleryEntry::Artwork { artwork } if artwork.dir == dir => Some(artwork.name.clone()),
                    _ => None,
                })
                .unwrap()
        };

        open(&mut shown);
        store.rename(dir.clone(), "Other editor".into()); // i18n: literal — fixture title
        let other = std::fs::read(&file).unwrap();
        enter(&mut shown);
        assert_eq!(std::fs::read(&file).unwrap(), other);
        assert_eq!(title(&shown), "Other editor"); // i18n: literal — fixture title
        assert!(!shown.gallery.elsewhere_alert.is_open());
        if let Some((_, name, _)) = &shown.gallery.rename_fading {
            assert_eq!(name, "Other editor"); // i18n: literal — fixture title
        }

        // The typed field belongs to the visible earlier revision, not the next committed title.
        open(&mut shown);
        shown.whole(vec![Event::Text("My stale title".into())]); // i18n: literal — fixture title
        store.rename(dir.clone(), "Newer editor".into()); // i18n: literal — fixture title
        let newer = std::fs::read(&file).unwrap();
        enter(&mut shown);
        assert_eq!(std::fs::read(&file).unwrap(), newer);
        assert_eq!(title(&shown), "Newer editor"); // i18n: literal — fixture title
        assert!(shown.gallery.elsewhere_alert.is_open());
        assert!(shown.gallery.rename_fading.is_none());

        // Another real desktop artwork lease also prevents the saved metadata edit.
        shown.gallery.elsewhere_alert = crate::alert::Alert::default();
        open(&mut shown);
        shown.whole(vec![Event::Text("My busy title".into())]); // i18n: literal — fixture title
        let mut another_window = crate::held_artwork::Held::default();
        assert!(another_window.take(&dir, &shown.gallery.locks));
        enter(&mut shown);
        assert_eq!(std::fs::read(&file).unwrap(), newer);
        assert!(shown.gallery.elsewhere_alert.is_open());
        assert!(shown.gallery.rename_fading.is_none());
        drop(another_window);

        shown.gallery.elsewhere_alert = crate::alert::Alert::default();
        open(&mut shown);
        shown.whole(vec![Event::Text("Reviewed title".into())]); // i18n: literal — fixture title
        enter(&mut shown);
        assert_eq!(title(&shown), "Reviewed title"); // i18n: literal — fixture title
        assert!(!shown.gallery.elsewhere_alert.is_open());
        let json: serde_json::Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        assert_eq!(json["changes"], 3);
        assert_eq!(json["document"]["width"], 64);
        assert_eq!(json["document"]["height"], 32);
        drop(shown);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn native_gallery_restore_alert_uses_actual_kept_note_cause_without_fabricated_age() {
        use menrva_core::PreviousVersionCause as Cause;
        let (mut shown, stack, root) = with_a_stack("actual-restore-note");
        let artwork = shown
            .gallery
            .store
            .list(Some(stack))
            .into_iter()
            .find_map(|entry| match entry {
                GalleryEntry::Artwork { artwork } => Some(artwork),
                _ => None,
            })
            .unwrap();
        let current = std::path::Path::new(&artwork.dir).join("artwork.json");
        let current_bytes = std::fs::read(&current).unwrap();
        let kept = std::path::Path::new(&artwork.dir).join("previous");
        std::fs::create_dir_all(&kept).unwrap();
        std::fs::write(kept.join("artwork.json"), &current_bytes).unwrap();
        let note = kept.join("kept.txt");
        let at = super::earlier_clock().unwrap();
        let future = at + 86_400_000;
        for (text, cause, expected, age_known) in [
            (
                Some(format!("{at}\nas it was opened\n")),
                Cause::Opened,
                "saved version from when the artwork was opened",
                true,
            ),
            (
                Some(format!("{at}\nbefore Crop & Resize\n")),
                Cause::BeforeCropResize,
                "version last saved before Crop & Resize",
                true,
            ),
            (Some(format!("{at}\nbefore Flatten\n")), Cause::BeforeFlatten, "version last saved before Flatten", true),
            (
                Some(format!("{at}\nas it was before a restore\n")),
                Cause::BeforeRestore,
                "saved version that an earlier restore replaced",
                true,
            ),
            (
                Some("damaged\nbefore Flatten\n".to_owned()),
                Cause::BeforeFlatten,
                "version last saved before Flatten",
                false,
            ),
            (
                Some(format!("{future}\nbefore Flatten\n")),
                Cause::BeforeFlatten,
                "version last saved before Flatten",
                false,
            ),
            (
                Some(format!("{at}\nunknown legacy text\n")),
                Cause::Unknown,
                "reason this version was kept couldn't be determined",
                true,
            ),
            (None, Cause::Unknown, "reason this version was kept couldn't be determined", false),
        ] {
            match text {
                Some(text) => std::fs::write(&note, text).unwrap(),
                None => std::fs::remove_file(&note).unwrap(),
            }
            shown.gallery.offer_restore(&artwork);
            assert_eq!(shown.gallery.restoring.as_ref().unwrap().info().cause, cause);
            let message = &shown.gallery.restore_alert.asking().unwrap().message;
            assert!(message.contains(expected), "{message}");
            assert_eq!(message.contains("time it was kept couldn't be determined"), !age_known, "{message}");
            if !age_known {
                assert!(!message.contains("just now") && !message.contains("days ago"));
            }
            assert!(message.contains("restoring again brings it back"));
            shown.gallery.restoring = None;
            shown.gallery.restore_alert = crate::alert::Alert::default();
            assert_eq!(std::fs::read(&current).unwrap(), current_bytes);
            assert_eq!(std::fs::read(kept.join("artwork.json")).unwrap(), current_bytes);
        }
        drop(shown);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn native_gallery_stack_rename_dismissal_keeps_external_title_and_conflict_requires_retry() {
        let (mut shown, stack, root) = with_a_stack("title-conflict");
        let store = shown.gallery.store.clone();
        let file = std::path::Path::new(&stack).join("stack.json");
        let open = |shown: &mut Shown| {
            // Ordinary transition already finished; the next field is a new
            // deliberate native click on the currently visible stack title.
            shown.gallery.rename_fading = None;
            shown.frame(Vec::new());
            let cell =
                *shown.gallery.drawn_cells.iter().find(|(e, _)| entry_dir(e) == stack).map(|(_, cell)| cell).unwrap();
            let at = pos2(cell.center().x, Gallery::thumb_box(cell).bottom() + 18.0);
            assert!(cell.contains(at));
            shown.click(at);
            assert!(shown.gallery.renaming_stack.is_some());
            shown.whole(Vec::new());
            shown.whole(Vec::new());
            assert!(shown.gallery.renaming.as_ref().is_some_and(|(_, _, focused, _)| *focused));
        };
        let enter = |shown: &mut Shown| {
            shown.whole(key_tap(egui::Key::Enter, egui::Modifiers::NONE));
            shown.whole(Vec::new());
            assert!(shown.gallery.renaming.is_none() && shown.gallery.renaming_stack.is_none());
        };
        let title = |shown: &Shown| {
            shown
                .gallery
                .entries
                .iter()
                .find_map(|e| match e {
                    GalleryEntry::Stack { dir, name, .. } if dir == &stack => Some(name.clone()),
                    _ => None,
                })
                .unwrap()
        };

        // Untouched native field dismissal must issue no stale write or
        // success animation using the previous title.
        open(&mut shown);
        assert_eq!(shown.gallery.renaming.as_ref().unwrap().1, "Pair");
        store.rename_stack(stack.clone(), "Other window".into());
        let external = std::fs::read(&file).unwrap();
        enter(&mut shown);
        assert_eq!(std::fs::read(&file).unwrap(), external);
        assert_eq!(title(&shown), "Other window");
        assert!(!shown.gallery.elsewhere_alert.is_open());
        if let Some((_, name, _)) = &shown.gallery.rename_fading {
            assert_eq!(name, "Other window");
        }

        // Trim-equivalent text is not an edit either, even if the saved
        // title again changed after opening this field.
        open(&mut shown);
        shown.whole(vec![Event::Text(" Other window ".into())]);
        assert_eq!(shown.gallery.renaming.as_ref().unwrap().1, " Other window ");
        store.rename_stack(stack.clone(), "New external title".into());
        let external = std::fs::read(&file).unwrap();
        enter(&mut shown);
        assert_eq!(std::fs::read(&file).unwrap(), external);
        assert_eq!(title(&shown), "New external title");

        // An actual edited field conflicts with an independent writer.
        // Refuse, refresh to that writer's title and don't fade a false
        // success. Only a new, explicit field opened on the new row can win.
        open(&mut shown);
        shown.whole(vec![Event::Text("My requested title".into())]);
        assert_eq!(shown.gallery.renaming.as_ref().unwrap().1, "My requested title");
        store.rename_stack(stack.clone(), "Competing title".into());
        let external = std::fs::read(&file).unwrap();
        enter(&mut shown);
        assert_eq!(std::fs::read(&file).unwrap(), external);
        assert_eq!(title(&shown), "Competing title");
        assert!(shown.gallery.elsewhere_alert.is_open());
        assert!(shown.gallery.rename_fading.is_none());

        shown.gallery.elsewhere_alert = crate::alert::Alert::default();
        open(&mut shown);
        shown.whole(vec![Event::Text("Reviewed title".into())]);
        assert_eq!(shown.gallery.renaming.as_ref().unwrap().1, "Reviewed title");
        // The established modal's tap-away/blur also commits an actual edit.
        let outside = pos2(35.0, shown.size.y - 30.0);
        shown.whole(vec![Event::PointerMoved(outside), Shown::button(outside, true)]);
        shown.whole(vec![Shown::button(outside, false)]);
        shown.whole(Vec::new());
        assert!(shown.gallery.renaming.is_none());
        assert!(!shown.gallery.elsewhere_alert.is_open());
        assert_eq!(title(&shown), "Reviewed title");
        assert_eq!(std::fs::read(&file).unwrap(), br#"{"name":"Reviewed title"}"#);

        // Escape retains the established field dismissal behavior too;
        // untouched text cannot overwrite the latest title on that route.
        open(&mut shown);
        store.rename_stack(stack.clone(), "Escape external title".into());
        let external = std::fs::read(&file).unwrap();
        shown.whole(key_tap(egui::Key::Escape, egui::Modifiers::NONE));
        shown.whole(Vec::new());
        assert!(shown.gallery.renaming.is_none());
        assert_eq!(std::fs::read(&file).unwrap(), external);
        assert_eq!(title(&shown), "Escape external title");
        drop(shown);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn native_gallery_drawn_cells_borrow_stack_children_and_keep_exact_last_frame_owner() {
        let (mut shown, stack, root) = with_a_stack("drawn-owner");
        // Retain two actual saved children and add a large synthetic metadata
        // load to this one immutable listing, without creating thousands of files.
        let mut large = shown.gallery.entries.as_ref().clone();
        let GalleryEntry::Stack { artworks, .. } = &mut large[0] else { panic!("expected stack") };
        assert_eq!(artworks.len(), 2);
        let child = artworks[0].clone();
        for i in 0..4096 {
            artworks.push(GalleryArtwork { dir: format!("{stack}/synthetic-{i}"), ..child.clone() });
        }
        shown.gallery.publish_entries(large);
        let root_snapshot = Arc::clone(&shown.gallery.entries);
        let old_root = Arc::downgrade(&root_snapshot);
        for _ in 0..3 {
            assert!(shown.frame(Vec::new()).is_none());
            let drawn = &shown.gallery.drawn_cells;
            assert!(Arc::ptr_eq(&drawn.entries, &root_snapshot));
            let (entry, cell) = drawn.iter().find(|(e, _)| entry_dir(e) == stack).unwrap();
            assert!(std::ptr::eq(entry, &root_snapshot[0]));
            let (GalleryEntry::Stack { artworks, .. }, GalleryEntry::Stack { artworks: source, .. }) =
                (entry, &root_snapshot[0])
            else {
                panic!("expected stack")
            };
            assert_eq!(artworks.len(), 4098);
            assert!(
                std::ptr::eq(artworks.as_ptr(), source.as_ptr()),
                "a visible large stack must not clone its children on repaint"
            );
            assert!(shown.gallery.artwork_at(cell.center()).is_none(), "a stack cell is not an artwork drop target");
        }

        // Navigate into the two actual children. The root snapshot is no
        // longer retained once its last drawn frame has been replaced.
        shown.gallery.stack = Some((stack, "Pair".into()));
        shown.gallery.refresh();
        assert!(!Arc::ptr_eq(&shown.gallery.entries, &root_snapshot));
        assert!(shown.frame(Vec::new()).is_none());
        drop(root_snapshot);
        assert!(old_root.upgrade().is_none());

        let children = Arc::clone(&shown.gallery.entries);
        let old_children = Arc::downgrade(&children);
        let (entry, cell) = shown.gallery.drawn_cells.iter().next().unwrap();
        assert!(std::ptr::eq(entry, &children[0]));
        let first = entry_dir(entry).to_owned();
        let point = cell.center();
        assert_eq!(shown.gallery.artwork_at(point).as_deref(), Some(first.as_str()));

        // An externally refreshed order is not the last displayed geometry.
        // A reused index must still refer to the exact old drawn artwork.
        let mut reordered = children.as_ref().clone();
        reordered.reverse();
        assert_ne!(entry_dir(&reordered[0]), first);
        shown.gallery.publish_entries(reordered);
        assert!(Arc::ptr_eq(&shown.gallery.drawn_cells.entries, &children));
        assert_eq!(shown.gallery.artwork_at(point).as_deref(), Some(first.as_str()));

        // Leaving a stack moves the existing frame lease to its animation;
        // a fresh root listing cannot substitute its own entries at those indices.
        shown.gallery.leave_stack();
        let leaving = shown.gallery.leaving_stack.as_ref().unwrap();
        assert!(Arc::ptr_eq(&leaving.cells.entries, &children));
        assert_eq!(entry_dir(leaving.cells.iter().next().unwrap().0), first);
        assert!(shown.gallery.artwork_at(point).is_none());
        drop(children);
        assert!(shown.frame(Vec::new()).is_none());
        assert!(old_children.upgrade().is_some(), "animation owns its departing frame");
        shown.gallery.leaving_stack.as_mut().unwrap().since =
            Instant::now().checked_sub(Duration::from_secs(2)).unwrap();
        shown.whole(Vec::new());
        assert!(shown.gallery.leaving_stack.is_none());
        assert!(old_children.upgrade().is_none(), "expired animation releases the old listing");

        // An ordinary real loose artwork is the positive hit-test control.
        let loose = shown.gallery.store.new_folder(None);
        std::fs::write(
            std::path::Path::new(&loose).join("artwork.json"),
            r#"{"name":"Loose","document":{"width":64,"height":32}}"#,
        )
        .unwrap();
        shown.gallery.refresh();
        assert!(shown.frame(Vec::new()).is_none());

        // The empty page does not call grid: it must release the old snapshot
        // and cannot continue hit-testing invisible cells of the preceding page.
        let preceding = Arc::clone(&shown.gallery.drawn_cells.entries);
        assert!(Arc::ptr_eq(&preceding, &shown.gallery.entries));
        let dead = Arc::downgrade(&preceding);
        let old_point = shown.gallery.drawn_cells.iter().find(|(e, _)| entry_dir(e) == loose).unwrap().1.center();
        assert_eq!(shown.gallery.artwork_at(old_point).as_deref(), Some(loose.as_str()));
        shown.gallery.publish_entries(Vec::new());
        drop(preceding);
        shown.page(Vec::new());
        assert!(shown.gallery.drawn_cells.iter().next().is_none());
        assert!(shown.gallery.artwork_at(old_point).is_none());
        assert!(dead.upgrade().is_none());
        drop(shown);
        std::fs::remove_dir_all(root).unwrap();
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
        let share = shown.gallery.sharing.as_ref().expect("Share's formats open");
        let names: Vec<&str> = share.artworks.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, ["A", "B"]);
        assert!(share.from.is_some());
        assert_eq!(share.group, "Pair");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn native_gallery_select_share_refuses_same_display_saved_source_before_formats() {
        use std::{fs, path::Path};
        let root = std::env::temp_dir().join(format!("menrva-gallery-share-before-format-{}", std::process::id()));
        let outside = root.with_extension("prior-share-source");
        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_dir_all(&outside);
        fs::create_dir(&outside).unwrap();
        let store = ArtworkStore::open(root.to_string_lossy().into_owned());
        let alternate = ArtworkStore::open(outside.join("alternate").to_string_lossy().into_owned());
        let seed = |store: &ArtworkStore, rgba: [u8; 4]| {
            let art = menrva_core::CanvasSession::from_image(
                menrva_core::ThumbnailImage { width: 12, height: 10, rgba: rgba.repeat(120) },
                "Same".into(),
            );
            assert!(art.prepare_offscreen(), "actual native Gallery source required");
            let dir = store.new_folder(None);
            art.save(dir.clone()).unwrap();
            dir
        };
        let red = seed(&store, [255, 0, 0, 255]);
        let blue = seed(&alternate, [0, 0, 255, 255]);
        let original = Path::new(&red);
        let document = original.join("artwork.json");
        let blue_doc = Path::new(&blue).join("artwork.json");
        let red_bytes = fs::read(&document).unwrap();
        let blue_bytes = fs::read(&blue_doc).unwrap();
        let modified = fs::metadata(&document).unwrap().modified().unwrap();
        fs::File::options().write(true).open(&blue_doc).unwrap().set_modified(modified).unwrap();
        let read = ArtworkStore::for_reading(store.root());
        let mut shown = Shown {
            ctx: egui::Context::default(),
            look: Look::default(),
            gallery: Gallery::with_store(store.clone()),
            time: 0.,
            size: vec2(1400., 900.),
        };
        let displayed = read.list(None);
        let order = fs::read(root.join("order.txt")).unwrap();
        let pick = |shown: &mut Shown| {
            shown.gallery.clear_picks();
            shown.gallery.begin_selecting();
            shown.page(Vec::new());
            let cell = *shown.gallery.drawn_cells.iter().find(|(entry, _)| entry_dir(entry) == red).unwrap().1;
            let at = Gallery::thumb_box(cell).center();
            shown.page(vec![Event::PointerMoved(at), Shown::button(at, true)]);
            shown.page(vec![Shown::button(at, false)]);
            assert_eq!(shown.gallery.picked, std::slice::from_ref(&red));
            shown.page(Vec::new());
        };
        let share = |shown: &mut Shown| {
            let at = shown.gallery.share_button.center();
            assert!(
                shown.gallery.header_fit.as_ref().unwrap().buttons.iter().any(|b| b.action == GalleryAction::Share)
            );
            shown.page(vec![Event::PointerMoved(at), Shown::button(at, true)]);
            shown.page(vec![Shown::button(at, false)]);
        };
        // The first Area pass sizes it without publishing visible cells.
        shown.page(Vec::new());
        pick(&mut shown);
        // The visible red artwork is replaced by a genuine native blue
        // artwork with the same title, dimensions, and exact file mtime.
        // No Gallery refresh occurs before the actual Share header click.
        let retained = outside.join("retained-red");
        fs::rename(original, &retained).unwrap();
        fs::rename(&blue, original).unwrap();
        assert_eq!(read.list(None), displayed);
        share(&mut shown);
        assert!(shown.gallery.sharing.is_none() && shown.gallery.share_notice_pending);
        assert_eq!(fs::read(root.join("order.txt")).unwrap(), order);
        assert_eq!(fs::read(retained.join("artwork.json")).unwrap(), red_bytes);
        assert_eq!(fs::read(&document).unwrap(), blue_bytes);

        // An explicit retry after the refusal's observational refresh
        // admits the actual new source; the R117 receipt keeps that source.
        shown.gallery.show_share_notice();
        assert!(shown.gallery.elsewhere_alert.is_open());
        shown.gallery.elsewhere_alert = crate::alert::Alert::default();
        pick(&mut shown);
        share(&mut shown);
        let admitted = shown.gallery.sharing.as_ref().expect("intentionally reviewed current artwork");
        assert!(admitted.still_current());
        assert_eq!(admitted.artworks.len(), 1);
        assert_eq!(admitted.artworks[0].dir, red);
        let reopened = menrva_core::CanvasSession::open_to_read(admitted.artworks[0].dir.clone()).unwrap();
        assert!(reopened.prepare_offscreen());
        let pixels = reopened.canvas_thumbnail(12).unwrap();
        assert_eq!(pixels.rgba, [0, 0, 255, 255].repeat(120));
        let retained_red = menrva_core::CanvasSession::open_to_read(retained.to_string_lossy().into_owned()).unwrap();
        assert!(retained_red.prepare_offscreen());
        assert_eq!(retained_red.canvas_thumbnail(12).unwrap().rgba, [255, 0, 0, 255].repeat(120));
        drop(retained_red);
        assert_eq!(fs::read(retained.join("artwork.json")).unwrap(), red_bytes);
        assert_eq!(fs::read(&document).unwrap(), blue_bytes);
        drop(reopened);
        drop(shown);
        drop(read);
        drop(store);
        drop(alternate);
        fs::remove_dir_all(root).unwrap();
        fs::remove_dir_all(outside).unwrap();
    }

    #[test]
    fn native_gallery_swipe_share_refuses_stale_child_and_recycled_share_press() {
        use std::{fs, path::Path};
        let (mut shown, stack, root) = with_a_stack("swipe-share-reviewed-saved-source");
        let store = Arc::clone(&shown.gallery.store);
        let read = ArtworkStore::for_reading(store.root());
        let displayed = read.list(Some(stack.clone()));
        let child = entry_dir(&displayed[1]).to_owned();
        let marker = Path::new(&child).join("artwork.json");
        let bytes = fs::read(&marker).unwrap();
        let modified = fs::metadata(&marker).unwrap().modified().unwrap();
        let retained = root.join("retained-child-marker.json");
        let swipe = |shown: &mut Shown| {
            shown.gallery.clear_swipe();
            shown.frame(Vec::new());
            let cell = *shown.gallery.drawn_cells.iter().find(|(e, _)| entry_dir(e) == stack).unwrap().1;
            shown.drag(cell.center(), vec2(-120.0, 0.0));
            shown.settle();
            assert_eq!(shown.gallery.swiped.as_deref(), Some(stack.as_str()));
            let left = cell.center().x - (SWIPE_PILL.0 * 3.0 + 6.0) / 2.0;
            pos2(left + SWIPE_PILL.0 / 2.0, Gallery::thumb_box(cell).center().y)
        };
        let at = swipe(&mut shown);
        fs::rename(&marker, &retained).unwrap();
        fs::write(&marker, &bytes).unwrap();
        fs::File::options().write(true).open(&marker).unwrap().set_modified(modified).unwrap();
        assert_eq!(read.list(Some(stack.clone())), displayed);
        let order = fs::read(Path::new(&stack).join("order.txt")).unwrap();
        shown.click(at);
        assert!(shown.gallery.sharing.is_none() && shown.gallery.share_notice_pending);
        assert_eq!(fs::read(Path::new(&stack).join("order.txt")).unwrap(), order);
        assert_eq!(fs::read(&marker).unwrap(), bytes);
        assert_eq!(fs::read(&retained).unwrap(), bytes);
        shown.gallery.show_share_notice();
        shown.gallery.elsewhere_alert = crate::alert::Alert::default();

        // A refreshed stack legitimately has its current title/order; an
        // old pointer press must not activate Share on that new projection.
        let at = swipe(&mut shown);
        shown.frame(vec![Event::PointerMoved(at), Shown::button(at, true)]);
        store.move_entry(child.clone(), 0, None);
        store.rename_stack(stack.clone(), "Current share pair".into());
        shown.gallery.refresh();
        shown.frame(vec![Shown::button(at, false)]);
        assert!(shown.gallery.sharing.is_none());

        // Another explicit swipe/click on the new actual view accepts the
        // current membership/order and title, not the old swipe snapshot.
        let at = swipe(&mut shown);
        shown.click(at);
        let share = shown.gallery.sharing.as_ref().expect("actual refreshed stack Share");
        assert!(share.still_current());
        assert_eq!(share.group, "Current share pair");
        let expected: Vec<_> = read
            .list(Some(stack))
            .into_iter()
            .filter_map(|entry| match entry {
                GalleryEntry::Artwork { artwork } => Some(artwork),
                _ => None,
            })
            .collect();
        assert_eq!(share.artworks, expected);
        assert_eq!(share.artworks[0].dir, child);
        assert_eq!(fs::read(&marker).unwrap(), bytes);
        assert_eq!(fs::read(&retained).unwrap(), bytes);
        drop(shown);
        drop(read);
        drop(store);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn native_gallery_swipe_borrows_membership_until_share_and_refuses_recycled_cell() {
        let (mut shown, stack, root) = with_a_stack("borrow-swipe");
        let store = Arc::clone(&shown.gallery.store);
        let original = store.list(Some(stack.clone()));
        assert_eq!(original.len(), 2);
        let add = |name: &str| {
            let dir = store.new_folder(None);
            let json = format!(r#"{{"name":"{name}","document":{{"width":64,"height":32}}}}"#);
            std::fs::write(std::path::Path::new(&dir).join("artwork.json"), json).unwrap();
            dir
        };
        let decoy = store.stack(vec![add("other A"), add("other B")]);
        store.rename_stack(decoy.clone(), "Pair".into());
        store.move_entry(stack.clone(), 0, None);
        store.move_entry(decoy.clone(), 1, None);
        shown.gallery.refresh();

        // Large virtual metadata for one native UI frame workload, with two
        // original saved children and no fabricated filesystem writes.
        let mut large = shown.gallery.entries.as_ref().clone();
        let GalleryEntry::Stack { artworks, .. } = &mut large[0] else { panic!("expected stack") };
        let cover = artworks[0].clone();
        for i in 0..4096 {
            artworks.push(GalleryArtwork { dir: format!("{stack}/synthetic-{i}"), ..cover.clone() });
        }
        shown.gallery.publish_entries(large);
        let cell_of = |shown: &Shown, dir: &str| -> Rect {
            shown.gallery.drawn_cells.iter().find(|(e, _)| entry_dir(e) == dir).map(|(_, c)| *c).unwrap()
        };
        let share_point = |cell: Rect| {
            let left = cell.center().x - (SWIPE_PILL.0 * 3.0 + 6.0) / 2.0;
            pos2(left + SWIPE_PILL.0 / 2.0, Gallery::thumb_box(cell).center().y)
        };
        SWIPE_SHARE_COPIES.with(|work| work.set((0, 0)));
        assert!(shown.frame(Vec::new()).is_none());
        let old_cell = cell_of(&shown, &stack);
        shown.drag(old_cell.center(), vec2(-120.0, 0.0));
        shown.settle();
        assert_eq!(shown.gallery.swiped.as_deref(), Some(stack.as_str()));
        assert!(shown.gallery.sharing.is_none());
        let GalleryEntry::Stack { dir, name, artworks } = &shown.gallery.entries[0] else { panic!("expected stack") };
        let visible = Swiped::stack(dir, name, artworks);
        assert_eq!(visible.artworks.len(), 4098);
        assert!(std::ptr::eq(visible.artworks.as_ptr(), artworks.as_ptr()));
        assert_eq!(
            SWIPE_SHARE_COPIES.with(|work| work.get()),
            (0, 0),
            "the native passive swipe frames materialize no share list"
        );

        // A different real stack with the same visible name now occupies
        // the old cell. A click on the old Share coordinate is not authority
        // to share that stack or the absent previous entry.
        let without = shown.gallery.entries.iter().filter(|e| entry_dir(e) != stack).cloned().collect();
        shown.gallery.publish_entries(without);
        assert!(shown.frame(Vec::new()).is_none());
        assert_eq!(cell_of(&shown, &decoy), old_cell);
        shown.click(share_point(old_cell));
        assert!(shown.gallery.sharing.is_none());
        assert_eq!(SWIPE_SHARE_COPIES.with(|work| work.get()), (0, 0));
        assert_eq!(store.list(Some(stack.clone())), original);

        // Re-open the actual source swipe then refresh the real stack's
        // order and title while its controls remain open. Share must take
        // the new exact frame membership, not the old or decoy stack.
        shown.gallery.refresh();
        assert!(shown.frame(Vec::new()).is_none());
        let cell = cell_of(&shown, &stack);
        shown.drag(cell.center(), vec2(-120.0, 0.0));
        shown.settle();
        assert_eq!(shown.gallery.swiped.as_deref(), Some(stack.as_str()));
        store.move_entry(entry_dir(&original[1]).to_owned(), 0, None);
        store.rename_stack(stack.clone(), "Current pair".into());
        shown.gallery.refresh();
        assert!(shown.frame(Vec::new()).is_none());
        let expected = store.list(Some(stack.clone()));
        assert_eq!(entry_dir(&expected[0]), entry_dir(&original[1]));
        assert_eq!(SWIPE_SHARE_COPIES.with(|work| work.get()), (0, 0));
        shown.click(share_point(cell_of(&shown, &stack)));
        let share = shown.gallery.sharing.as_ref().expect("actual current Share");
        let list = &share.artworks;
        assert_eq!(share.group, "Current pair");
        assert!(share.from.is_some());
        let expected: Vec<_> = expected
            .into_iter()
            .map(|e| {
                let GalleryEntry::Artwork { artwork } = e else { panic!("expected artwork") };
                artwork
            })
            .collect();
        assert_eq!(list, &expected);
        assert_eq!(
            SWIPE_SHARE_COPIES.with(|work| work.get()),
            (1, 2),
            "the explicit Share copies just the two actual current ordered artworks"
        );
        assert!(!list.iter().any(|a| a.dir.starts_with(&decoy)));
        let artwork = &list[0];
        let single = Swiped::artwork(artwork);
        assert!(std::ptr::eq(single.artworks.as_ptr(), artwork));
        assert_eq!(single.name, artwork.name.as_str());
        assert_eq!(single.display_name(), artwork.display_name());

        drop(shown);
        drop(store);
        std::fs::remove_dir_all(root).unwrap();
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

    #[test]
    fn native_gallery_visible_gap_drag_keeps_unreadable_physical_row_in_its_order() {
        use std::path::Path;
        let root = std::env::temp_dir().join(format!("menrva-gallery-visible-gap-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let store = ArtworkStore::open(root.to_string_lossy().into_owned());
        let artwork = |name: &str| {
            let dir = store.new_folder(None);
            let bytes = format!(r#"{{"name":"{name}","document":{{"width":64,"height":32}}}}"#);
            std::fs::write(Path::new(&dir).join("artwork.json"), bytes).unwrap();
            dir
        };
        let h = store.new_folder(None);
        let damaged = b"{unreadable";
        std::fs::write(Path::new(&h).join("artwork.json"), damaged).unwrap();
        let (a, b, c) = (artwork("A"), artwork("B"), artwork("C"));
        let full = |dirs: &[&String]| {
            dirs.iter()
                .map(|d| Path::new(d).file_name().unwrap().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("\n")
                + "\n"
        };
        std::fs::write(root.join("order.txt"), full(&[&h, &a, &b, &c])).unwrap();
        let mut shown = Shown {
            ctx: egui::Context::default(),
            look: Look::default(),
            gallery: Gallery::with_store(store.clone()),
            time: 0.0,
            size: vec2(1200.0, 900.0),
        };
        assert_eq!(
            shown.gallery.entries.iter().map(entry_dir).collect::<Vec<_>>(),
            [a.as_str(), b.as_str(), c.as_str()]
        );
        shown.frame(Vec::new());
        let cell = |shown: &Shown, dir: &str| {
            *shown.gallery.drawn_cells.iter().find(|(e, _)| entry_dir(e) == dir).map(|(_, cell)| cell).unwrap()
        };
        let from = Gallery::thumb_box(cell(&shown, &c)).center();
        shown.frame(vec![Event::PointerMoved(from), Shown::button(from, true)]);
        for _ in 0..((HOLD_S + 0.1) * 60.0).ceil() as usize {
            shown.frame(vec![Event::PointerMoved(from)]);
        }
        assert_eq!(shown.gallery.lifted.as_ref().map(|(d, _)| d), Some(&c));
        assert!(shown.gallery.lifted_owner.is_some());
        // Right edge of A is between rows, not on its thumbnail (which
        // would intentionally stack the artworks).
        let a_cell = cell(&shown, &a);
        let drop = pos2(a_cell.right() - 2.0, a_cell.center().y);
        assert!(a_cell.contains(drop) && !Gallery::thumb_box(a_cell).contains(drop));
        shown.frame(vec![Event::PointerMoved(drop)]);
        let gap = shown.gallery.lifted_gap.as_ref().unwrap();
        assert_eq!(gap.before.as_deref(), Some(a.as_str()));
        assert_eq!(gap.after.as_deref(), Some(b.as_str()));
        assert!(gap.receipt.is_some());
        shown.frame(vec![Shown::button(drop, false)]);
        assert!(shown.gallery.lifted.is_none() && !shown.gallery.elsewhere_alert.is_open());
        assert_eq!(std::fs::read_to_string(root.join("order.txt")).unwrap(), full(&[&h, &a, &c, &b]));
        assert_eq!(std::fs::read(Path::new(&h).join("artwork.json")).unwrap().as_slice(), damaged);
        assert_eq!(
            shown.gallery.entries.iter().map(entry_dir).collect::<Vec<_>>(),
            [a.as_str(), c.as_str(), b.as_str()]
        );

        // A new drag captures A/B, but another window reverses those
        // anchors and publishes the new listing beneath the same pointer.
        // The unchanged pointer position cannot authorize a different gap.
        store.move_entry(c.clone(), 3, None);
        shown.gallery.refresh();
        shown.frame(Vec::new());
        let from = Gallery::thumb_box(cell(&shown, &c)).center();
        shown.frame(vec![Event::PointerMoved(from), Shown::button(from, true)]);
        for _ in 0..((HOLD_S + 0.1) * 60.0).ceil() as usize {
            shown.frame(vec![Event::PointerMoved(from)]);
        }
        let a_cell = cell(&shown, &a);
        let drop = pos2(a_cell.right() - 2.0, a_cell.center().y);
        shown.frame(vec![Event::PointerMoved(drop)]);
        assert_eq!(shown.gallery.lifted_gap.as_ref().unwrap().before.as_deref(), Some(a.as_str()));
        store.move_entry(b.clone(), 1, None);
        shown.gallery.refresh();
        shown.frame(vec![Event::PointerMoved(drop)]);
        assert_eq!(shown.gallery.lifted_gap.as_ref().unwrap().before.as_deref(), Some(a.as_str()));
        let competing = std::fs::read(root.join("order.txt")).unwrap();
        shown.frame(vec![Shown::button(drop, false)]);
        assert!(shown.gallery.lifted.is_none() && shown.gallery.elsewhere_alert.is_open());
        assert_eq!(std::fs::read(root.join("order.txt")).unwrap(), competing);
        assert_eq!(std::fs::read(Path::new(&h).join("artwork.json")).unwrap().as_slice(), damaged);
        std::mem::drop(shown);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn native_gallery_lifted_stack_uses_one_cover_and_preserves_refresh_cancel_and_reorder() {
        let (mut shown, stack, root) = with_a_stack("lifted-cover-owner");
        let store = Arc::clone(&shown.gallery.store);
        let loose = store.new_folder(None);
        std::fs::write(
            std::path::Path::new(&loose).join("artwork.json"),
            r#"{"name":"Loose","document":{"width":64,"height":32}}"#,
        )
        .unwrap();
        store.move_entry(stack.clone(), 0, None);
        store.move_entry(loose.clone(), 1, None);
        shown.gallery.refresh();
        let original = store.list(Some(stack.clone()));
        assert_eq!(original.len(), 2);
        let source_bytes: Vec<_> = original
            .iter()
            .map(|e| std::fs::read(std::path::Path::new(entry_dir(e)).join("artwork.json")).unwrap())
            .collect();
        let order = || store.list(None).iter().map(|e| entry_dir(e).to_owned()).collect::<Vec<_>>();
        assert_eq!(order(), vec![stack.clone(), loose.clone()]);

        // An actual stack with two saved children, plus a large synthetic
        // metadata list for the native UI's held-frame workload only.
        let mut large = shown.gallery.entries.as_ref().clone();
        let GalleryEntry::Stack { artworks, .. } = &mut large[0] else { panic!("expected stack") };
        let initial_cover = artworks[0].clone();
        for i in 0..4096 {
            artworks.push(GalleryArtwork { dir: format!("{stack}/synthetic-{i}"), ..initial_cover.clone() });
        }
        assert_eq!(artworks.len(), 4098);
        shown.gallery.publish_entries(large);
        let cell_of = |shown: &Shown, dir: &str| -> Rect {
            shown.gallery.drawn_cells.iter().find(|(e, _)| entry_dir(e) == dir).map(|(_, c)| *c).unwrap()
        };
        let hold = |shown: &mut Shown, at: Pos2| {
            assert!(shown.frame(vec![Event::PointerMoved(at), Shown::button(at, true)]).is_none());
            for _ in 0..((HOLD_S + 0.1) * 60.0).ceil() as usize {
                assert!(shown.frame(vec![Event::PointerMoved(at)]).is_none());
            }
        };

        assert!(shown.frame(Vec::new()).is_none());
        let from = Gallery::thumb_box(cell_of(&shown, &stack)).center();
        hold(&mut shown, from);
        assert_eq!(shown.gallery.lifted.as_ref().map(|l| l.0.as_str()), Some(stack.as_str()));
        assert!(matches!(&shown.gallery.lifted_entry, Some(LiftedEntry::Stack(Some(cover)))
            if cover == &initial_cover));
        let initial_picture = shown.gallery.lifted_picture;

        // Publishing a later listing while the hold continues must prefer its
        // current cover without replacing the originally captured fallback.
        let mut refreshed = shown.gallery.entries.as_ref().clone();
        let GalleryEntry::Stack { artworks, .. } = &mut refreshed[0] else { panic!("expected stack") };
        artworks.swap(0, 1);
        artworks[0].width = 32;
        artworks[0].height = 96;
        artworks[0].modified_ms += 1;
        let current_cover = artworks[0].clone();
        assert_ne!(current_cover.dir, initial_cover.dir);
        shown.gallery.publish_entries(refreshed);
        assert!(shown.frame(vec![Event::PointerMoved(from)]).is_none());
        assert_eq!(
            shown.gallery.lifted_picture,
            Gallery::fitted(Gallery::thumb_box(cell_of(&shown, &stack)), &current_cover)
        );
        assert_ne!(shown.gallery.lifted_picture, initial_picture);
        assert!(matches!(&shown.gallery.lifted_entry, Some(LiftedEntry::Stack(Some(cover)))
            if cover == &initial_cover));

        // The source is absent from the intermediate listing, as in the
        // existing between-container fallback. Keep the previous geometry,
        // no new owner, and release over a non-target to make no move.
        let without = shown.gallery.entries.iter().filter(|e| entry_dir(e) != stack).cloned().collect();
        let last_picture = shown.gallery.lifted_picture;
        shown.gallery.publish_entries(without);
        let cancel = pos2(from.x, 5.0);
        assert!(shown.frame(vec![Event::PointerMoved(cancel)]).is_none());
        assert_eq!(shown.gallery.lifted_picture, last_picture);
        assert!(matches!(&shown.gallery.lifted_entry, Some(LiftedEntry::Stack(Some(cover)))
            if cover == &initial_cover));
        assert!(shown.frame(vec![Shown::button(cancel, false)]).is_none());
        assert!(shown.gallery.lifted.is_none() && shown.gallery.lifted_entry.is_none());
        assert_eq!(order(), vec![stack.clone(), loose.clone()]);

        // Ordinary real root reorder uses a fresh actual saved listing
        // (the synthetic layout entries never authorize a move), and the
        // exact stack folder rather than a cover child's identity.
        shown.gallery.refresh();
        assert!(shown.frame(Vec::new()).is_none());
        let from = Gallery::thumb_box(cell_of(&shown, &stack)).center();
        hold(&mut shown, from);
        assert!(matches!(&shown.gallery.lifted_entry, Some(LiftedEntry::Stack(Some(cover)))
            if cover == &initial_cover));
        let target = cell_of(&shown, &loose);
        let onto = pos2(target.right() - 8.0, target.center().y);
        assert!(shown.frame(vec![Event::PointerMoved(onto)]).is_none());
        assert!(shown.frame(vec![Shown::button(onto, false)]).is_none());
        assert!(shown.gallery.lifted.is_none() && shown.gallery.lifted_entry.is_none());
        assert_eq!(order(), vec![loose, stack.clone()]);
        let after = store.list(Some(stack.clone()));
        assert_eq!(after, original, "cover and membership of the real stack are unchanged");
        for (entry, bytes) in after.iter().zip(source_bytes) {
            assert_eq!(std::fs::read(std::path::Path::new(entry_dir(entry)).join("artwork.json")).unwrap(), bytes);
        }
        assert!(matches!(
            LiftedEntry::from_entry(&GalleryEntry::Stack { dir: stack, name: "Empty".into(), artworks: Vec::new() }),
            LiftedEntry::Stack(None)
        ));
        drop(shown);
        drop(store);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn native_gallery_gap_drag_refuses_changed_displayed_marker_before_and_after_aim() {
        use std::{fs, path::Path};
        let root = std::env::temp_dir().join(format!("menrva-gallery-gap-review-{}", std::process::id()));
        let outside = root.with_extension("prior-gap-owners");
        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_dir_all(&outside);
        fs::create_dir(&outside).unwrap();
        let store = ArtworkStore::open(root.to_string_lossy().into_owned());
        let new_artwork = |name: &str| {
            let dir = store.new_folder(None);
            fs::write(
                Path::new(&dir).join("artwork.json"),
                format!(r#"{{"name":"{name}","document":{{"width":64,"height":32}}}}"#),
            )
            .unwrap();
            dir
        };
        let (a, b, c) = (new_artwork("A"), new_artwork("B"), new_artwork("C"));
        for (i, dir) in [&a, &b, &c].into_iter().enumerate() {
            store.move_entry(dir.clone(), i as i64, None);
        }
        let read = ArtworkStore::for_reading(store.root());
        let mut shown = Shown {
            ctx: egui::Context::default(),
            look: Look::default(),
            gallery: Gallery::with_store(store.clone()),
            time: 0.0,
            size: vec2(1200.0, 900.0),
        };
        shown.gallery.locks = root.join("open");
        let displayed = read.list(None);
        let cell =
            |shown: &Shown, dir: &str| *shown.gallery.drawn_cells.iter().find(|(e, _)| entry_dir(e) == dir).unwrap().1;
        let hold = |shown: &mut Shown| {
            shown.frame(Vec::new());
            let from = Gallery::thumb_box(cell(shown, &c)).center();
            shown.frame(vec![Event::PointerMoved(from), Shown::button(from, true)]);
            for _ in 0..((HOLD_S + 0.1) * 60.0).ceil() as usize {
                shown.frame(vec![Event::PointerMoved(from)]);
            }
            assert_eq!(shown.gallery.lifted.as_ref().map(|(d, _)| d.as_str()), Some(c.as_str()));
            assert!(shown.gallery.lifted_onto_source.is_some());
            let left = cell(shown, &a);
            let pointer = pos2(left.right() - 2.0, left.center().y);
            assert!(!Gallery::thumb_box(left).contains(pointer));
            pointer
        };
        let replace_marker = |dir: &str, retained: &str| {
            let marker = Path::new(dir).join("artwork.json");
            let old = fs::read(&marker).unwrap();
            let modified = fs::metadata(&marker).unwrap().modified().unwrap();
            fs::rename(&marker, outside.join(retained)).unwrap();
            fs::write(&marker, &old).unwrap();
            fs::File::options().write(true).open(&marker).unwrap().set_modified(modified).unwrap();
            assert_eq!(fs::read(outside.join(retained)).unwrap(), old);
        };
        let order = fs::read(root.join("order.txt")).unwrap();
        // The visible projection remains identical, but the marker actually
        // read for the right gap anchor was replaced before the first aim.
        let pointer = hold(&mut shown);
        replace_marker(&b, "before-aim.json");
        assert_eq!(read.list(None), displayed);
        shown.frame(vec![Event::PointerMoved(pointer)]);
        assert!(shown.gallery.lifted_gap.as_ref().unwrap().receipt.is_none());
        shown.frame(vec![Shown::button(pointer, false)]);
        assert!(shown.gallery.lifted.is_none() && shown.gallery.elsewhere_alert.is_open());
        assert_eq!(fs::read(root.join("order.txt")).unwrap(), order);

        shown.gallery.elsewhere_alert = crate::alert::Alert::default();
        let pointer = hold(&mut shown);
        shown.frame(vec![Event::PointerMoved(pointer)]);
        assert!(shown.gallery.lifted_gap.as_ref().unwrap().receipt.as_ref().unwrap().still_current());
        replace_marker(&a, "after-aim.json");
        shown.gallery.refresh();
        assert_eq!(read.list(None), displayed);
        shown.frame(Vec::new());
        assert!(!shown.gallery.lifted_gap.as_ref().unwrap().receipt.as_ref().unwrap().still_current());
        shown.frame(vec![Shown::button(pointer, false)]);
        assert!(shown.gallery.lifted.is_none() && shown.gallery.elsewhere_alert.is_open());
        assert_eq!(fs::read(root.join("order.txt")).unwrap(), order);

        shown.gallery.elsewhere_alert = crate::alert::Alert::default();
        let pointer = hold(&mut shown);
        shown.frame(vec![Event::PointerMoved(pointer)]);
        replace_marker(&c, "held-source.json");
        shown.gallery.refresh();
        assert_eq!(read.list(None), displayed);
        assert!(!shown.gallery.lifted_onto_source.as_ref().unwrap().still_current());
        shown.frame(vec![Shown::button(pointer, false)]);
        assert!(shown.gallery.lifted.is_none() && shown.gallery.elsewhere_alert.is_open());
        assert_eq!(fs::read(root.join("order.txt")).unwrap(), order);

        // A fresh, deliberate hold and aim can now reorder the actual rows.
        shown.gallery.elsewhere_alert = crate::alert::Alert::default();
        let pointer = hold(&mut shown);
        shown.frame(vec![Event::PointerMoved(pointer)]);
        shown.frame(vec![Shown::button(pointer, false)]);
        assert!(shown.gallery.lifted.is_none() && !shown.gallery.elsewhere_alert.is_open());
        assert_eq!(read.list(None).iter().map(entry_dir).collect::<Vec<_>>(), [a.as_str(), c.as_str(), b.as_str()]);
        for (dir, retained) in [(&a, "after-aim.json"), (&b, "before-aim.json"), (&c, "held-source.json")] {
            assert_eq!(
                fs::read(Path::new(dir).join("artwork.json")).unwrap(),
                fs::read(outside.join(retained)).unwrap()
            );
        }
        drop(shown);
        drop(read);
        drop(store);
        fs::remove_dir_all(root).unwrap();
        fs::remove_dir_all(outside).unwrap();
    }

    #[test]
    fn native_gallery_direct_back_drop_retains_held_artwork_and_actual_opener_lease() {
        use std::{fs, path::Path};
        let (mut shown, stack, root) = with_a_stack("reviewed-back-drop");
        let outside = root.with_extension("prior-back-owner");
        let _ = fs::remove_dir_all(&outside);
        fs::create_dir(&outside).unwrap();
        let store = Arc::clone(&shown.gallery.store);
        let read = ArtworkStore::for_reading(store.root());
        shown.gallery.stack = Some((stack.clone(), "Pair".into()));
        shown.gallery.refresh();
        shown.whole(Vec::new());
        let displayed = read.list(Some(stack.clone()));
        let source = entry_dir(&displayed[0]).to_owned();
        let doc = Path::new(&source).join("artwork.json");
        let bytes = fs::read(&doc).unwrap();
        let source_pixels = Path::new(&source).join("held-pixels");
        fs::write(&source_pixels, b"actual retained artwork").unwrap();
        let dest = root.join(Path::new(&source).file_name().unwrap());
        let order = fs::read(root.join("order.txt")).unwrap();
        let inside_order = fs::read(Path::new(&stack).join("order.txt")).unwrap();
        let hold = |shown: &mut Shown| {
            shown.whole(Vec::new());
            let cell = *shown.gallery.drawn_cells.iter().find(|(e, _)| entry_dir(e) == source).unwrap().1;
            let from = Gallery::thumb_box(cell).center();
            shown.whole(vec![Event::PointerMoved(from), Shown::button(from, true)]);
            for _ in 0..((HOLD_S + 0.1) * 60.0).ceil() as usize {
                shown.whole(vec![Event::PointerMoved(from)]);
            }
            assert_eq!(shown.gallery.lifted.as_ref().map(|(d, _)| d.as_str()), Some(source.as_str()));
            assert!(shown.gallery.lifted_onto_source.as_ref().unwrap().still_current());
            let pointer = pos2(40., 32.);
            assert!(shown.gallery.back.contains(pointer));
            shown.whole(vec![Event::PointerMoved(pointer)]);
            pointer
        };
        let pointer = hold(&mut shown);
        let modified = fs::metadata(&doc).unwrap().modified().unwrap();
        fs::rename(&doc, outside.join("old-held.json")).unwrap();
        fs::write(&doc, &bytes).unwrap();
        fs::File::options().write(true).open(&doc).unwrap().set_modified(modified).unwrap();
        shown.gallery.refresh();
        assert_eq!(read.list(Some(stack.clone())), displayed);
        // Dwell cannot navigate away on behalf of the replaced source.
        for _ in 0..((menrva_core::GALLERY_SPRING_MS as f64 / 1000.0 + 0.1) * 60.0).ceil() as usize {
            shown.whole(vec![Event::PointerMoved(pointer)]);
        }
        assert_eq!(shown.gallery.folder().as_deref(), Some(stack.as_str()));
        shown.whole(vec![Shown::button(pointer, false)]);
        assert!(shown.gallery.lifted.is_none() && shown.gallery.elsewhere_alert.is_open());
        assert!(doc.exists() && !dest.exists());
        assert_eq!(fs::read(root.join("order.txt")).unwrap(), order);
        assert_eq!(fs::read(Path::new(&stack).join("order.txt")).unwrap(), inside_order);

        // Fresh reviewed source, but a competing editor claims this artwork
        // before release. A direct Back drop has no probe/release window.
        shown.gallery.elsewhere_alert = crate::alert::Alert::default();
        let pointer = hold(&mut shown);
        let mut other = crate::held_artwork::Held::default();
        assert!(other.take(&source, &shown.gallery.locks));
        shown.whole(vec![Shown::button(pointer, false)]);
        assert!(shown.gallery.lifted.is_none() && shown.gallery.elsewhere_alert.is_open());
        assert!(doc.exists() && !dest.exists());
        assert_eq!(fs::read(root.join("order.txt")).unwrap(), order);
        other.keep_only(&[]);

        shown.gallery.elsewhere_alert = crate::alert::Alert::default();
        let pointer = hold(&mut shown);
        shown.whole(vec![Shown::button(pointer, false)]);
        assert!(shown.gallery.lifted.is_none() && !shown.gallery.elsewhere_alert.is_open());
        assert!(!Path::new(&source).exists());
        assert_eq!(fs::read(dest.join("artwork.json")).unwrap(), bytes);
        assert_eq!(fs::read(dest.join("held-pixels")).unwrap(), b"actual retained artwork");
        assert_eq!(fs::read(outside.join("old-held.json")).unwrap(), bytes);
        assert!(
            matches!(read.list(None).first(), Some(GalleryEntry::Artwork { artwork }) if Path::new(&artwork.dir) == dest)
        );
        assert_eq!(read.list(Some(stack.clone())).len(), 1);
        drop(shown);
        drop(read);
        drop(store);
        fs::remove_dir_all(root).unwrap();
        fs::remove_dir_all(outside).unwrap();
    }

    #[test]
    fn native_gallery_drag_out_admission_transfers_only_the_original_held_saved_source() {
        use std::{fs, path::Path};
        let (mut shown, stack, root) = with_a_stack("reviewed-drag-out");
        let store = Arc::clone(&shown.gallery.store);
        shown.gallery.stack = Some((stack, "Pair".into()));
        shown.gallery.refresh();
        shown.frame(Vec::new());
        let dir = entry_dir(&shown.gallery.entries[0]).to_owned();
        let marker = Path::new(&dir).join("artwork.json");
        let bytes = fs::read(&marker).unwrap();
        let modified = fs::metadata(&marker).unwrap().modified().unwrap();
        let hold = |shown: &mut Shown| {
            shown.frame(Vec::new());
            let cell = *shown.gallery.drawn_cells.iter().find(|(entry, _)| entry_dir(entry) == dir).unwrap().1;
            let at = Gallery::thumb_box(cell).center();
            shown.frame(vec![Event::PointerMoved(at), Shown::button(at, true)]);
            for _ in 0..((HOLD_S + 0.1) * 60.0).ceil() as usize {
                shown.frame(vec![Event::PointerMoved(at)]);
            }
            assert_eq!(shown.gallery.lifted.as_ref().map(|(d, _)| d.as_str()), Some(dir.as_str()));
            assert!(shown.gallery.lifted_drag_export.as_ref().unwrap().still_current());
            at
        };
        let displayed = store.published_artwork_at(&dir).unwrap();
        let point = hold(&mut shown);
        // The held row may still be painted from a newly refreshed view,
        // but the native edge-export request belongs to the original lift.
        fs::rename(&marker, root.join("retained-before-edge.json")).unwrap();
        fs::write(&marker, &bytes).unwrap();
        fs::File::options().write(true).open(&marker).unwrap().set_modified(modified).unwrap();
        shown.gallery.refresh();
        assert_eq!(store.published_artwork_at(&dir), Some(displayed.clone()));
        // Same actual terminal admission helper the Windows edge branch
        // calls. No OS drag dispatch is attempted on the test platform.
        shown.gallery.finish_native_drag_out();
        assert!(shown.gallery.dragged_out.is_none() && shown.gallery.elsewhere_alert.is_open());
        assert!(shown.gallery.lifted.is_none() && shown.gallery.lifted_drag_export.is_none());
        shown.frame(vec![Shown::button(point, false)]);
        shown.gallery.elsewhere_alert = crate::alert::Alert::default();

        let point = hold(&mut shown);
        shown.gallery.finish_native_drag_out();
        let request = shown.gallery.dragged_out.take().expect("fresh actual native drag owner");
        assert!(request.still_current());
        assert_eq!(request.artwork().dir, dir);
        assert!(shown.gallery.lifted.is_none() && shown.gallery.lifted_onto_source.is_none());
        // The typed request has the actual held title pins, not merely
        // the reusable dir, and survives the normal lift-state cleanup.
        fs::rename(&marker, root.join("retained-after-edge.json")).unwrap();
        fs::write(&marker, &bytes).unwrap();
        fs::File::options().write(true).open(&marker).unwrap().set_modified(modified).unwrap();
        assert_eq!(store.published_artwork_at(&dir), Some(displayed));
        assert!(!request.still_current());
        assert_eq!(fs::read(root.join("retained-before-edge.json")).unwrap(), bytes);
        assert_eq!(fs::read(root.join("retained-after-edge.json")).unwrap(), bytes);
        shown.frame(vec![Shown::button(point, false)]);
        drop(request);
        drop(shown);
        drop(store);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn native_gallery_onto_drag_keeps_original_card_target_and_held_artwork_before_release() {
        use std::{fs, path::Path};
        let (mut shown, stack, root) = with_a_stack("onto-reviewed-target");
        let outside = root.with_extension("prior-onto-owners");
        let _ = fs::remove_dir_all(&outside);
        fs::create_dir(&outside).unwrap();
        let store = Arc::clone(&shown.gallery.store);
        let source = store.new_folder(None);
        let source_path = Path::new(&source);
        let source_doc = source_path.join("artwork.json");
        let old_source = br#"{"name":"Held","document":{"width":64,"height":32},"changes":1}"#;
        let new_source = br#"{"name":"Held","document":{"width":64,"height":32},"changes":2}"#;
        fs::write(&source_doc, old_source).unwrap();
        fs::write(source_path.join("held-pixels"), b"held artwork bytes").unwrap();
        store.move_entry(stack.clone(), 0, None);
        store.move_entry(source.clone(), 1, None);
        let read = ArtworkStore::for_reading(store.root());
        let target_path = Path::new(&stack);
        let title = fs::read(target_path.join("stack.json")).unwrap();
        let order = fs::read(target_path.join("order.txt")).unwrap();
        let mut children = Vec::new();
        for entry in read.list(Some(stack.clone())) {
            let dir = Path::new(entry_dir(&entry));
            let doc = dir.join("artwork.json");
            let bytes = fs::read(&doc).unwrap();
            let modified = fs::metadata(&doc).unwrap().modified().unwrap();
            fs::write(dir.join("child-pixels"), b"old target pixels").unwrap();
            children.push((dir.file_name().unwrap().to_owned(), bytes, modified));
        }
        let preserve_time = |file: &Path, modified| {
            fs::File::options()
                .write(true)
                .open(file)
                .unwrap()
                .set_times(fs::FileTimes::new().set_modified(modified))
                .unwrap();
        };
        let cell =
            |shown: &Shown, dir: &str| *shown.gallery.drawn_cells.iter().find(|(e, _)| entry_dir(e) == dir).unwrap().1;
        let hold = |shown: &mut Shown| {
            shown.frame(Vec::new());
            let from = Gallery::thumb_box(cell(shown, &source)).center();
            shown.frame(vec![Event::PointerMoved(from), Shown::button(from, true)]);
            for _ in 0..((HOLD_S + 0.1) * 60.0).ceil() as usize {
                shown.frame(vec![Event::PointerMoved(from)]);
            }
            assert_eq!(shown.gallery.lifted.as_ref().map(|(d, _)| d.as_str()), Some(source.as_str()));
            assert!(shown.gallery.lifted_onto_source.is_some());
            let onto = Gallery::thumb_box(cell(shown, &stack)).center();
            shown.frame(vec![Event::PointerMoved(onto)]);
            assert_eq!(shown.gallery.lifted_onto.as_ref().unwrap().dir, stack);
            assert!(shown.gallery.lifted_onto.as_ref().unwrap().receipt.is_some());
            onto
        };
        shown.gallery.refresh();
        let displayed = read.list(None);
        let pointer = hold(&mut shown);
        fs::rename(target_path, outside.join("original-stack")).unwrap();
        fs::create_dir(target_path).unwrap();
        fs::write(target_path.join("stack.json"), &title).unwrap();
        fs::write(target_path.join("order.txt"), &order).unwrap();
        for (name, bytes, modified) in &children {
            let dir = target_path.join(name);
            fs::create_dir(&dir).unwrap();
            let doc = dir.join("artwork.json");
            fs::write(&doc, bytes).unwrap();
            preserve_time(&doc, *modified);
            fs::write(dir.join("child-pixels"), b"new target pixels").unwrap();
        }
        shown.gallery.refresh();
        assert_eq!(read.list(None), displayed);
        // No movement of the pointer: even the exact same card projection
        // must not acquire the replacement native target at release.
        shown.frame(Vec::new());
        let retained = shown.gallery.lifted_onto.as_ref().unwrap().receipt.as_ref().unwrap();
        assert!(!retained.review.still_current());
        let root_order = fs::read(root.join("order.txt")).unwrap();
        shown.frame(vec![Shown::button(pointer, false)]);
        assert!(shown.gallery.lifted.is_none() && shown.gallery.elsewhere_alert.is_open());
        assert_eq!(fs::read(root.join("order.txt")).unwrap(), root_order);
        assert_eq!(fs::read(target_path.join("order.txt")).unwrap(), order);
        assert_eq!(fs::read(&source_doc).unwrap(), old_source);

        // A fresh hover is allowed on the current target. Replacing only
        // that stack descriptor while the pointer dwells must not open
        // another owner or reacquire the aim while the button is still held.
        shown.gallery.elsewhere_alert = crate::alert::Alert::default();
        let pointer = hold(&mut shown);
        fs::rename(target_path.join("stack.json"), outside.join("second-target-descriptor.json")).unwrap();
        fs::write(target_path.join("stack.json"), &title).unwrap();
        for _ in 0..((menrva_core::GALLERY_SPRING_MS as f64 / 1000.0 + 0.1) * 60.0).ceil() as usize {
            shown.frame(vec![Event::PointerMoved(pointer)]);
        }
        assert!(shown.gallery.folder().is_none());
        assert!(shown.gallery.lifted.is_some());
        assert!(shown.gallery.lifted_onto.as_ref().unwrap().receipt.is_none());
        shown.frame(vec![Shown::button(pointer, false)]);
        assert!(shown.gallery.lifted.is_none() && shown.gallery.elsewhere_alert.is_open());
        assert_eq!(fs::read(&source_doc).unwrap(), old_source);
        assert_eq!(fs::read(outside.join("second-target-descriptor.json")).unwrap(), title);
        assert_eq!(fs::read(root.join("order.txt")).unwrap(), root_order);

        // Freshly aim at B, but change the actual held source marker only.
        shown.gallery.elsewhere_alert = crate::alert::Alert::default();
        let pointer = hold(&mut shown);
        let modified = fs::metadata(&source_doc).unwrap().modified().unwrap();
        fs::rename(&source_doc, outside.join("old-held.json")).unwrap();
        fs::write(&source_doc, new_source).unwrap();
        preserve_time(&source_doc, modified);
        shown.gallery.refresh();
        assert_eq!(read.list(None), displayed);
        shown.frame(Vec::new());
        assert!(!shown.gallery.lifted_onto_source.as_ref().unwrap().still_current());
        shown.frame(vec![Shown::button(pointer, false)]);
        assert!(shown.gallery.lifted.is_none() && shown.gallery.elsewhere_alert.is_open());
        assert_eq!(fs::read(&source_doc).unwrap(), new_source);
        assert_eq!(fs::read(root.join("order.txt")).unwrap(), root_order);

        // Another explicit lift and aim may now add the exact current
        // source to the exact new, current destination.
        shown.gallery.elsewhere_alert = crate::alert::Alert::default();
        // Receiving one artwork does not move the existing stack members,
        // even a child currently open in another desktop window.
        let mut other = crate::held_artwork::Held::default();
        let child = target_path.join(&children[0].0).to_string_lossy().into_owned();
        assert!(other.take(&child, &shown.gallery.locks));
        let pointer = hold(&mut shown);
        shown.frame(vec![Shown::button(pointer, false)]);
        assert!(shown.gallery.lifted.is_none() && !shown.gallery.elsewhere_alert.is_open());
        other.keep_only(&[]);
        assert_eq!(read.list(None).len(), 1);
        let inside = read.list(Some(stack.clone()));
        assert_eq!(inside.len(), 3);
        let moved = target_path.join(source_path.file_name().unwrap());
        assert_eq!(Path::new(entry_dir(&inside[0])), moved.as_path());
        assert_eq!(fs::read(moved.join("artwork.json")).unwrap(), new_source);
        assert_eq!(fs::read(moved.join("held-pixels")).unwrap(), b"held artwork bytes");
        assert_eq!(fs::read(outside.join("old-held.json")).unwrap(), old_source);
        for (name, bytes, _) in children {
            assert_eq!(fs::read(target_path.join(&name).join("artwork.json")).unwrap(), bytes);
            assert_eq!(fs::read(target_path.join(&name).join("child-pixels")).unwrap(), b"new target pixels");
            assert_eq!(
                fs::read(outside.join("original-stack").join(&name).join("child-pixels")).unwrap(),
                b"old target pixels"
            );
        }
        drop(shown);
        drop(read);
        drop(store);
        fs::remove_dir_all(root).unwrap();
        fs::remove_dir_all(outside).unwrap();
    }

    #[test]
    fn native_gallery_dwell_stack_cannot_be_replaced_between_open_and_gap_release() {
        use std::{fs, path::Path};
        let (mut shown, stack, root) = with_a_stack("onto-dwell-retained");
        let outside = root.with_extension("prior-dwell-stack");
        let _ = fs::remove_dir_all(&outside);
        fs::create_dir(&outside).unwrap();
        let store = Arc::clone(&shown.gallery.store);
        let source = store.new_folder(None);
        let src = Path::new(&source);
        let saved = br#"{"name":"Carry","document":{"width":64,"height":32}}"#;
        fs::write(src.join("artwork.json"), saved).unwrap();
        store.move_entry(stack.clone(), 0, None);
        store.move_entry(source.clone(), 1, None);
        let read = ArtworkStore::for_reading(store.root());
        let target = Path::new(&stack);
        let title = fs::read(target.join("stack.json")).unwrap();
        let order = fs::read(target.join("order.txt")).unwrap();
        let mut children = Vec::new();
        for entry in read.list(Some(stack.clone())) {
            let dir = Path::new(entry_dir(&entry));
            let doc = dir.join("artwork.json");
            children.push((
                dir.file_name().unwrap().to_owned(),
                fs::read(&doc).unwrap(),
                fs::metadata(&doc).unwrap().modified().unwrap(),
            ));
        }
        let cell =
            |shown: &Shown, dir: &str| *shown.gallery.drawn_cells.iter().find(|(e, _)| entry_dir(e) == dir).unwrap().1;
        let enter = |shown: &mut Shown| {
            shown.frame(Vec::new());
            let from = Gallery::thumb_box(cell(shown, &source)).center();
            shown.frame(vec![Event::PointerMoved(from), Shown::button(from, true)]);
            for _ in 0..((HOLD_S + 0.1) * 60.0).ceil() as usize {
                shown.frame(vec![Event::PointerMoved(from)]);
            }
            let onto = Gallery::thumb_box(cell(shown, &stack)).center();
            shown.frame(vec![Event::PointerMoved(onto)]);
            assert!(shown.gallery.lifted_onto.as_ref().unwrap().receipt.is_some());
            for _ in 0..((menrva_core::GALLERY_SPRING_MS as f64 / 1000.0 + 0.1) * 60.0).ceil() as usize {
                if shown.gallery.folder().as_deref() == Some(stack.as_str()) {
                    break;
                }
                shown.frame(vec![Event::PointerMoved(onto)]);
            }
            assert_eq!(shown.gallery.folder().as_deref(), Some(stack.as_str()));
            assert!(shown.gallery.lifted_into_stack.as_ref().unwrap().review.still_current());
            if let Some((_, since)) = shown.gallery.opening_stack.as_mut() {
                *since = Instant::now() - Duration::from_secs(2);
            }
            shown.frame(Vec::new());
        };
        let gap = |shown: &Shown| {
            let (_, cell) = shown.gallery.drawn_cells.iter().next().unwrap();
            pos2(cell.right() - 2.0, cell.center().y)
        };
        shown.gallery.refresh();
        enter(&mut shown);
        let displayed = read.list(Some(stack.clone()));
        // The target was positively admitted and opened by actual dwell.
        // A new stack at its path appears before the pointer aims inside.
        fs::rename(target, outside.join("original-stack")).unwrap();
        fs::create_dir(target).unwrap();
        fs::write(target.join("stack.json"), &title).unwrap();
        fs::write(target.join("order.txt"), &order).unwrap();
        for (name, bytes, modified) in &children {
            let dir = target.join(name);
            fs::create_dir(&dir).unwrap();
            let doc = dir.join("artwork.json");
            fs::write(&doc, bytes).unwrap();
            fs::File::options()
                .write(true)
                .open(&doc)
                .unwrap()
                .set_times(fs::FileTimes::new().set_modified(*modified))
                .unwrap();
        }
        shown.gallery.refresh();
        assert_eq!(read.list(Some(stack.clone())), displayed);
        assert!(!shown.gallery.lifted_into_stack.as_ref().unwrap().review.still_current());
        shown.frame(Vec::new());
        let pointer = gap(&shown);
        shown.frame(vec![Event::PointerMoved(pointer)]);
        shown.frame(vec![Shown::button(pointer, false)]);
        assert!(shown.gallery.lifted.is_none() && shown.gallery.elsewhere_alert.is_open());
        assert_eq!(fs::read(src.join("artwork.json")).unwrap(), saved);
        assert_eq!(read.list(Some(stack.clone())).len(), 2);
        assert_eq!(fs::read(target.join("order.txt")).unwrap(), order);

        // Leave and explicitly re-enter the now-current stack by the same
        // actual dwell gesture, then commit a current verified gap.
        shown.gallery.elsewhere_alert = crate::alert::Alert::default();
        shown.gallery.leave_stack();
        shown.gallery.leaving_stack = None;
        enter(&mut shown);
        let pointer = gap(&shown);
        shown.frame(vec![Event::PointerMoved(pointer)]);
        assert!(shown.gallery.lifted_gap.as_ref().unwrap().receipt.is_some());
        shown.frame(vec![Shown::button(pointer, false)]);
        assert!(shown.gallery.lifted.is_none() && !shown.gallery.elsewhere_alert.is_open());
        assert_eq!(read.list(Some(stack.clone())).len(), 3);
        assert!(!src.exists());
        assert_eq!(fs::read(target.join(src.file_name().unwrap()).join("artwork.json")).unwrap(), saved);
        for (name, bytes, _) in children {
            assert_eq!(fs::read(outside.join("original-stack").join(name).join("artwork.json")).unwrap(), bytes);
        }
        drop(shown);
        drop(read);
        drop(store);
        fs::remove_dir_all(root).unwrap();
        fs::remove_dir_all(outside).unwrap();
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
                Gallery::thumb_box(*cells.iter().find(|(e, _)| entry_dir(e) == dir).expect("shown").1).center()
            };
            let (from, onto) = (cell(shown, &d), cell(shown, &c));
            shown.page(vec![Event::PointerMoved(from), Shown::button(from, true)]);
            shown.wait_at(from, HOLD_S + 0.1);
            assert!(shown.gallery.lifted.is_some());
            shown.wait_at(onto, 0.1);
            shown.page(vec![Shown::button(onto, false)]);
        };
        let pick = |shown: &mut Shown| {
            shown.gallery.begin_selecting();
            let entries = Arc::clone(&shown.gallery.entries);
            for dir in [&c, &e] {
                shown.gallery.toggle_pick(entries.iter().find(|entry| entry_dir(entry) == dir.as_str()).unwrap());
            }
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
        let row = shown.gallery.entries.iter().find(|e| entry_dir(e) == dir).unwrap().clone();
        shown.gallery.toggle_pick(&row);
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

    #[test]
    fn native_gallery_delete_never_adopts_a_same_visible_row_before_or_after_the_question() {
        use std::{fs, path::Path};
        let (mut shown, _, root) = with_a_stack("delete-before-review");
        let outside = root.with_extension("kept-originals");
        fs::create_dir(&outside).unwrap();
        let dir = shown.gallery.store.new_folder(None);
        let path = Path::new(&dir);
        let doc = path.join("artwork.json");
        let json = |tag| format!(r#"{{"name":"Same","document":{{"width":64,"height":32}},"tag":"{tag}"}}"#);
        let a = json("A");
        let b = json("B");
        let c = json("C");
        fs::write(&doc, &a).unwrap();
        fs::write(path.join("visible-pixels"), b"original red").unwrap();
        let stamp = fs::metadata(&doc).unwrap().modified().unwrap();
        let timestamp = |file: &Path| {
            fs::File::options()
                .write(true)
                .open(file)
                .unwrap()
                .set_times(std::fs::FileTimes::new().set_modified(stamp))
                .unwrap();
        };
        let replace = |retired: &str, bytes: &str, pixels: &[u8]| {
            fs::rename(path, outside.join(retired)).unwrap();
            fs::create_dir(path).unwrap();
            fs::write(&doc, bytes).unwrap();
            timestamp(&doc);
            fs::write(path.join("visible-pixels"), pixels).unwrap();
        };
        shown.gallery.refresh();
        shown.gallery.selecting = true;
        shown.frame(Vec::new());
        let row = |shown: &Shown| shown.gallery.entries.iter().find(|e| entry_dir(e) == dir).unwrap().clone();
        let cell =
            |shown: &Shown| shown.gallery.drawn_cells.iter().find(|(e, _)| entry_dir(e) == dir).unwrap().1.center();
        let displayed = row(&shown);
        let receipt = Arc::clone(&shown.gallery.delete_rows[&dir]);
        let calls = std::rc::Rc::new(std::cell::Cell::new(0usize));
        let called = calls.clone();
        let expected = doc.clone();
        let expected_c = c.clone();
        shown.gallery.deletes = crate::trash::Deletes::new(Box::new(move |actual| {
            assert_eq!(actual.join("artwork.json"), expected);
            assert_eq!(fs::read_to_string(&expected).unwrap(), expected_c);
            called.set(called.get() + 1);
            Err(crate::trash::Refused::Kept)
        }));

        // The replacement arrives after A was drawn but before even the
        // selection tap / Delete's capture. Every displayed field is equal.
        replace("A", &b, b"replacement blue");
        let actual = ArtworkStore::for_reading(shown.gallery.store.root()).list(None);
        assert_eq!(actual.iter().find(|e| entry_dir(e) == dir).unwrap(), &displayed);
        shown.click(cell(&shown));
        assert!(Arc::ptr_eq(&receipt, &shown.gallery.delete_picks[&dir]));
        shown.gallery.refresh();
        assert_eq!(row(&shown), displayed);
        assert!(Arc::ptr_eq(&receipt, &shown.gallery.delete_picks[&dir]), "refresh does not renew consent");
        shown.gallery.act(SelectAction::Delete);
        assert!(!shown.gallery.alert.is_open());
        assert!(shown.gallery.elsewhere_alert.is_open() && shown.gallery.delete_offer.is_empty());
        assert_eq!(calls.get(), 0);
        assert_eq!(fs::read_to_string(&doc).unwrap(), b);
        assert_eq!(fs::read_to_string(outside.join("A/artwork.json")).unwrap(), a);
        assert_eq!(fs::read(outside.join("A/visible-pixels")).unwrap(), b"original red");
        assert_eq!(fs::read(path.join("visible-pixels")).unwrap(), b"replacement blue");

        // Fresh explicitly reviewed B can reach the genuine confirmation.
        shown.gallery.elsewhere_alert = crate::alert::Alert::default();
        shown.frame(Vec::new());
        shown.click(cell(&shown));
        shown.gallery.act(SelectAction::Delete);
        assert!(shown.gallery.alert.is_open() && shown.gallery.delete_offer.len() == 1);
        replace("B", &c, b"third green");
        shown.gallery.alert = crate::alert::Alert::default();
        let offer = std::mem::take(&mut shown.gallery.delete_offer);
        shown.gallery.delete_doomed(offer);
        shown.gallery.end_selecting();
        assert_eq!(calls.get(), 0);
        assert!(shown.gallery.elsewhere_alert.is_open());
        assert_eq!(fs::read_to_string(&doc).unwrap(), c);
        assert_eq!(fs::read_to_string(outside.join("B/artwork.json")).unwrap(), b);

        // A fresh C selection remains valid through an ordinary refresh and
        // its exact approval, not a blanket refusal of identical titles.
        shown.gallery.elsewhere_alert = crate::alert::Alert::default();
        shown.gallery.begin_selecting();
        shown.frame(Vec::new());
        shown.click(cell(&shown));
        shown.gallery.refresh();
        shown.gallery.act(SelectAction::Delete);
        assert!(shown.gallery.alert.is_open());
        shown.gallery.alert = crate::alert::Alert::default();
        let offer = std::mem::take(&mut shown.gallery.delete_offer);
        shown.gallery.delete_doomed(offer);
        assert_eq!(calls.get(), 1);
        assert!(shown.gallery.refused.is_empty() && shown.gallery.asked_for_good.is_empty());
        assert_eq!(fs::read(path.join("visible-pixels")).unwrap(), b"third green");
        assert_eq!(fs::read(outside.join("B/visible-pixels")).unwrap(), b"replacement blue");
        drop(shown);
        fs::remove_dir_all(root).unwrap();
        fs::remove_dir_all(outside).unwrap();
    }

    #[test]
    fn native_gallery_swipe_delete_keeps_original_stack_members_through_refresh() {
        use std::{fs, path::Path};
        let (mut shown, stack, root) = with_a_stack("delete-swiped-previous-stack");
        let outside = root.with_extension("old-member");
        shown.frame(Vec::new());
        let cell_of = |shown: &Shown| *shown.gallery.drawn_cells.iter().find(|(e, _)| entry_dir(e) == stack).unwrap().1;
        let open_swipe = |shown: &mut Shown| {
            shown.drag(cell_of(shown).center(), vec2(-120.0, 0.0));
            shown.settle();
            assert_eq!(shown.gallery.swiped.as_deref(), Some(stack.as_str()));
        };
        let delete_at = |shown: &Shown| {
            let cell = cell_of(shown);
            let frame = Gallery::thumb_box(cell);
            let left = cell.center().x - (SWIPE_PILL.0 * 3.0 + 6.0) / 2.0;
            pos2(left + (SWIPE_PILL.0 + 3.0) * 2.0 + SWIPE_PILL.0 / 2.0, frame.center().y)
        };
        let children = shown.gallery.store.list(Some(stack.clone()));
        let child = Path::new(entry_dir(&children[0]));
        let doc = child.join("artwork.json");
        let bytes = fs::read(&doc).unwrap();
        let stamp = fs::metadata(&doc).unwrap().modified().unwrap();
        open_swipe(&mut shown);
        let displayed = shown.gallery.entries.as_ref().clone();
        let old_review = Arc::clone(&shown.gallery.swipe_delete_review.as_ref().unwrap().1);
        fs::rename(child, &outside).unwrap();
        fs::create_dir(child).unwrap();
        fs::write(&doc, &bytes).unwrap();
        fs::File::options()
            .write(true)
            .open(&doc)
            .unwrap()
            .set_times(std::fs::FileTimes::new().set_modified(stamp))
            .unwrap();
        fs::write(child.join("foreign-pixels"), b"new stack member").unwrap();
        shown.gallery.refresh();
        assert_eq!(shown.gallery.entries.as_ref(), &displayed);
        assert!(Arc::ptr_eq(&old_review, &shown.gallery.swipe_delete_review.as_ref().unwrap().1));
        shown.frame(Vec::new());
        shown.click(delete_at(&shown));
        assert!(!shown.gallery.alert.is_open() && shown.gallery.delete_offer.is_empty());
        assert!(shown.gallery.elsewhere_alert.is_open());
        assert!(shown.gallery.swiped.is_none());
        assert_eq!(fs::read(outside.join("artwork.json")).unwrap(), bytes);
        assert_eq!(fs::read(child.join("foreign-pixels")).unwrap(), b"new stack member");

        // The same stack can be freshly swiped and explicitly consented after review.
        shown.gallery.elsewhere_alert = crate::alert::Alert::default();
        shown.frame(Vec::new());
        open_swipe(&mut shown);
        shown.click(delete_at(&shown));
        assert!(shown.gallery.alert.is_open() && shown.gallery.delete_offer.len() == 1);
        drop(shown);
        fs::remove_dir_all(root).unwrap();
        fs::remove_dir_all(outside).unwrap();
    }

    #[test]
    fn native_gallery_queued_duplicate_preserves_reviewed_marker_and_same_title_saved_source() {
        use std::{fs, path::Path};
        let (mut shown, _, root) = with_a_stack("duplicate-queued-review");
        let outside = root.with_extension("queued-source");
        let _ = fs::remove_dir_all(&outside);
        let alternate = ArtworkStore::open(outside.to_string_lossy().into_owned());
        let store = Arc::clone(&shown.gallery.store);
        let save = |store: &ArtworkStore, color: [f32; 3]| {
            let dir = store.new_folder(None);
            let s = menrva_core::CanvasSession::new(12, 10);
            assert!(s.prepare_offscreen());
            assert!(s.set_name("Same saved title".into())); // i18n: literal — native fixture
            assert!(s.set_background_color(color[0], color[1], color[2], true));
            s.save(dir.clone()).unwrap();
            dir
        };
        let a = save(&store, [1.0, 0.0, 0.0]);
        let b = save(&alternate, [0.0, 0.0, 1.0]);
        let path = Path::new(&a);
        let doc = path.join("artwork.json");
        let red = fs::read(&doc).unwrap();
        let blue = fs::read(Path::new(&b).join("artwork.json")).unwrap();
        assert_ne!(red, blue);
        let stamp = fs::metadata(&doc).unwrap().modified().unwrap();
        let same_time = |path: &Path| {
            fs::File::options()
                .write(true)
                .open(path)
                .unwrap()
                .set_times(fs::FileTimes::new().set_modified(stamp))
                .unwrap();
        };
        same_time(&Path::new(&b).join("artwork.json"));
        let read = ArtworkStore::for_reading(store.root());
        let row = || read.list(None).into_iter().find(|e| entry_dir(e) == a).unwrap();
        let displayed = row();
        let visible_count = read.list(None).len();
        let cell_of = |shown: &Shown| *shown.gallery.drawn_cells.iter().find(|(e, _)| entry_dir(e) == a).unwrap().1;
        let begin_select = |shown: &mut Shown| {
            shown.gallery.begin_selecting();
            shown.frame(Vec::new());
            shown.click(cell_of(shown).center());
            assert_eq!(shown.gallery.picked, std::slice::from_ref(&a));
        };
        let open_swipe = |shown: &mut Shown| {
            shown.frame(Vec::new());
            shown.drag(cell_of(shown).center(), vec2(-120.0, 0.0));
            shown.settle();
            assert_eq!(shown.gallery.swiped.as_deref(), Some(a.as_str()));
        };
        let swipe_duplicate = |shown: &mut Shown| {
            let cell = cell_of(shown);
            let frame = Gallery::thumb_box(cell);
            let left = cell.center().x - (SWIPE_PILL.0 * 3.0 + 6.0) / 2.0;
            shown.click(pos2(left + SWIPE_PILL.0 + 3.0 + SWIPE_PILL.0 / 2.0, frame.center().y));
        };
        let finish = |shown: &mut Shown| {
            let until = Instant::now() + Duration::from_secs(90);
            while !shown.gallery.duplicating.is_empty() {
                assert!(Instant::now() < until, "native duplicate worker completion");
                shown.gallery.duplicated(&shown.ctx.clone());
                std::thread::sleep(Duration::from_millis(10));
            }
            shown.gallery.show_duplicate_notice();
        };
        let notice = |shown: &mut Shown| {
            assert!(shown.gallery.elsewhere_alert.is_open());
            shown.gallery.elsewhere_alert = crate::alert::Alert::default();
        };
        shown.gallery.refresh();
        // Hold the real batch serialization mutex, not a simulated worker.
        // A is explicitly selected and queued before its saved marker changes.
        begin_select(&mut shown);
        let serial = DUPLICATE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        shown.gallery.act(SelectAction::Duplicate);
        assert_eq!(shown.gallery.duplicating.len(), 1);
        fs::rename(&doc, outside.join("original-marker.json")).unwrap();
        fs::write(&doc, &red).unwrap();
        same_time(&doc);
        assert_eq!(row(), displayed, "same directory and identical visible saved revision");
        drop(serial);
        finish(&mut shown);
        notice(&mut shown);
        assert_eq!(read.list(None).len(), visible_count);
        assert_eq!(fs::read(&doc).unwrap(), red);
        assert_eq!(fs::read(outside.join("original-marker.json")).unwrap(), red);

        // Fresh swipe of the current red source, queued by the actual middle
        // pill. A complete blue native artwork then replaces its directory
        // while the queued worker still has not acquired its artwork lease.
        shown.gallery.refresh();
        open_swipe(&mut shown);
        let serial = DUPLICATE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        swipe_duplicate(&mut shown);
        assert_eq!(shown.gallery.duplicating.len(), 1);
        fs::rename(path, outside.join("retained-red")).unwrap();
        fs::rename(&b, path).unwrap();
        assert_eq!(row(), displayed, "same visible native row, distinct saved source");
        drop(serial);
        finish(&mut shown);
        notice(&mut shown);
        assert_eq!(read.list(None).len(), visible_count);
        assert_eq!(fs::read(&doc).unwrap(), blue);
        assert_eq!(fs::read(outside.join("retained-red/artwork.json")).unwrap(), red);

        // A deliberate fresh selection still works. A busy lock must not
        // be treated as authorization to duplicate a closed saved source.
        shown.gallery.refresh();
        begin_select(&mut shown);
        let mut other = crate::held_artwork::Held::default();
        assert!(other.take(&a, &shown.gallery.locks));
        shown.gallery.act(SelectAction::Duplicate);
        finish(&mut shown);
        notice(&mut shown);
        assert_eq!(read.list(None).len(), visible_count);
        other.keep_only(&[]);
        shown.gallery.refresh();
        begin_select(&mut shown);
        shown.gallery.act(SelectAction::Duplicate);
        finish(&mut shown);
        assert!(!shown.gallery.elsewhere_alert.is_open());
        let rows = read.list(None);
        assert_eq!(rows.len(), visible_count + 1);
        let at = rows.iter().position(|e| entry_dir(e) == a).unwrap();
        let copy = entry_dir(&rows[at + 1]).to_owned();
        assert_eq!(fs::read(Path::new(&copy).join("artwork.json")).unwrap(), blue);
        let reopened = menrva_core::CanvasSession::open(copy).unwrap();
        assert!(reopened.prepare_offscreen());
        let pixels = reopened.canvas_thumbnail(12).unwrap();
        assert_eq!((pixels.width, pixels.height), (12, 10));
        assert_eq!(pixels.rgba, [0, 0, 255, 255].repeat(120));
        drop(reopened);
        assert_eq!(fs::read(&doc).unwrap(), blue);
        assert_eq!(fs::read(outside.join("retained-red/artwork.json")).unwrap(), red);
        drop(shown);
        drop(alternate);
        drop(store);
        fs::remove_dir_all(root).unwrap();
        fs::remove_dir_all(outside).unwrap();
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
            shown.gallery.picked.clear();
            shown.gallery.delete_picks.clear();
            let rows = Arc::clone(&shown.gallery.entries);
            for dir in picked {
                shown.gallery.toggle_pick(rows.iter().find(|e| entry_dir(e) == dir.as_str()).unwrap());
            }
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
    fn native_gallery_selection_header_and_more_do_not_materialize_action_rows_each_frame() {
        let (mut shown, stack, root) = with_a_stack("selection-frame-work");
        let store = Arc::clone(&shown.gallery.store);
        let loose = store.new_folder(None);
        let loose_doc = std::path::Path::new(&loose).join("artwork.json");
        let loose_bytes = br#"{"name":"C","document":{"width":64,"height":32}}"#;
        std::fs::write(&loose_doc, loose_bytes).unwrap();
        store.move_entry(loose.clone(), 1, None);
        shown.gallery.refresh();
        let child = shown
            .gallery
            .entries
            .iter()
            .find_map(|e| match e {
                GalleryEntry::Stack { dir, artworks, .. } if dir == &stack => Some(artworks[0].dir.clone()),
                _ => None,
            })
            .unwrap();
        let child_doc = std::path::Path::new(&child).join("artwork.json");
        let child_bytes = std::fs::read(&child_doc).unwrap();
        // A large presentation snapshot in addition to the two real
        // selected owners. No fake row is used for an actual action.
        let mut entries = shown.gallery.entries.as_ref().clone();
        for i in 0..4096 {
            entries.push(GalleryEntry::Artwork {
                artwork: GalleryArtwork {
                    dir: root.join(format!("fixture-row-{i}")).to_string_lossy().into_owned(),
                    name: "Same title".into(),
                    generated_untitled: false,
                    width: 64,
                    height: 32,
                    modified_ms: 0,
                    turns: 0,
                },
            });
        }
        shown.gallery.publish_entries(entries);
        let snapshot = Arc::clone(&shown.gallery.entries);
        shown.gallery.selecting = true;
        shown.gallery.picked = vec![loose.clone(), child, "stale-folder".into(), stack.clone(), stack.clone()];
        let reset = || PICK_UI_WORK.with(|w| w.set((0, 0)));
        let counts = || PICK_UI_WORK.with(|w| w.get());

        // Real wide native Gallery header with all five action buttons.
        // egui may perform multiple passes: every availability query is
        // lightweight, and there must be zero full pick materializations.
        shown.size = vec2(1600., 900.);
        reset();
        for _ in 0..3 {
            shown.page(Vec::new());
        }
        assert_eq!(shown.gallery.header_fit.as_ref().unwrap().buttons.len(), 5);
        assert!(counts().0 > 0);
        assert_eq!(counts().1, 0);
        assert!(Arc::ptr_eq(&shown.gallery.entries, &snapshot));

        // Actual More popup in narrow mode, including its action rows.
        shown.size = vec2(400., 600.);
        shown.gallery.more_open = true;
        reset();
        for _ in 0..3 {
            shown.whole(Vec::new());
        }
        assert_eq!(shown.gallery.header_fit.as_ref().unwrap().more.len(), 5);
        assert!(shown.gallery.more_open);
        assert!(counts().0 > 0);
        assert_eq!(counts().1, 0);

        // Preview is an accepted action and materializes exactly once.
        // Stack children are in native stored order, not pick-click order;
        // repeated and hidden/stale IDs do not inject extra artworks.
        reset();
        shown.gallery.act(SelectAction::Preview);
        assert_eq!(counts(), (1, 1));
        let names: Vec<_> = shown.gallery.preview.as_ref().unwrap().0.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, ["A", "B", "C"]);
        assert!(Arc::ptr_eq(&shown.gallery.entries, &snapshot));
        shown.gallery.preview = None;

        // Changing the published listing invalidates availability naturally:
        // a hidden old selection may not open a delete dialog or materialize
        // action data in the new current view, even though its files exist.
        shown.gallery.publish_entries(
            snapshot.iter().filter(|e| entry_dir(e) != stack && entry_dir(e) != loose).cloned().collect(),
        );
        reset();
        shown.gallery.act(SelectAction::Delete);
        assert_eq!(counts(), (1, 0));
        assert!(!shown.gallery.alert.is_open());
        assert!(shown.gallery.delete_offer.is_empty());
        reset();
        shown.gallery.act(SelectAction::More);
        assert_eq!(counts(), (0, 0));
        assert_eq!(std::fs::read(&loose_doc).unwrap().as_slice(), loose_bytes);
        assert_eq!(std::fs::read(&child_doc).unwrap(), child_bytes);
        drop(shown);
        drop(store);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn native_gallery_stack_selection_keeps_original_target_and_loose_saved_owner_until_merge() {
        use std::{fs, path::Path};
        let (mut shown, stack, root) = with_a_stack("selected-stack-before-dispatch");
        let outside = root.with_extension("previous-stack-owner");
        let _ = fs::remove_dir_all(&outside);
        fs::create_dir(&outside).unwrap();
        let store = Arc::clone(&shown.gallery.store);
        let loose = store.new_folder(None);
        let loose_path = Path::new(&loose);
        let loose_doc = loose_path.join("artwork.json");
        let old_loose = br#"{"name":"Loose","document":{"width":64,"height":32},"changes":1}"#;
        let new_loose = br#"{"name":"Loose","document":{"width":64,"height":32},"changes":2}"#;
        fs::write(&loose_doc, old_loose).unwrap();
        fs::write(loose_path.join("loose-pixels"), b"original loose member").unwrap();
        store.move_entry(stack.clone(), 0, None);
        store.move_entry(loose.clone(), 1, None);
        let read = ArtworkStore::for_reading(store.root());
        let listed = || read.list(None);
        let stack_path = Path::new(&stack);
        let stack_title = fs::read(stack_path.join("stack.json")).unwrap();
        let stack_order = fs::read(stack_path.join("order.txt")).unwrap();
        let children = read.list(Some(stack.clone()));
        assert_eq!(children.len(), 2);
        let mut originals = Vec::new();
        for entry in &children {
            let child = Path::new(entry_dir(entry));
            let doc = child.join("artwork.json");
            let bytes = fs::read(&doc).unwrap();
            let modified = fs::metadata(&doc).unwrap().modified().unwrap();
            fs::write(child.join("child-pixels"), b"original target member").unwrap();
            originals.push((child.file_name().unwrap().to_owned(), bytes, modified));
        }
        let stamp = |file: &Path, modified| {
            fs::File::options()
                .write(true)
                .open(file)
                .unwrap()
                .set_times(fs::FileTimes::new().set_modified(modified))
                .unwrap();
        };
        shown.gallery.refresh();
        shown.gallery.begin_selecting();
        shown.frame(Vec::new());
        let displayed = listed();
        let root_order = fs::read(root.join("order.txt")).unwrap();
        let cell = |shown: &Shown, dir: &str| {
            shown.gallery.drawn_cells.iter().find(|(e, _)| entry_dir(e) == dir).unwrap().1.center()
        };

        // A complete, valid new stack occupies the old name after that
        // original target was drawn, but before the selection tap.
        fs::rename(stack_path, outside.join("original-stack")).unwrap();
        fs::create_dir(stack_path).unwrap();
        fs::write(stack_path.join("stack.json"), &stack_title).unwrap();
        fs::write(stack_path.join("order.txt"), &stack_order).unwrap();
        for (name, bytes, modified) in &originals {
            let dir = stack_path.join(name);
            fs::create_dir(&dir).unwrap();
            let doc = dir.join("artwork.json");
            fs::write(&doc, bytes).unwrap();
            stamp(&doc, *modified);
            fs::write(dir.join("child-pixels"), b"same-looking replacement member").unwrap();
        }
        assert_eq!(listed(), displayed);
        shown.click(cell(&shown, &stack));
        shown.click(cell(&shown, &loose));
        assert!(
            shown.gallery.stack_picks.contains_key(&stack),
            "the old stack-only projection would admit the replacement"
        );
        assert_eq!(shown.gallery.picked, [stack.clone(), loose.clone()]);
        shown.gallery.act(SelectAction::Stack);
        assert!(shown.gallery.elsewhere_alert.is_open() && !shown.gallery.selecting);
        assert_eq!(listed(), displayed);
        assert_eq!(fs::read(root.join("order.txt")).unwrap(), root_order);
        assert_eq!(fs::read(stack_path.join("order.txt")).unwrap(), stack_order);
        assert_eq!(fs::read(&loose_doc).unwrap(), old_loose);

        // A fresh selection of the current actual stack is valid, but its
        // selected loose source's marker changes before Stack dispatch.
        shown.gallery.elsewhere_alert = crate::alert::Alert::default();
        shown.gallery.begin_selecting();
        shown.frame(Vec::new());
        shown.click(cell(&shown, &stack));
        shown.click(cell(&shown, &loose));
        let modified = fs::metadata(&loose_doc).unwrap().modified().unwrap();
        fs::rename(&loose_doc, outside.join("original-loose.json")).unwrap();
        fs::write(&loose_doc, new_loose).unwrap();
        stamp(&loose_doc, modified);
        assert_eq!(listed(), displayed);
        shown.gallery.refresh();
        shown.gallery.act(SelectAction::Stack);
        assert!(shown.gallery.elsewhere_alert.is_open() && !shown.gallery.selecting);
        assert_eq!(fs::read(root.join("order.txt")).unwrap(), root_order);
        assert_eq!(fs::read(stack_path.join("order.txt")).unwrap(), stack_order);
        assert_eq!(fs::read(&loose_doc).unwrap(), new_loose);

        // Review the actual new owners again: the requested native merge
        // is still possible, with exact source and target member bytes.
        shown.gallery.elsewhere_alert = crate::alert::Alert::default();
        shown.gallery.begin_selecting();
        shown.frame(Vec::new());
        shown.click(cell(&shown, &stack));
        shown.click(cell(&shown, &loose));
        shown.gallery.act(SelectAction::Stack);
        assert!(!shown.gallery.selecting && !shown.gallery.elsewhere_alert.is_open());
        assert_eq!(read.list(None).len(), 1);
        assert_eq!(read.list(Some(stack.clone())).len(), 3);
        assert!(!loose_path.exists());
        let moved = stack_path.join(loose_path.file_name().unwrap());
        assert_eq!(fs::read(moved.join("artwork.json")).unwrap(), new_loose);
        assert_eq!(fs::read(moved.join("loose-pixels")).unwrap(), b"original loose member");
        assert_eq!(fs::read(outside.join("original-loose.json")).unwrap(), old_loose);
        assert_eq!(fs::read(stack_path.join("stack.json")).unwrap(), stack_title);
        for (name, bytes, _) in originals {
            assert_eq!(fs::read(stack_path.join(&name).join("artwork.json")).unwrap(), bytes);
            assert_eq!(
                fs::read(stack_path.join(&name).join("child-pixels")).unwrap(),
                b"same-looking replacement member"
            );
            assert_eq!(fs::read(outside.join("original-stack").join(&name).join("artwork.json")).unwrap(), bytes);
            assert_eq!(
                fs::read(outside.join("original-stack").join(&name).join("child-pixels")).unwrap(),
                b"original target member"
            );
        }
        drop(shown);
        drop(read);
        drop(store);
        fs::remove_dir_all(root).unwrap();
        fs::remove_dir_all(outside).unwrap();
    }

    #[test]
    fn native_gallery_reviewed_two_stack_merge_accepts_each_original_child_after_siblings_move() {
        use std::{fs, path::Path};
        let (mut shown, into, root) = with_a_stack("reviewed-two-stack-merge");
        let store = Arc::clone(&shown.gallery.store);
        let make = |name: &str| {
            let dir = store.new_folder(None);
            let doc = format!(r#"{{"name":"{name}","document":{{"width":64,"height":32}}}}"#);
            fs::write(Path::new(&dir).join("artwork.json"), doc.as_bytes()).unwrap();
            fs::write(Path::new(&dir).join("member-pixels"), name.as_bytes()).unwrap();
            (Path::new(&dir).file_name().unwrap().to_owned(), doc, dir)
        };
        let (a_name, a_doc, a) = make("First source");
        let (b_name, b_doc, b) = make("Second source");
        let from = store.stack(vec![a, b]);
        store.rename_stack(from.clone(), "Source pair".into()); // i18n: literal — native fixture title
        store.move_entry(into.clone(), 0, None);
        store.move_entry(from.clone(), 1, None);
        shown.gallery.refresh();
        shown.gallery.begin_selecting();
        shown.frame(Vec::new());
        let cell = |shown: &Shown, dir: &str| {
            shown.gallery.drawn_cells.iter().find(|(e, _)| entry_dir(e) == dir).unwrap().1.center()
        };
        shown.click(cell(&shown, &into));
        shown.click(cell(&shown, &from));
        assert_eq!(shown.gallery.picked, [into.clone(), from.clone()]);
        shown.gallery.act(SelectAction::Stack);
        assert!(!shown.gallery.selecting && !shown.gallery.elsewhere_alert.is_open());
        assert_eq!(store.list(None).len(), 1);
        assert_eq!(store.list(Some(into.clone())).len(), 4);
        assert!(!Path::new(&from).exists());
        let a_moved = Path::new(&into).join(a_name);
        let b_moved = Path::new(&into).join(b_name);
        assert_eq!(fs::read_to_string(a_moved.join("artwork.json")).unwrap(), a_doc);
        assert_eq!(fs::read_to_string(b_moved.join("artwork.json")).unwrap(), b_doc);
        assert_eq!(fs::read(a_moved.join("member-pixels")).unwrap(), b"First source");
        assert_eq!(fs::read(b_moved.join("member-pixels")).unwrap(), b"Second source");
        drop(shown);
        drop(store);
        fs::remove_dir_all(root).unwrap();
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
    fn actual_earlier_copy_publication_does_not_expand_a_selected_stack_merge() {
        use crate::alert::{Alert, Answer};
        use std::path::Path;
        let (mut shown, stack, root) = with_a_stack("selection-earlier-copy-worker");
        let store = shown.gallery.store.clone();
        let source = store.new_folder(Some(stack.clone()));
        let source_path = Path::new(&source);
        {
            let s = menrva_core::CanvasSession::new(32, 32);
            assert!(s.prepare_offscreen(), "actual native GPU required");
            assert!(s.set_name("Earlier in stack".into()));
            s.save(source.clone()).unwrap();
        }
        let old = std::fs::read(source_path.join("artwork.json")).unwrap();
        {
            let s = menrva_core::CanvasSession::open(source.clone()).unwrap();
            assert!(s.prepare_offscreen());
            assert!(s.set_name("Current in stack".into()));
            s.save(source.clone()).unwrap();
        }
        let current = std::fs::read(source_path.join("artwork.json")).unwrap();
        assert_eq!(std::fs::read(source_path.join("previous/artwork.json")).unwrap(), old);
        let loose = store.new_folder(None);
        let loose_bytes = br#"{"name":"Loose","document":{"width":64,"height":32}}"#;
        std::fs::write(Path::new(&loose).join("artwork.json"), loose_bytes).unwrap();
        store.move_entry(stack.clone(), 0, None);
        store.move_entry(loose.clone(), 1, None);
        shown.gallery.refresh();

        // Authorize the real earlier-copy offer, then deliberately delay its
        // worker's publication until both Gallery rows have been selected.
        // This keeps the race deterministic, without fabricating the copy.
        let offer = store.earlier_copy_offer(source.clone()).expect("actual earlier-copy offer");
        let cell = |shown: &Shown, dir: &str| {
            shown
                .gallery
                .drawn_cells
                .iter()
                .find(|(entry, _)| entry_dir(entry) == dir)
                .map(|(_, cell)| cell.center())
                .unwrap()
        };
        shown.gallery.selecting = true;
        shown.frame(Vec::new());
        shown.click(cell(&shown, &stack));
        shown.click(cell(&shown, &loose));
        assert_eq!(shown.gallery.picked, [stack.clone(), loose.clone()]);
        assert!(shown.gallery.stack_picks.contains_key(&stack), "actual stack-selection receipt");
        let visible = Arc::clone(&shown.gallery.entries);

        let worker = store.clone();
        let original = source.clone();
        shown.gallery.earlier_copy_job = Some(EarlierCopyJob::Copying(std::thread::spawn(move || {
            worker.copy_earlier_version_receipt(original, offer)
        })));
        let until = Instant::now() + Duration::from_secs(90);
        while !shown.gallery.earlier_copy_job.as_ref().unwrap().finished() {
            assert!(Instant::now() < until, "actual earlier-copy publication");
            std::thread::sleep(Duration::from_millis(10));
        }
        let read = ArtworkStore::for_reading(store.root());
        let copy = read
            .list(Some(stack.clone()))
            .into_iter()
            .find_map(|entry| match entry {
                GalleryEntry::Artwork { artwork } if artwork.display_name() == "Earlier in stack" => Some(artwork.dir),
                _ => None,
            })
            .expect("worker published actual earlier version");
        let copy_path = Path::new(&copy);
        assert_eq!(std::fs::read(copy_path.join("artwork.json")).unwrap(), old);
        shown.frame(Vec::new());
        shown.gallery.earlier_copy_poll(&shown.ctx.clone());
        assert!(shown.gallery.earlier_copy_job.is_some(), "success prompt waits for Select");
        assert!(!shown.gallery.restore_alert.is_open());
        assert!(Arc::ptr_eq(&shown.gallery.entries, &visible), "old selection was not refreshed");

        // An independent published listing may now include the copy while
        // Select remains active. A visual refresh alone must not adopt it.
        shown.gallery.publish_entries(read.list(None));
        assert!(shown.gallery.selecting);
        assert_eq!(shown.gallery.picked, [stack.clone(), loose.clone()]);
        assert!(shown.gallery.stack_picks.contains_key(&stack));
        assert!(shown.gallery.entries.iter().any(|entry| matches!(entry,
            GalleryEntry::Stack { dir, artworks, .. } if dir == &stack && artworks.iter().any(|a| a.dir == copy))));
        let root_order = std::fs::read(root.join("order.txt")).unwrap();
        let stack_order = std::fs::read(Path::new(&stack).join("order.txt")).unwrap();
        shown.gallery.act(SelectAction::Stack);
        assert!(shown.gallery.elsewhere_alert.is_open(), "stale membership must be disclosed");
        assert!(!shown.gallery.selecting && shown.gallery.picked.is_empty());
        assert_eq!(std::fs::read(root.join("order.txt")).unwrap(), root_order);
        assert_eq!(std::fs::read(Path::new(&stack).join("order.txt")).unwrap(), stack_order);
        assert_eq!(std::fs::read(Path::new(&loose).join("artwork.json")).unwrap().as_slice(), loose_bytes);
        assert_eq!(std::fs::read(source_path.join("artwork.json")).unwrap(), current);
        assert_eq!(std::fs::read(source_path.join("previous/artwork.json")).unwrap(), old);
        assert_eq!(std::fs::read(copy_path.join("artwork.json")).unwrap(), old);
        assert_eq!(read.list(None).len(), 2, "no rejected merge changed Gallery membership");

        // Dismissing the refusal lets the actual earlier-copy completion
        // appear. Show copy is still deliberate, never an automatic open.
        shown.gallery.elsewhere_alert = Alert::default();
        shown.frame(Vec::new());
        shown.gallery.earlier_copy_poll(&shown.ctx.clone());
        assert_eq!(shown.gallery.earlier_copy_destination.as_ref().map(|r| r.path()), Some(copy.as_str()));
        assert_eq!(shown.gallery.restore_alert.asking().unwrap().action, "Show copy");
        shown.gallery.restore_alert = Alert::default();
        shown.gallery.restore_answered(Answer::Action);
        assert_eq!(shown.gallery.folder(), Some(stack.clone()));
        assert_eq!(shown.gallery.earlier_copy_mark.as_ref().map(|(receipt, _)| receipt.path()), Some(copy.as_str()));
        assert!(shown.frame(Vec::new()).is_none());

        // Return to the refreshed root and explicitly select the same rows
        // again. The now-visible copy is part of the renewed stack receipt.
        shown.gallery.leave_stack();
        shown.gallery.leaving_stack = None;
        shown.gallery.selecting = true;
        shown.frame(Vec::new());
        shown.click(cell(&shown, &stack));
        shown.click(cell(&shown, &loose));
        assert_eq!(shown.gallery.picked, [stack.clone(), loose.clone()]);
        assert!(shown.gallery.stack_picks.contains_key(&stack));
        shown.gallery.act(SelectAction::Stack);
        assert!(!shown.gallery.selecting && !shown.gallery.elsewhere_alert.is_open());
        assert_eq!(read.list(None).len(), 1);
        assert_eq!(read.list(Some(stack.clone())).len(), 5);
        assert!(!Path::new(&loose).exists());
        let moved = Path::new(&stack).join(Path::new(&loose).file_name().unwrap());
        assert_eq!(std::fs::read(moved.join("artwork.json")).unwrap().as_slice(), loose_bytes);
        assert_eq!(std::fs::read(source_path.join("artwork.json")).unwrap(), current);
        assert_eq!(std::fs::read(copy_path.join("artwork.json")).unwrap(), old);
        drop(shown);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn native_gallery_selection_keeps_survivors_and_does_not_resurrect_hidden_rows() {
        let (mut shown, stack, root) = with_a_stack("selection-refresh");
        let store = Arc::clone(&shown.gallery.store);
        let artwork = || {
            let dir = store.new_folder(None);
            std::fs::write(
                std::path::Path::new(&dir).join("artwork.json"),
                r#"{"name":"Same name","document":{"width":64,"height":32}}"#,
            )
            .unwrap();
            dir
        };
        let (a, b) = (artwork(), artwork());
        store.move_entry(a.clone(), 1, None);
        store.move_entry(b.clone(), 2, None);
        shown.gallery.refresh();
        shown.gallery.selecting = true;
        shown.frame(Vec::new());
        let cell_of = |shown: &Shown, dir: &str| {
            shown
                .gallery
                .drawn_cells
                .iter()
                .find(|(e, _)| entry_dir(e) == dir)
                .map(|(_, cell)| cell.center())
                .expect("direct visible row")
        };
        shown.click(cell_of(&shown, &a));
        shown.click(cell_of(&shown, &b));
        assert_eq!(shown.gallery.picked, [a.clone(), b.clone()]);
        assert_eq!(shown.gallery.pick().dirs, [a.clone(), b.clone()]);

        // A different window can change visible layout, without changing
        // our deliberate picks. Actions follow the new Gallery order.
        store.move_entry(b.clone(), 0, None);
        shown.gallery.refresh();
        assert!(shown.gallery.selecting);
        assert_eq!(shown.gallery.picked, [a.clone(), b.clone()]);
        assert_eq!(shown.gallery.pick().dirs, [b.clone(), a.clone()]);

        // A moves under a stack in the refreshed view. It remains a real
        // artwork, but the old root row is no longer selected. Its stack
        // isn't implicitly selected either.
        let owned_leaf = std::path::Path::new(&a).file_name().unwrap();
        let moved = std::path::Path::new(&stack).join(owned_leaf);
        store.move_entry(a.clone(), 0, Some(stack));
        assert!(moved.join("artwork.json").is_file());
        assert!(!std::path::Path::new(&a).exists());
        shown.gallery.refresh();
        assert!(shown.gallery.selecting);
        assert_eq!(shown.gallery.picked, std::slice::from_ref(&b));
        assert_eq!(shown.gallery.pick().dirs, std::slice::from_ref(&b));

        // The same folder returns to exactly its former path. A previously
        // hidden pick cannot reappear without a new visible user gesture.
        store.move_entry(moved.to_string_lossy().into_owned(), 1, Some(store.root()));
        assert!(std::path::Path::new(&a).join("artwork.json").is_file());
        shown.gallery.refresh();
        shown.frame(Vec::new());
        assert!(shown.gallery.selecting);
        assert_eq!(shown.gallery.picked, std::slice::from_ref(&b));
        assert_eq!(shown.gallery.pick().dirs, std::slice::from_ref(&b));
        shown.click(cell_of(&shown, &a));
        assert_eq!(shown.gallery.picked, [b.clone(), a.clone()]);
        assert_eq!(shown.gallery.pick().dirs, [b, a]);

        let _ = std::fs::remove_dir_all(root);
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
    fn actual_desktop_restore_confirmation_refuses_the_replaced_earlier_version() {
        let sandbox = std::env::temp_dir().join(format!("menrva-desk-restore-stale-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&sandbox);
        // Like the app's layout, opener locks belong beside the Gallery, not in its catalog.
        let root = sandbox.join("artworks");
        let store = ArtworkStore::open(root.to_string_lossy().into_owned());
        let dir = store.new_folder(None);
        {
            let canvas = menrva_core::CanvasSession::new(32, 32);
            assert!(canvas.prepare_offscreen(), "actual native GPU required");
            // i18n: literal — synthetic artwork title.
            assert!(canvas.set_name("Earlier drawing".into()));
            canvas.save(dir.clone()).unwrap();
        }
        {
            let canvas = menrva_core::CanvasSession::open(dir.clone()).unwrap();
            assert!(canvas.prepare_offscreen());
            // i18n: literal — synthetic artwork title.
            assert!(canvas.set_name("Current drawing".into()));
            canvas.save(dir.clone()).unwrap();
        }
        let path = std::path::Path::new(&dir);
        let current_before = std::fs::read(path.join("artwork.json")).unwrap();
        let mut shown = Shown {
            ctx: egui::Context::default(),
            look: Look::default(),
            gallery: Gallery::with_store(store),
            time: 0.,
            size: vec2(1200., 900.),
        };
        shown.gallery.locks = sandbox.join("fixture-locks");
        shown.frame(Vec::new());
        let cell = shown.gallery.drawn_cells.iter().find(|(e, _)| entry_dir(e) == dir).unwrap().1;
        let at = Gallery::thumb_box(*cell).center();
        let secondary = |pressed| Event::PointerButton {
            pos: at,
            button: PointerButton::Secondary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let right_click = |shown: &mut Shown| {
            shown.frame(vec![Event::PointerMoved(at), secondary(true)]);
            shown.frame(vec![secondary(false)]);
        };

        // Before the first right-click, replace only the actual displayed
        // document marker, with identical bytes and modified timestamp.
        // The older visual projection cannot offer a destructive operation
        // on the replacement even though its title and date still match.
        let displayed = shown.gallery.store.published_artwork_at(&dir).unwrap();
        let earlier_before = std::fs::read(path.join("previous/artwork.json")).unwrap();
        let note_before = std::fs::read(path.join("previous/kept.txt")).unwrap();
        let marker = path.join("artwork.json");
        let modified = std::fs::metadata(&marker).unwrap().modified().unwrap();
        let retained = root.join("retained-visible-document.json");
        std::fs::rename(&marker, &retained).unwrap();
        std::fs::write(&marker, &current_before).unwrap();
        std::fs::File::options().write(true).open(&marker).unwrap().set_modified(modified).unwrap();
        assert_eq!(shown.gallery.store.published_artwork_at(&dir), Some(displayed));
        let order = std::fs::read(root.join("order.txt")).unwrap();
        right_click(&mut shown);
        assert!(shown.gallery.restoring.is_none());
        let notice = shown.gallery.restore_alert.asking().unwrap();
        assert!(notice.alone && notice.message.contains("Nothing was restored."));
        assert_eq!(std::fs::read(&marker).unwrap(), current_before);
        assert_eq!(std::fs::read(&retained).unwrap(), current_before);
        assert_eq!(std::fs::read(path.join("previous/artwork.json")).unwrap(), earlier_before);
        assert_eq!(std::fs::read(path.join("previous/kept.txt")).unwrap(), note_before);
        assert_eq!(std::fs::read(root.join("order.txt")).unwrap(), order);

        // The refusal refreshed only the observed listing. A new deliberate
        // right-click on the now-reviewed owner may offer its earlier version.
        shown.gallery.restore_alert = crate::alert::Alert::default();
        shown.frame(Vec::new());
        right_click(&mut shown);
        assert_eq!(shown.gallery.restoring.as_ref().map(|r| r.path()), Some(dir.as_str()));
        assert_eq!(shown.gallery.restore_alert.asking().unwrap().action, "Restore");
        // A normal save from another session while the native modal waits changes the earlier
        // version at the same path.
        {
            let canvas = menrva_core::CanvasSession::open(dir.clone()).unwrap();
            assert!(canvas.prepare_offscreen());
            // i18n: literal — synthetic artwork title.
            assert!(canvas.set_name("Newer drawing".into()));
            canvas.save(dir.clone()).unwrap();
        }
        let current = std::fs::read(path.join("artwork.json")).unwrap();
        let previous = std::fs::read(path.join("previous/artwork.json")).unwrap();
        let note = std::fs::read(path.join("previous/kept.txt")).unwrap();
        assert_ne!(current, current_before);
        assert_eq!(previous, current_before);
        // Dispatch the actual modal answer just as the native right-click confirmation does.
        shown.gallery.restore_alert = crate::alert::Alert::default();
        shown.gallery.restore_answered(crate::alert::Answer::Action);
        assert!(shown.gallery.restoring.is_none());
        let notice = shown.gallery.restore_alert.asking().unwrap();
        assert!(notice.alone && notice.message.contains("Nothing was restored."));
        assert_eq!(std::fs::read(path.join("artwork.json")).unwrap(), current);
        assert_eq!(std::fs::read(path.join("previous/artwork.json")).unwrap(), previous);
        assert_eq!(std::fs::read(path.join("previous/kept.txt")).unwrap(), note);
        assert_eq!(shown.gallery.store.list(None).len(), 1);

        // The old probe treated an unavailable lock directory as free.
        // A valid native offer cannot start the actual restore without a
        // real lock, nor replace the unrelated file blocking that directory.
        shown.gallery.restore_alert = crate::alert::Alert::default();
        shown.frame(Vec::new());
        right_click(&mut shown);
        assert!(shown.gallery.restoring.is_some());
        let lock_file = sandbox.join("foreign-lock-path");
        std::fs::write(&lock_file, b"existing foreign lock path").unwrap();
        shown.gallery.locks = lock_file.clone();
        shown.gallery.restore_alert = crate::alert::Alert::default();
        shown.gallery.restore_answered(crate::alert::Answer::Action);
        assert!(shown.gallery.restoring.is_none());
        assert!(shown.gallery.restore_alert.asking().unwrap().message.contains("Nothing was restored."));
        assert_eq!(std::fs::read(&lock_file).unwrap(), b"existing foreign lock path");
        assert_eq!(std::fs::read(&marker).unwrap(), current);
        assert_eq!(std::fs::read(path.join("previous/artwork.json")).unwrap(), previous);
        assert_eq!(std::fs::read(path.join("previous/kept.txt")).unwrap(), note);
        assert_eq!(std::fs::read(root.join("order.txt")).unwrap(), order);

        // A legitimate competing desktop opener is also refused.
        shown.gallery.locks = sandbox.join("fixture-locks");
        shown.gallery.restore_alert = crate::alert::Alert::default();
        shown.frame(Vec::new());
        right_click(&mut shown);
        assert!(shown.gallery.restoring.is_some());
        let mut other = crate::held_artwork::Held::default();
        assert!(other.take(&dir, &shown.gallery.locks));
        shown.gallery.restore_alert = crate::alert::Alert::default();
        shown.gallery.restore_answered(crate::alert::Answer::Action);
        assert!(shown.gallery.elsewhere_alert.is_open() && shown.gallery.restoring.is_none());
        assert_eq!(std::fs::read(&marker).unwrap(), current);
        assert_eq!(std::fs::read(path.join("previous/artwork.json")).unwrap(), previous);
        assert_eq!(std::fs::read(path.join("previous/kept.txt")).unwrap(), note);
        other.keep_only(&[]);

        // Fresh explicit current review, actual lease available, exact
        // native previous artwork swapped and the displaced version retained.
        shown.gallery.elsewhere_alert = crate::alert::Alert::default();
        shown.frame(Vec::new());
        right_click(&mut shown);
        assert!(shown.gallery.restoring.is_some());
        shown.gallery.restore_alert = crate::alert::Alert::default();
        shown.gallery.restore_answered(crate::alert::Answer::Action);
        assert!(shown.gallery.restoring.is_none() && !shown.gallery.restore_alert.is_open());
        assert_eq!(std::fs::read(&marker).unwrap(), previous);
        assert_eq!(std::fs::read(path.join("previous/artwork.json")).unwrap(), current);
        assert_eq!(std::fs::read(&retained).unwrap(), current_before);
        assert_eq!(std::fs::read(root.join("order.txt")).unwrap(), order);
        assert!(other.take(&dir, &shown.gallery.locks), "actual restore released its opener lock after completion");
        other.keep_only(&[]);
        drop(shown);
        std::fs::remove_dir_all(sandbox).unwrap();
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
        let locks = root.join("fixture-locks");
        shown.gallery.locks = locks.clone();
        shown.frame(Vec::new());
        let cell = shown.gallery.drawn_cells.iter().find(|(e, _)| entry_dir(e) == dir).unwrap().1;
        let at = Gallery::thumb_box(*cell).center();
        let secondary = |pressed| Event::PointerButton {
            pos: at,
            button: PointerButton::Secondary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        shown.frame(vec![Event::PointerMoved(at), secondary(true)]);
        shown.frame(vec![secondary(false)]);
        assert_eq!(shown.gallery.restoring.as_ref().map(|r| r.path()), Some(dir.as_str()));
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
        let prior = path.join("previous/artwork.json");
        let note = std::fs::read(path.join("previous/kept.txt")).unwrap();
        let order = std::fs::read(root.join("order.txt")).unwrap();
        let replace = |retained: &str| {
            let modified = std::fs::metadata(&prior).unwrap().modified().unwrap();
            std::fs::rename(&prior, root.join(retained)).unwrap();
            std::fs::write(&prior, &old).unwrap();
            std::fs::File::options().write(true).open(&prior).unwrap().set_modified(modified).unwrap();
        };
        let unchanged = |shown: &Shown| {
            assert!(shown.gallery.earlier_copy_job.is_none() && shown.gallery.earlier_copy_offer.is_none());
            assert_eq!(std::fs::read(path.join("artwork.json")).unwrap(), current);
            assert_eq!(std::fs::read(&prior).unwrap(), old);
            assert_eq!(std::fs::read(path.join("previous/kept.txt")).unwrap(), note);
            assert_eq!(std::fs::read(root.join("order.txt")).unwrap(), order);
        };
        let reopen = |shown: &mut Shown| {
            shown.gallery.restore_alert = crate::alert::Alert::default();
            shown.frame(Vec::new());
            shown.frame(vec![Event::PointerMoved(at), secondary(true)]);
            shown.frame(vec![secondary(false)]);
            assert!(shown.gallery.restoring.is_some());
        };
        let refused = |shown: &Shown| {
            unchanged(shown);
            assert!(shown.gallery.restore_alert.asking().unwrap().message.contains("checked Gallery location"));
        };

        // The first question was about an actual kept marker. Equal content
        // in a substitute at the same path cannot start the earlier check.
        replace("retained-before-extra.json");
        answer(&mut shown, crate::alert::Answer::Extra);
        refused(&shown);

        // The actual manifest worker can finish before the UI observes it.
        // A replace during this gap cannot receive a new actionable prompt.
        reopen(&mut shown);
        answer(&mut shown, crate::alert::Answer::Extra);
        let until = Instant::now() + Duration::from_secs(90);
        while !shown.gallery.earlier_copy_job.as_ref().expect("actual earlier-copy worker").finished() {
            assert!(Instant::now() < until);
            std::thread::sleep(Duration::from_millis(10));
        }
        replace("retained-after-check.json");
        shown.frame(Vec::new());
        shown.gallery.earlier_copy_poll(&shown.ctx.clone());
        refused(&shown);

        // The checked confirmation likewise retains the original receipt
        // rather than a reusable path + identical manifest hash.
        reopen(&mut shown);
        answer(&mut shown, crate::alert::Answer::Extra);
        wait(&mut shown);
        assert!(shown.gallery.earlier_copy_offer.is_some());
        replace("retained-before-copy.json");
        answer(&mut shown, crate::alert::Answer::Action);
        refused(&shown);

        // A lock path failure cannot authorize the actual checking worker.
        reopen(&mut shown);
        let blocked = root.join("foreign-lock-path");
        std::fs::write(&blocked, b"unrelated lock path").unwrap();
        shown.gallery.locks = blocked.clone();
        answer(&mut shown, crate::alert::Answer::Extra);
        unchanged(&shown);
        assert!(shown.gallery.restore_alert.asking().unwrap().message.contains("Nothing was copied."));
        assert_eq!(std::fs::read(&blocked).unwrap(), b"unrelated lock path");
        shown.gallery.locks = locks;
        // The second confirmation also cannot dispatch a copy while an
        // actual competing desktop editor holds the source.
        reopen(&mut shown);
        answer(&mut shown, crate::alert::Answer::Extra);
        wait(&mut shown);
        assert!(shown.gallery.earlier_copy_offer.is_some());
        let mut other = crate::held_artwork::Held::default();
        assert!(other.take(&dir, &shown.gallery.locks));
        answer(&mut shown, crate::alert::Answer::Action);
        unchanged(&shown);
        assert!(shown.gallery.elsewhere_alert.is_open());
        other.keep_only(&[]);
        shown.gallery.elsewhere_alert = crate::alert::Alert::default();
        for retained in ["retained-before-extra.json", "retained-after-check.json", "retained-before-copy.json"] {
            assert_eq!(std::fs::read(root.join(retained)).unwrap(), old);
        }

        // Fresh explicit review of the now-current earlier version still
        // supports cancelling its separate confirmation and making a copy.
        reopen(&mut shown);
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
        assert_eq!(shown.gallery.earlier_copy_destination.as_ref().map(|r| r.path()), Some(destination.as_str()));
        let asking = shown.gallery.restore_alert.asking().unwrap();
        assert_eq!(asking.action, "Show copy");
        assert_eq!(asking.first.as_deref(), Some("Done"));
        assert!(shown.gallery.earlier_copy_mark.is_none());
        answer(&mut shown, crate::alert::Answer::Action);
        assert!(shown.gallery.earlier_copy_destination.is_none());
        assert!(shown.frame(Vec::new()).is_none(), "reveal must not open or rename");
        let cell = shown.gallery.drawn_cells.iter().find(|(e, _)| entry_dir(e) == destination).unwrap().1;
        assert_eq!(shown.gallery.artwork_at(Gallery::thumb_box(*cell).center()), Some(destination.clone()));
        assert_eq!(shown.gallery.earlier_copy_mark.as_ref().map(|(r, _)| r.path()), Some(destination.as_str()));
        assert!(shown.gallery.renaming.is_none());
        assert!(shown.gallery.earlier_copy_scroll.is_none());
        drop(shown);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn actual_desktop_earlier_copy_names_current_source_and_retained_copy_without_changing_selection() {
        use crate::alert::{Alert, Answer};
        use std::path::Path;
        let root = std::env::temp_dir().join(format!("menrva-earlier-title-view-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let store = ArtworkStore::open(root.to_string_lossy().into_owned());
        let dir = store.new_folder(None);
        let path = Path::new(&dir);
        let kept_title = "原画 {0} • Earlier étude";
        {
            let s = menrva_core::CanvasSession::new(32, 32);
            assert!(s.prepare_offscreen(), "actual native GPU required");
            assert!(s.set_name(kept_title.into()));
            s.save(dir.clone()).unwrap();
        }
        let old = std::fs::read(path.join("artwork.json")).unwrap();
        {
            let s = menrva_core::CanvasSession::open(dir.clone()).unwrap();
            assert!(s.prepare_offscreen());
            assert!(s.set_name("Current draft".into()));
            s.save(dir.clone()).unwrap();
        }
        assert_eq!(std::fs::read(path.join("previous/artwork.json")).unwrap(), old);

        let dummy = |name: &str, folder: Option<String>| {
            let d = store.new_folder(folder);
            let h = format!(r#"{{"name":"{name}","document":{{"width":32,"height":32}}}}"#);
            std::fs::write(Path::new(&d).join("artwork.json"), h).unwrap();
            d
        };
        let neighbor = dummy("Unrelated root", None);
        let a = dummy("Kept selection", None);
        let b = dummy("Second in stack", None);
        let stack = store.stack(vec![a, b]);
        store.rename_stack(stack.clone(), "Other stack".into());
        let mut shown = Shown {
            ctx: egui::Context::default(),
            look: Look::default(),
            gallery: Gallery::with_store(store.clone()),
            time: 0.,
            size: vec2(1200., 900.),
        };
        shown.gallery.locks = root.join("fixture-locks");
        shown.frame(Vec::new());
        let answer = |shown: &mut Shown, answer| {
            shown.gallery.restore_alert = Alert::default();
            shown.gallery.restore_answered(answer);
        };
        let wait_job = |shown: &Shown| {
            let until = Instant::now() + Duration::from_secs(90);
            while !shown.gallery.earlier_copy_job.as_ref().expect("actual earlier-copy worker").finished() {
                assert!(Instant::now() < until, "actual earlier-copy native worker");
                std::thread::sleep(Duration::from_millis(10));
            }
        };
        let poll = |shown: &mut Shown| shown.gallery.earlier_copy_poll(&shown.ctx.clone());

        // The user's original selection is by the exact saved folder. A
        // name moved in the meantime is not a different artwork. The
        // checked offer is still the historical bytes, but the confirmation
        // should name the *current* source, including authored brace text.
        let source = store.published_artwork_at(&dir).unwrap();
        shown.gallery.offer_restore(&source);
        answer(&mut shown, Answer::Extra);
        wait_job(&shown);
        let renamed_one = "今 {0} / First rename";
        store.rename(dir.clone(), renamed_one.into());
        poll(&mut shown);
        assert_eq!(
            shown.gallery.restore_alert.asking().unwrap().title,
            format!("Copy the earlier version of “{renamed_one}”?")
        );
        assert!(shown.gallery.earlier_copy_offer.is_some());
        let renamed_two = "Second title: {1} 模型";
        store.rename(dir.clone(), renamed_two.into());
        answer(&mut shown, Answer::Action);
        assert!(shown.gallery.earlier_copy_job.is_none(), "a changed label must be shown before acting");
        assert_eq!(
            shown.gallery.restore_alert.asking().unwrap().title,
            format!("Copy the earlier version of “{renamed_two}”?")
        );
        assert!(shown.gallery.earlier_copy_offer.is_some());

        // Reorder the source while the checked offer is showing. The core
        // copy receives its current position, not a previous UI cell index.
        store.move_entry(neighbor.clone(), 0, None);
        store.move_entry(dir.clone(), 1, None);
        let current = std::fs::read(path.join("artwork.json")).unwrap();
        answer(&mut shown, Answer::Action);
        wait_job(&shown);
        let ordered = store.list(None);
        let source_at = ordered.iter().position(|e| entry_dir(e) == dir).unwrap();
        let copy = ordered
            .iter()
            .filter_map(|e| match e {
                GalleryEntry::Artwork { artwork } if artwork.dir != dir && artwork.dir != neighbor => Some(artwork),
                _ => None,
            })
            .next()
            .expect("actual earlier copy");
        let destination = copy.dir.clone();
        assert_eq!(entry_dir(ordered.get(source_at + 1).unwrap()), destination);
        assert_eq!(copy.display_name(), kept_title);
        assert_eq!(std::fs::read(Path::new(&destination).join("artwork.json")).unwrap(), old);

        // After the real native publication succeeded, the source is moved
        // into B. The copy does not move with it and the pending success
        // must not steal B's current Select picks or navigate to the source.
        store.move_entry(dir.clone(), 0, Some(stack.clone()));
        let moved = Path::new(&stack).join(path.file_name().unwrap()).to_string_lossy().into_owned();
        assert!(store.published_artwork_at(&dir).is_none());
        assert_eq!(store.published_artwork_at(&moved).unwrap().display_name(), renamed_two);
        shown.gallery.stack = Some((stack.clone(), "Other stack".into()));
        shown.gallery.refresh();
        let before = Arc::clone(&shown.gallery.entries);
        let picked = entry_dir(before.iter().find(|e| entry_dir(e) != moved).unwrap()).to_owned();
        shown.gallery.selecting = true;
        shown.gallery.picked = vec![picked.clone()];
        poll(&mut shown);
        assert!(shown.gallery.earlier_copy_job.is_some());
        assert!(!shown.gallery.restore_alert.is_open());
        assert_eq!(shown.gallery.folder(), Some(stack.clone()));
        assert_eq!(shown.gallery.picked, vec![picked]);
        assert!(Arc::ptr_eq(&shown.gallery.entries, &before));
        shown.gallery.selecting = false;
        shown.gallery.picked.clear();
        poll(&mut shown);
        assert_eq!(shown.gallery.folder(), Some(stack.clone()));
        assert!(Arc::ptr_eq(&shown.gallery.entries, &before));
        assert_eq!(shown.gallery.earlier_copy_destination.as_ref().map(|r| r.path()), Some(destination.as_str()));
        assert_eq!(
            shown.gallery.restore_alert.asking().unwrap().message,
            format!("“{kept_title}” is now a separate artwork in the Gallery. The original was not changed.")
        );
        answer(&mut shown, Answer::Action);
        assert_eq!(shown.gallery.folder(), None);
        assert_eq!(shown.gallery.earlier_copy_mark.as_ref().map(|(r, _)| r.path()), Some(destination.as_str()));
        let visible = shown
            .gallery
            .entries
            .iter()
            .find_map(|e| match e {
                GalleryEntry::Artwork { artwork } if artwork.dir == destination => Some(artwork),
                _ => None,
            })
            .unwrap();
        assert_eq!(visible.display_name(), kept_title);
        assert_eq!(std::fs::read(Path::new(&moved).join("artwork.json")).unwrap(), current);
        assert_eq!(std::fs::read(Path::new(&moved).join("previous/artwork.json")).unwrap(), old);
        assert_eq!(std::fs::read(Path::new(&destination).join("artwork.json")).unwrap(), old);
        assert!(!shown.gallery.selecting && shown.gallery.picked.is_empty() && shown.gallery.renaming.is_none());

        // Conversely, a source moved while the *check* is outstanding is
        // not at the offered path anymore. Never present an actionable
        // stale-title copy prompt, move the view, or make a second copy.
        shown.gallery.stack = Some((stack.clone(), "Other stack".into()));
        shown.gallery.refresh();
        let source = store.published_artwork_at(&moved).unwrap();
        shown.gallery.offer_restore(&source);
        answer(&mut shown, Answer::Extra);
        wait_job(&shown);
        store.move_entry(moved.clone(), 0, Some(store.root()));
        let returned = Path::new(&store.root()).join(path.file_name().unwrap()).to_string_lossy().into_owned();
        shown.gallery.refresh();
        let before = Arc::clone(&shown.gallery.entries);
        let root_count = store.list(None).len();
        poll(&mut shown);
        assert!(shown.gallery.earlier_copy_offer.is_none());
        assert!(shown.gallery.earlier_copy_job.is_none());
        assert_eq!(shown.gallery.restore_alert.asking().unwrap().title, "Couldn't copy earlier version");
        assert!(shown.gallery.restore_alert.asking().unwrap().message.contains("checked Gallery location"));
        assert_eq!(shown.gallery.folder(), Some(stack));
        assert!(Arc::ptr_eq(&shown.gallery.entries, &before));
        assert_eq!(store.published_artwork_at(&returned).unwrap().display_name(), renamed_two);
        assert_eq!(store.published_artwork_at(&destination).unwrap().display_name(), kept_title);
        assert_eq!(store.list(None).len(), root_count, "no extra earlier copy");
        assert!(!shown.gallery.selecting && shown.gallery.picked.is_empty());
        drop(shown);
        drop(store);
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
            let receipt =
                shown.gallery.store.capture_published_artwork_receipt(&target).expect("actual published row receipt");
            let task = std::thread::spawn(move || Some(receipt));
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
        assert_eq!(shown.gallery.earlier_copy_destination.as_ref().map(|r| r.path()), Some(destination.as_str()));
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

        // A real pinned document is substituted after the worker has returned,
        // before the same-container completion can refresh or name it.
        let target = artwork(Some(stack_b.clone()));
        let retained_before = Path::new(&target).with_extension("retained");
        let marker = Path::new(&target).join("artwork.json");
        let same_bytes = std::fs::read(&marker).unwrap();
        completed(&mut shown, target.clone());
        std::fs::rename(&target, &retained_before).unwrap();
        std::fs::create_dir(&target).unwrap();
        std::fs::write(&marker, &same_bytes).unwrap();
        shown.gallery.earlier_copy_poll(&shown.ctx.clone());
        assert_eq!(shown.gallery.restore_alert.asking().unwrap().title, "Earlier copy unavailable");
        assert!(shown.gallery.earlier_copy_destination.is_none());
        assert!(Arc::ptr_eq(&shown.gallery.entries, &before));
        assert_eq!(shown.gallery.folder(), Some(stack_b.clone()));
        assert_eq!(std::fs::read(&marker).unwrap(), same_bytes);
        assert_eq!(std::fs::read(retained_before.join("artwork.json")).unwrap(), same_bytes);
        shown.gallery.restore_alert = Alert::default();

        completed(&mut shown, destination.clone());
        shown.gallery.earlier_copy_poll(&shown.ctx.clone());
        // Fresh ordering and actual stack name must win, not cached names.
        store.rename_stack(stack_a.clone(), "Renamed target stack".into());
        answer(&mut shown, Answer::Action);
        assert_eq!(shown.gallery.stack, Some((stack_a.clone(), "Renamed target stack".into())));
        assert_eq!(shown.gallery.earlier_copy_mark.as_ref().map(|(r, _)| r.path()), Some(destination.as_str()));
        for _ in 0..3 {
            assert!(shown.frame(Vec::new()).is_none());
        }
        let matching =
            shown.gallery.drawn_cells.iter().filter(|(e, _)| entry_dir(e) == destination).collect::<Vec<_>>();
        assert_eq!(matching.len(), 1, "offscreen exact copy must become visible");
        assert_eq!(shown.gallery.artwork_at(Gallery::thumb_box(*matching[0].1).center()), Some(destination.clone()));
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
        let retained_after = Path::new(&destination).with_extension("retained");
        let marker = Path::new(&destination).join("artwork.json");
        let same_bytes = std::fs::read(&marker).unwrap();
        std::fs::rename(&destination, &retained_after).unwrap();
        std::fs::create_dir(&destination).unwrap();
        std::fs::write(&marker, &same_bytes).unwrap();
        // An ordinary path lookup would admit this identical looking new member.
        assert!(store.published_artwork_at(&destination).is_some());
        answer(&mut shown, Answer::Action);
        assert_eq!(shown.gallery.restore_alert.asking().unwrap().title, "Earlier copy unavailable");
        assert_eq!(std::fs::read(&marker).unwrap(), same_bytes);
        assert_eq!(std::fs::read(retained_after.join("artwork.json")).unwrap(), same_bytes);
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
        assert_eq!(shown.gallery.earlier_copy_mark.as_ref().map(|(r, _)| r.path()), Some(root_copy.as_str()));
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
    fn native_gallery_held_dwell_uses_current_visible_artwork_and_does_not_click_on_release() {
        let (mut shown, stack, root) = with_a_stack("held-visible-dwell");
        shown.gallery.stack = Some((stack, "Pair".into()));
        shown.gallery.refresh();
        shown.whole(Vec::new());
        shown.whole(Vec::new());
        let target = entry_dir(&shown.gallery.entries[0]).to_owned();
        let at = shown.gallery.drawn_cells.iter().find(|(entry, _)| entry_dir(entry) == target).unwrap().1.center();
        assert!(matches!(shown.gallery.held_artwork_at(&shown.ctx, at),
            Some(crate::held_layers::Spring::Artwork { dir, .. }) if dir == target));
        shown.gallery.about = true;
        shown.whole(Vec::new());
        assert!(shown.gallery.held_artwork_at(&shown.ctx, at).is_none(), "visible art behind modal is not a target");
        shown.gallery.about = false;
        shown.whole(Vec::new());
        shown.whole(Vec::new());
        assert!(matches!(shown.gallery.held_artwork_at(&shown.ctx, at),
            Some(crate::held_layers::Spring::Artwork { dir, .. }) if dir == target));

        // A preexisting raw primary press over the artwork cannot activate
        // its ordinary Gallery click when this release belongs to held layers.
        shown.gallery.held_input(true, false);
        assert!(shown.whole_asked(vec![Event::PointerMoved(at), Shown::button(at, true)]).is_none());
        shown.gallery.held_input(true, true);
        assert!(shown.whole_asked(vec![Shown::button(at, false)]).is_none());
        shown.gallery.held_input(false, false);
        assert!(shown.gallery.renaming.is_none());
        shown.whole(Vec::new());
        let crate::held_layers::Spring::Artwork { dir, modified_ms, refresh } =
            shown.gallery.held_artwork_at(&shown.ctx, at).unwrap()
        else {
            panic!("expected visible artwork spring")
        };
        let admitted = shown.gallery.review_held_open(&dir, modified_ms, refresh).unwrap();
        assert_eq!(admitted.path(), target);
        assert!(admitted.still_current());
        let marker = std::path::Path::new(&dir).join("artwork.json");
        let bytes = std::fs::read(&marker).unwrap();
        let modified = std::fs::metadata(&marker).unwrap().modified().unwrap();
        std::fs::rename(&marker, root.join("prior-held-open.json")).unwrap();
        std::fs::write(&marker, &bytes).unwrap();
        std::fs::File::options().write(true).open(&marker).unwrap().set_modified(modified).unwrap();
        assert!(!admitted.still_current());
        assert!(shown.gallery.review_held_open(&dir, modified_ms, refresh).is_none());
        assert!(shown.gallery.elsewhere_alert.is_open());
        drop(admitted);
        drop(shown);
        std::fs::remove_dir_all(root).unwrap();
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
        shown.gallery.begin_share(list.clone(), None, "Pair".into());
        shown.frame(Vec::new());
        let _ = shown.frame(vec![Event::PointerMoved(at), Shown::button(at, true)]);
        assert!(!matches!(shown.frame(vec![Shown::button(at, false)]), Some(Asked::NativeBackup(_))));
        shown.gallery.begin_share(vec![one.clone()], None, "One".into());
        shown.frame(Vec::new());
        let _ = shown.frame(vec![Event::PointerMoved(at), Shown::button(at, true)]);
        let checks = SHARE_SOURCE_CHECKS.with(|work| work.get());
        let Some(Asked::NativeBackup(source)) = shown.frame(vec![Shown::button(at, false)]) else {
            panic!("single native backup source did not dispatch")
        };
        assert_eq!(SHARE_SOURCE_CHECKS.with(|work| work.get()), checks + 1, "dispatch moves its original receipt");
        assert_eq!(source.artwork(), &one);
        assert!(source.still_current());
        let doc = std::path::Path::new(&one.dir).join("artwork.json");
        let mut changed = std::fs::read(&doc).unwrap();
        changed.push(b' ');
        std::fs::write(&doc, changed).unwrap();
        assert!(!source.still_current(), "the later picker must not recapture this new saved source");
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
        shown.gallery.begin_share(vec![one.clone()], None, "ORA".into());
        // Egui's first Area frame is a sizing pass. Establish hover on
        // the actual native Share row before pressing, as a real cursor
        // entering the popover does. The visible format must remain open.
        shown.frame(Vec::new());
        shown.frame(vec![Event::PointerMoved(at)]);
        shown.frame(Vec::new());
        assert!(shown.gallery.sharing.is_some());
        assert!(!shown.gallery.sharing.as_ref().unwrap().models);
        let _ = shown.frame(vec![Shown::button(at, true)]);
        assert!(matches!(shown.frame(vec![Shown::button(at,false)]),
            Some(Asked::Share(a,crate::files::Format::Ora)) if a.artworks().len()==1&&a.artworks().first().is_some_and(|x|x.dir==one.dir)));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn native_gallery_share_operation_reuses_list_and_refuses_changed_model_or_pdf_source() {
        let (mut shown, stack, root) = with_a_stack("share-modal-owner");
        shown.size = vec2(900.0, 550.0);
        let original = shown
            .gallery
            .store
            .list(Some(stack))
            .into_iter()
            .find_map(|entry| match entry {
                GalleryEntry::Artwork { artwork } => Some(artwork),
                _ => None,
            })
            .unwrap();
        let source = std::path::PathBuf::from(&original.dir);
        let marker = source.join("model.obj");
        let doc = source.join("artwork.json");
        let bytes = std::fs::read(&doc).unwrap();
        let modified = std::fs::metadata(&doc).unwrap().modified().unwrap();

        let centre = 450.0;
        shown.gallery.share_button = Rect::from_center_size(pos2(centre, 30.0), vec2(90.0, 35.0));
        let row_height =
            ((550.0_f32 - 69.0 - 65.0 - (SHARE_ROWS.len() as f32 - 1.0)) / SHARE_ROWS.len() as f32).clamp(26.0, 40.0);
        let at = |format| {
            let row = SHARE_ROWS.iter().position(|r| matches!(r, ShareRow::Still(f) if *f == format)).unwrap();
            pos2(centre, 69.0 + 55.0 + (row_height + 1.0) * row as f32 + row_height * 0.5)
        };
        let choose = |shown: &mut Shown, point: Pos2| {
            assert!(shown.frame(Vec::new()).is_none());
            assert!(shown.frame(vec![Event::PointerMoved(point)]).is_none());
            assert!(shown.frame(Vec::new()).is_none());
            assert!(shown.frame(vec![Shown::button(point, true)]).is_none());
            shown.frame(vec![Shown::button(point, false)])
        };
        let ora = at(crate::files::Format::Ora);
        SHARE_SOURCE_CHECKS.with(|checks| checks.set(0));
        shown.gallery.begin_share(vec![original.clone()], None, "One".into());
        let share = shown.gallery.sharing.as_ref().unwrap();
        assert!(!share.models);
        let allocation = share.artworks.as_ptr();
        assert_eq!(SHARE_SOURCE_CHECKS.with(|checks| checks.get()), 1);
        for _ in 0..8 {
            assert!(shown.frame(Vec::new()).is_none());
            assert_eq!(shown.gallery.sharing.as_ref().unwrap().artworks.as_ptr(), allocation);
        }
        assert_eq!(
            SHARE_SOURCE_CHECKS.with(|checks| checks.get()),
            1,
            "passive native format frames must not inspect or clone the list"
        );

        // Same directory and exact artwork.json stamp, but a new model marker.
        // No Gallery refresh was requested, so the final choice must recheck.
        std::fs::write(&marker, b"v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n").unwrap();
        assert_eq!(std::fs::metadata(&doc).unwrap().modified().unwrap(), modified);
        assert!(choose(&mut shown, ora).is_none());
        assert!(shown.gallery.sharing.is_none() && shown.gallery.share_notice_pending);
        assert_eq!(SHARE_SOURCE_CHECKS.with(|checks| checks.get()), 2);
        shown.gallery.show_share_notice();
        assert!(shown.gallery.elsewhere_alert.is_open());
        shown.gallery.elsewhere_alert = crate::alert::Alert::default();

        // Reopening the exact same path must classify its current kind.
        shown.gallery.begin_share(vec![original.clone()], None, "Model".into());
        assert!(shown.gallery.sharing.as_ref().unwrap().models);
        assert!(choose(&mut shown, ora).is_none(), "incompatible model ORA stays disabled");
        shown.gallery.begin_share(vec![original.clone()], None, "Model".into());
        std::fs::remove_file(&marker).unwrap();
        shown.gallery.refresh();
        assert!(shown.frame(Vec::new()).is_none());
        assert!(
            shown.gallery.sharing.is_none() && shown.gallery.share_notice_pending,
            "a known refresh cannot leave stale model eligibility"
        );
        shown.gallery.show_share_notice();
        shown.gallery.elsewhere_alert = crate::alert::Alert::default();

        // Ordinary source still works, including an unrelated equivalent
        // Gallery refresh, and the owned Vec moves rather than being copied.
        shown.gallery.begin_share(vec![original.clone()], None, "One".into());
        let share = shown.gallery.sharing.as_ref().unwrap();
        assert!(!share.models);
        let allocation = share.artworks.as_ptr();
        let checks = SHARE_SOURCE_CHECKS.with(|checks| checks.get());
        shown.gallery.refresh();
        assert!(shown.frame(Vec::new()).is_none());
        assert_eq!(SHARE_SOURCE_CHECKS.with(|work| work.get()), checks + 1);
        assert_eq!(shown.gallery.sharing.as_ref().unwrap().artworks.as_ptr(), allocation);
        let Some(Asked::Share(artworks, crate::files::Format::Ora)) = choose(&mut shown, ora) else {
            panic!("current ordinary artwork did not dispatch")
        };
        assert_eq!(artworks.artworks().as_ptr(), allocation);
        assert_eq!(artworks.artworks(), std::slice::from_ref(&original));
        assert!(artworks.still_current());
        // Once the native formats popup dispatches, a later Save dialog or worker must
        // still hold the original model classification and source revision.
        std::fs::write(&marker, b"v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n").unwrap();
        assert!(!artworks.still_current());
        std::fs::remove_file(&marker).unwrap();

        // The actual animated format row, like a still/PDF row, keeps its
        // original receipt rather than refreshing it when the editor opens.
        let row = SHARE_ROWS.iter().position(|r| matches!(r, ShareRow::Animated(Animated::Gif))).unwrap();
        let at_gif = pos2(centre, 69.0 + 55.0 + (row_height + 1.0) * row as f32 + row_height * 0.5);
        shown.gallery.begin_share(vec![original.clone()], None, "Animated".into());
        let checks = SHARE_SOURCE_CHECKS.with(|work| work.get());
        let Some(Asked::ShareAnimated(animated_source, Animated::Gif)) = choose(&mut shown, at_gif) else {
            panic!("current animation source refused")
        };
        assert_eq!(SHARE_SOURCE_CHECKS.with(|work| work.get()), checks + 1, "dispatch must move the receipt");
        assert_eq!(animated_source.artwork(), &original);
        assert!(animated_source.still_current());
        std::fs::write(&marker, b"v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n").unwrap();
        assert!(!animated_source.still_current());
        std::fs::remove_file(&marker).unwrap();

        // Preserve both normal quality result and cancellation on the same
        // operation, with its list moved exactly rather than rebuilt.
        shown.gallery.begin_share(vec![original.clone()], None, "PDF good".into());
        let allocation = shown.gallery.sharing.as_ref().unwrap().artworks.as_ptr();
        assert!(choose(&mut shown, at(crate::files::Format::Pdf)).is_none());
        shown.gallery.pdf_alert = crate::alert::Alert::default();
        let Some(Asked::SharePdf(artworks, quality, group)) =
            shown.gallery.pdf_share_answered(crate::alert::Answer::First)
        else {
            panic!("current PDF source refused")
        };
        assert_eq!((quality, group.as_str()), (60, "PDF good"));
        assert_eq!(artworks.artworks().as_ptr(), allocation);
        assert_eq!(artworks.artworks(), std::slice::from_ref(&original));
        assert!(artworks.still_current());
        // The retained quality decision survives dispatch, but does not bless a later model.
        std::fs::write(&marker, b"v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n").unwrap();
        assert!(!artworks.still_current());
        std::fs::remove_file(&marker).unwrap();
        shown.gallery.begin_share(vec![original.clone()], None, "PDF cancel".into());
        assert!(choose(&mut shown, at(crate::files::Format::Pdf)).is_none());
        let checks = SHARE_SOURCE_CHECKS.with(|work| work.get());
        shown.gallery.pdf_alert = crate::alert::Alert::default();
        assert!(shown.gallery.pdf_share_answered(crate::alert::Answer::Cancel).is_none());
        assert!(shown.gallery.pdf_for.is_none() && !shown.gallery.share_notice_pending);
        assert_eq!(SHARE_SOURCE_CHECKS.with(|work| work.get()), checks);

        // Actual native PDF format click transfers exactly the same operation
        // to its later quality prompt. A same-path replacement (even same
        // bytes and mtime) cannot inherit that admitted source identity.
        shown.gallery.begin_share(vec![original.clone()], None, "PDF".into());
        let allocation = shown.gallery.sharing.as_ref().unwrap().artworks.as_ptr();
        assert!(choose(&mut shown, at(crate::files::Format::Pdf)).is_none());
        assert!(shown.gallery.sharing.is_none() && shown.gallery.pdf_alert.is_open());
        assert_eq!(shown.gallery.pdf_for.as_ref().unwrap().artworks.as_ptr(), allocation);
        let aside = root.join("retained-original");
        std::fs::rename(&source, &aside).unwrap();
        std::fs::create_dir(&source).unwrap();
        std::fs::write(&doc, &bytes).unwrap();
        std::fs::File::options().write(true).open(&doc).unwrap().set_modified(modified).unwrap();
        assert_eq!(std::fs::metadata(&doc).unwrap().modified().unwrap(), modified);
        shown.gallery.pdf_alert = crate::alert::Alert::default();
        assert!(shown.gallery.pdf_share_answered(crate::alert::Answer::Action).is_none());
        assert!(shown.gallery.pdf_for.is_none() && shown.gallery.share_notice_pending);
        assert_eq!(std::fs::read(aside.join("artwork.json")).unwrap(), bytes);
        assert_eq!(std::fs::read(&doc).unwrap(), bytes);
        drop(shown);
        std::fs::remove_dir_all(root).unwrap();
    }

    fn gallery_pinch_pair(at: Pos2, spacing: f32, phase: egui::TouchPhase) -> Vec<Event> {
        let first = at - vec2(spacing * 0.5, 0.0);
        // Match the native desktop adapter's events: first finger owns
        // the synthetic primary pointer; the other sends only raw Touch.
        let mut events = vec![Event::Touch {
            device_id: egui::TouchDeviceId(1),
            id: egui::TouchId(1),
            phase,
            pos: first,
            force: None,
        }];
        match phase {
            egui::TouchPhase::Start => events.extend([Event::PointerMoved(first), Shown::button(first, true)]),
            egui::TouchPhase::Move => events.push(Event::PointerMoved(first)),
            egui::TouchPhase::End => events.extend([Shown::button(first, false), Event::PointerGone]),
            egui::TouchPhase::Cancel => events.push(Event::PointerGone),
        }
        events.push(Event::Touch {
            device_id: egui::TouchDeviceId(1),
            id: egui::TouchId(2),
            phase,
            pos: at + vec2(spacing * 0.5, 0.0),
            force: None,
        });
        events
    }

    fn expand_gallery_pinch(shown: &mut Shown, at: Pos2) {
        assert!(shown.whole_asked(gallery_pinch_pair(at, 30.0, egui::TouchPhase::Start)).is_none());
        for i in 1..=10 {
            assert!(shown.whole_asked(gallery_pinch_pair(at, 30.0 + i as f32 * 5.0, egui::TouchPhase::Move)).is_none());
        }
        assert!(
            shown.gallery.spreading.as_ref().is_some_and(|source| source.scale >= SPREAD_OPEN),
            "the actual raw two-finger gesture must exceed the opening threshold"
        );
    }

    fn settle_gallery_pinch(shown: &mut Shown, at: Pos2) {
        assert!(shown.whole_asked(gallery_pinch_pair(at, 80.0, egui::TouchPhase::End)).is_none());
        assert!(shown.gallery.swiped.is_none() && shown.gallery.renaming.is_none());
        let (since, _, opens) = shown.gallery.spreading.as_mut().unwrap().let_go.as_mut().unwrap();
        assert!(*opens, "actual gesture decided to open");
        *since = Instant::now().checked_sub(Duration::from_secs(2)).unwrap();
    }

    fn visible_gallery_picture(shown: &Shown, dir: &str) -> Rect {
        shown
            .gallery
            .drawn_cells
            .iter()
            .find_map(|(entry, cell)| match entry {
                GalleryEntry::Artwork { artwork } if artwork.dir == dir => {
                    Some(Gallery::fitted(Gallery::thumb_box(*cell), artwork))
                }
                _ => None,
            })
            .expect("actual visible artwork picture")
    }

    #[test]
    fn native_gallery_pinch_hits_visible_source_and_never_opens_a_missing_target_fallback() {
        let (mut shown, stack, root) = with_a_stack("pinch-current-owner");
        let store = Arc::clone(&shown.gallery.store);
        for _ in 0..16 {
            let dir = store.new_folder(Some(stack.clone()));
            std::fs::write(
                std::path::Path::new(&dir).join("artwork.json"),
                r#"{"name":"Same","document":{"width":64,"height":32}}"#,
            )
            .unwrap();
        }
        shown.size = vec2(500.0, 420.0);
        shown.gallery.stack = Some((stack.clone(), "Pair".into()));
        shown.gallery.refresh();
        shown.whole(Vec::new());
        shown.whole(Vec::new());
        let first = entry_dir(&shown.gallery.entries[0]).to_owned();
        let far = entry_dir(shown.gallery.entries.last().unwrap()).to_owned();
        assert_ne!(first, far);
        assert!(shown.gallery.pictures.contains_key(&first));
        // Native grid scrolls far past the first artwork. Its cached picture
        // rectangle persists (fault witness: recycle that old coordinate).
        shown.gallery.earlier_copy_scroll = Some(Arc::new(store.capture_published_artwork_receipt(&far).unwrap()));
        for _ in 0..3 {
            shown.whole(Vec::new());
        }
        assert!(!shown.gallery.drawn_cells.iter().any(|(entry, _)| entry_dir(entry) == first));
        let picture = visible_gallery_picture(&shown, &far);
        assert!(shown.gallery.pictures.contains_key(&first));
        shown.gallery.pictures.insert(first.clone(), picture);
        let at = picture.center();
        // The old all-entry/pictures lookup would pick first, despite it
        // being offscreen. Actual native pinch must pick far.
        expand_gallery_pinch(&mut shown, at);
        assert_eq!(shown.gallery.spreading.as_ref().unwrap().artwork.dir, far);
        // A different container title is not a different admitted artwork.
        store.rename_stack(stack.clone(), "Current pair".into());
        shown.gallery.refresh();
        shown.whole(gallery_pinch_pair(at, 80.0, egui::TouchPhase::Move));
        assert_eq!(shown.gallery.spreading.as_ref().unwrap().artwork.dir, far);
        settle_gallery_pinch(&mut shown, at);
        shown.whole(Vec::new());
        let (list, index, _, _) = shown.gallery.preview.as_ref().unwrap();
        assert_eq!(list[*index].dir, far);
        shown.whole(key_tap(egui::Key::Escape, egui::Modifiers::NONE));
        assert!(shown.gallery.preview.is_none());

        // Delete the held target after the actual successful gesture,
        // before its settling frame, with no fresh listing requested.
        let at = visible_gallery_picture(&shown, &far).center();
        expand_gallery_pinch(&mut shown, at);
        settle_gallery_pinch(&mut shown, at);
        std::fs::remove_dir_all(&far).unwrap();
        shown.whole(Vec::new());
        assert!(
            shown.gallery.preview.is_none() && shown.gallery.spreading.is_none(),
            "a missing target must not open the first or another artwork"
        );
        assert!(std::path::Path::new(&first).join("artwork.json").is_file());
        drop(shown);
        drop(store);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn native_gallery_pinch_refuses_same_stamp_replacement_and_cancelled_touch_sequence() {
        let (mut shown, stack, root) = with_a_stack("pinch-replacement-owner");
        shown.gallery.stack = Some((stack.clone(), "Pair".into()));
        shown.gallery.refresh();
        shown.whole(Vec::new());
        shown.whole(Vec::new());
        let target = entry_dir(&shown.gallery.entries[1]).to_owned();
        let at = visible_gallery_picture(&shown, &target).center();
        expand_gallery_pinch(&mut shown, at);
        settle_gallery_pinch(&mut shown, at);
        let doc = std::path::Path::new(&target).join("artwork.json");
        let bytes = std::fs::read(&doc).unwrap();
        let time = std::fs::metadata(&doc).unwrap().modified().unwrap();
        let retained = root.join("retained-pinch-source");
        std::fs::rename(&target, &retained).unwrap();
        std::fs::create_dir(&target).unwrap();
        std::fs::write(&doc, &bytes).unwrap();
        std::fs::File::options().write(true).open(&doc).unwrap().set_modified(time).unwrap();
        assert_eq!(std::fs::metadata(&doc).unwrap().modified().unwrap(), time);
        // Same path, title, data and timestamp is not the admitted folder.
        shown.whole(Vec::new());
        assert!(shown.gallery.preview.is_none() && shown.gallery.spreading.is_none());
        assert_eq!(std::fs::read(retained.join("artwork.json")).unwrap(), bytes);
        assert_eq!(std::fs::read(&doc).unwrap(), bytes);

        shown.gallery.refresh();
        shown.whole(Vec::new());
        let at = visible_gallery_picture(&shown, &target).center();
        expand_gallery_pinch(&mut shown, at);
        // A known new artwork revision cancels the ongoing gesture before it
        // can bind to the changed owner, without waiting for the final release.
        shown.gallery.store.rename(target.clone(), "Changed title".into());
        shown.gallery.refresh();
        shown.whole(gallery_pinch_pair(at, 80.0, egui::TouchPhase::Move));
        assert!(shown.gallery.spreading.is_none() && shown.gallery.spread_blocked);
        shown.whole(gallery_pinch_pair(at, 80.0, egui::TouchPhase::End));
        assert!(!shown.gallery.spread_blocked && shown.gallery.preview.is_none());

        let at = visible_gallery_picture(&shown, &target).center();
        expand_gallery_pinch(&mut shown, at);
        let third = |phase| Event::Touch {
            device_id: egui::TouchDeviceId(1),
            id: egui::TouchId(3),
            phase,
            pos: at + vec2(0.0, 16.0),
            force: None,
        };
        shown.whole(vec![third(egui::TouchPhase::Start)]);
        assert!(shown.gallery.spreading.is_none() && shown.gallery.spread_blocked);
        shown.whole(vec![third(egui::TouchPhase::End)]);
        shown.whole(gallery_pinch_pair(at, 80.0, egui::TouchPhase::Move));
        assert!(
            shown.gallery.spreading.is_none() && shown.gallery.spread_blocked,
            "a continuing cancelled multi-touch sequence cannot begin another pinch"
        );
        shown.whole(gallery_pinch_pair(at, 80.0, egui::TouchPhase::End));
        assert!(!shown.gallery.spread_blocked);
        assert!(shown.gallery.preview.is_none());

        // A fresh valid two-finger start is still accepted. Native cancelled
        // ending is not interpreted as a willing release at the large spread.
        expand_gallery_pinch(&mut shown, at);
        shown.whole(gallery_pinch_pair(at, 80.0, egui::TouchPhase::Cancel));
        shown.whole(Vec::new());
        assert!(shown.gallery.preview.is_none() && shown.gallery.spreading.is_none());
        assert!(!shown.gallery.spread_blocked);
        drop(shown);
        std::fs::remove_dir_all(root).unwrap();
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
