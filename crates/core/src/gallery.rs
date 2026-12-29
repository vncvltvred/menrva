//! The gallery's artworks, the same in every app: one folder each (see project.rs for what is
//! inside) in the app's artworks folder, some in stacks (a folder of them, named in stack.json).
//! Each folder keeps the order of what is in it in order.txt: new folders go first, newest first,
//! and keep their place from then on, so changing an artwork doesn't move it; only a drag does.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

// Linux Finder receipts use O_PATH and procfs; other platforms have no Finder route.
#[cfg(target_os = "linux")]
pub mod finder;

const ARTWORK_FILE: &str = "artwork.json";
/// An artwork's time-lapse's folder, in its own (see `timelapse.rs`).
const TIME_LAPSE: &str = "timelapse";
/// The note a new artwork's folder holds from when the gallery makes it ([`ArtworkStore::new_folder`])
/// until its first save is in place, saying which run of the app (its process) made it: the folder
/// is a new canvas's, not saved yet. Only a folder holding it is ever taken away unsaved (see
/// [`sweep_unsaved`]): one an earlier version made, a copy, a stack, and anyone's own hold none.
pub(crate) const UNSAVED: &str = "unsaved.new";
/// How long after anything in it last changed a new canvas's folder left before its first save
/// stays before the gallery takes it away (see [`sweep_unsaved`]): a week. A new canvas another run
/// of the app has open (a second window on a computer) is left alone while it is worked on, and
/// times put out by hours (a clock set again, summer time on a memory card, a copy or a sync that
/// keeps the times it found) can't make one worked on lately look left.
const UNSAVED_KEPT: Duration = Duration::from_secs(7 * 24 * 60 * 60);
/// The end of the name a folder the sweep takes away goes by while it is looked at once more and
/// taken (see [`sweep_unsaved`]): `.<its name>.gone`, a name the gallery never gives a folder.
const GONE: &str = ".gone";
/// The end of the name something deleted goes by in the gallery's own folder while it is removed (see
/// [`ArtworkStore::delete`]): `.<a fresh name>.deleted`, which the gallery never lists.
const DELETED: &str = ".deleted";
/// How long nothing in a folder an import noted (see [`MAKING`]) must have changed before the gallery
/// takes it away half made, its note held by no run of the app (see [`sweep_imports`]): a day.
const IMPORT_KEPT: Duration = Duration::from_secs(24 * 60 * 60);
const STACK_FILE: &str = "stack.json";
/// The folders' order, one name a line, first first.
const ORDER_FILE: &str = "order.txt";
/// The same per-file admission bound for the Gallery reader/writer and
/// detached read-only Finder. An admitted saved order is not a lesser
/// format merely because it is opened by search.
const MAX_ORDER_BYTES: usize = 16 * 1024 * 1024;
/// A file an import keeps in the folder it is making an artwork in until it is done, saying which
/// run of the app (its process) makes it: the folder isn't an artwork until it goes, and one left by
/// a run that has ended (the app stopped mid-import) is taken away by the gallery a day on, unless
/// it got to its end (see [`sweep_imports`]).
pub(crate) const MAKING: &str = "making.run";
/// Native backup restore is verified before publication. An uncertain or
/// interrupted stage is retained hidden, never auto-published or expired
/// by the generic import sweep. The original portable archive stays intact.
const NATIVE_BACKUP_RESTORE: &str = "menrva-native-backup-restore/1";
/// The note earlier versions keep instead of [`MAKING`], read as it is. They take away every folder
/// another run left it in, whole or not: one this version left under that name (the app stopped just
/// as an import ended), opened by one of them, was a whole artwork lost. Under a name of its own they
/// never see it, and show an artwork whose document is written (written last).
pub(crate) const IMPORTING: &str = "import.run";
/// The artworks the gallery can't show that the person has been told of (see
/// [`ArtworkStore::take_unreadable_said`]): their folders, one a line, from the gallery's own.
const UNREADABLE_TOLD: &str = "unreadable.txt";
const UNTITLED: &str = crate::message!("Untitled Artwork");
const STACK: &str = "Stack";
/// The stack the gallery's recovery puts what it finds in.
const RECOVERED: &str = "Recovered Artworks";

/// Whether the folder `dir` is noted as being made (see [`MAKING`]).
fn being_made(dir: &Path) -> bool {
    [MAKING, IMPORTING]
        .iter()
        .any(|name| !matches!(fs::symlink_metadata(dir.join(name)), Err(e) if e.kind() == std::io::ErrorKind::NotFound))
}

/// Whether a run of the app holds the import's note in `dir` now (see [`Importing::begin`]): the
/// import is under way, in this run or another. A note no run holds, or one that can't be held
/// where it is kept, says nothing.
fn note_held(dir: &Path) -> bool {
    fs::File::open(dir.join(MAKING)).is_ok_and(|f| matches!(f.try_lock(), Err(fs::TryLockError::WouldBlock)))
}

/// The folder `dir` holds an artwork now (its first save in place, or an import's or a copy's
/// document written): no longer noted as a new canvas's (see [`UNSAVED`]).
pub(crate) fn artwork_made(dir: &Path) {
    match fs::remove_file(dir.join(UNSAVED)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => log::warn!("a new artwork's note: {e}"),
        _ => {}
    }
}

/// Held while the gallery's order or its folders are changed, or its order read to be kept, by any
/// opened Gallery store in the app: one never writes over what another just kept with an older
/// copy, nor takes away a stack another is putting an artwork in. The widget only observes.
/// A thread holding it may take it again.
static KEEPING: parking_lot::ReentrantMutex<()> = parking_lot::const_reentrant_mutex(());

fn keeping() -> parking_lot::ReentrantMutexGuard<'static, ()> {
    KEEPING.lock()
}

/// A saved artwork: its folder, its name and size, when it was last changed (milliseconds since
/// 1970), and how many quarter turns clockwise it shows turned by (its thumbnail is kept so), as
/// its canvas was left.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct GalleryArtwork {
    pub dir: String,
    /// Literal stored name (used by filename/export and plugin routes).
    pub name: String,
    /// True only for a verified explicit generated-title receipt.
    pub generated_untitled: bool,
    pub width: u32,
    pub height: u32,
    pub modified_ms: i64,
    pub turns: u32,
}

impl GalleryArtwork {
    /// The name shown by the native gallery, not the name used for file custody.
    pub fn display_name(&self) -> String {
        crate::artwork_title::display(&self.name, self.generated_untitled)
    }
}

/// Something the gallery shows: an artwork, or a stack of them (in their own order).
#[derive(Clone, Debug, PartialEq, uniffi::Enum)]
pub enum GalleryEntry {
    Artwork { artwork: GalleryArtwork },
    Stack { dir: String, name: String, artworks: Vec<GalleryArtwork> },
}

/// A listing's visible rows, and whether its owned inventory was complete. An absent direct
/// stack is separate from an incomplete, inaccessible or foreign listing.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct GalleryListStatus {
    pub entries: Vec<GalleryEntry>,
    pub complete: bool,
    /// No actual child directory in a verified complete, named direct stack.
    pub empty_stack: bool,
    pub missing_stack: bool,
}

impl GalleryEntry {
    fn dir(&self) -> &str {
        match self {
            GalleryEntry::Artwork { artwork } => &artwork.dir,
            GalleryEntry::Stack { dir, .. } => dir,
        }
    }
}

/// Under this wide a window the gallery's columns go by its width, not by which way it is turned.
const GALLERY_NARROW: f32 = 600.0;
/// The width a column takes in a narrow window, one column more than fit.
const GALLERY_COLUMN: f32 = 256.0;

/// How many columns the gallery's grid has in a window `width` wide (`landscape`: wider than
/// tall): three upright and four on its side; a narrower window (beside another, or a phone) one
/// more than fit 256 wide, so its artworks stay a size to see: two on a phone upright.
#[uniffi::export]
pub fn gallery_columns(width: f32, landscape: bool) -> u32 {
    if width < GALLERY_NARROW {
        (width / GALLERY_COLUMN).floor().max(0.0) as u32 + 1
    } else if landscape {
        4
    } else {
        3
    }
}

/// One of the buttons in the gallery's title row (in its capsule, or More's list).
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum GalleryAction {
    Select,
    Import,
    Photo,
    Stack,
    Preview,
    Share,
    Duplicate,
    Delete,
    /// The rest, in a list under it.
    More,
}

/// A button in the capsule: what it does, its name, how wide it is.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct GalleryButton {
    pub action: GalleryAction,
    pub label: String,
    pub width: f32,
}

/// The gallery's title row laid out for the window: the capsule's buttons (`more` holds those
/// that don't fit, in More's list), where the capsule's left edge is and how wide it is, and the
/// title's size as a share of its own (it shrinks to fit beside the capsule, never under 0.3) and
/// the most it may be wide (past that, at 0.3, it is cut short).
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct GalleryHeaderFit {
    pub buttons: Vec<GalleryButton>,
    pub more: Vec<GalleryAction>,
    pub capsule_left: f32,
    pub capsule_width: f32,
    pub title_scale: f32,
    pub title_room: f32,
}

/// Under this wide a window, More alone holds every button.
const HEADER_NARROW: f32 = 440.0;
/// The room right of the title, + left out, that all the buttons need; and selecting.
const HEADER_ROOM_ALL: f32 = 300.0;
const HEADER_ROOM_ALL_SELECTING: f32 = 560.0;
/// The window's edge to + (or Select's round button that ends it), how wide that is, and the gap
/// before it (13 selecting); the title's gap before the capsule; how small the title may shrink.
const HEADER_END: f32 = 20.0;
const HEADER_ROUND: f32 = 44.0;
const HEADER_TITLE_GAP: f32 = 12.0;
const HEADER_TITLE_LEAST: f32 = 0.3;
/// More alone in the capsule (its glyph, no name).
pub const GALLERY_MORE_ALONE: f32 = 56.0;

fn button(action: GalleryAction) -> GalleryButton {
    let (label, width) = match action {
        GalleryAction::Select => ("Select", 69.0),
        GalleryAction::Import => ("Import", 71.0),
        GalleryAction::Photo => ("Photo", 66.0),
        GalleryAction::Stack => ("Stack", 65.0),
        GalleryAction::Preview => ("Preview", 80.0),
        GalleryAction::Share => ("Share", 65.0),
        GalleryAction::Duplicate => ("Duplicate", 91.0),
        GalleryAction::Delete => ("Delete", 70.0),
        GalleryAction::More => ("More", 61.0),
    };
    GalleryButton { action, label: label.to_owned(), width }
}

/// The gallery's title row in a window `width` wide (`landscape`: wider than tall): the title
/// starts `title_x` in and is `title_width` wide at its own size (36), `selecting` or not, in a
/// stack or not. With room, every button shows (selecting, all five only on a window on its side);
/// with less, some and More; under 440 wide, More alone. The title then shrinks to fit.
#[uniffi::export]
pub fn gallery_header_fit(
    width: f32,
    title_x: f32,
    title_width: f32,
    selecting: bool,
    landscape: bool,
    in_stack: bool,
) -> GalleryHeaderFit {
    use GalleryAction::*;
    let room = width - (title_x + title_width) - HEADER_ROUND;
    let all: Vec<GalleryAction> = if !selecting {
        vec![Select, Import, Photo]
    } else if in_stack {
        vec![Preview, Share, Duplicate, Delete]
    } else {
        vec![Stack, Preview, Share, Duplicate, Delete]
    };
    let (shown, more): (Vec<GalleryAction>, Vec<GalleryAction>) = if width < HEADER_NARROW {
        (vec![More], all)
    } else if (selecting && landscape && room >= HEADER_ROOM_ALL_SELECTING) || (!selecting && room >= HEADER_ROOM_ALL) {
        (all, Vec::new())
    } else if selecting {
        // More's list in its own order: Preview, Stack (none in a stack), Duplicate
        let more = if in_stack { vec![Preview, Duplicate] } else { vec![Preview, Stack, Duplicate] };
        (vec![Share, Delete, More], more)
    } else {
        (vec![Select, More], vec![Import, Photo])
    };
    let mut buttons: Vec<GalleryButton> = shown.into_iter().map(button).collect();
    if let [alone] = buttons.as_mut_slice()
        && alone.action == More
    {
        alone.width = GALLERY_MORE_ALONE;
    }
    let capsule_width: f32 = buttons.iter().map(|b| b.width).sum();
    let gap = if selecting { 13.0 } else { 12.0 };
    let capsule_left = width - HEADER_END - HEADER_ROUND - gap - capsule_width;
    let title_room = (capsule_left - HEADER_TITLE_GAP - title_x).max(0.0);
    let title_scale = if title_width > 0.0 { (title_room / title_width).clamp(HEADER_TITLE_LEAST, 1.0) } else { 1.0 };
    GalleryHeaderFit { buttons, more, capsule_left, capsule_width, title_scale, title_room }
}

/// How long a dragged artwork rests on a stack, or on the way back out of the stack open (its
/// title), before that opens with the drag going on, milliseconds.
pub const GALLERY_SPRING_MS: i64 = 600;

#[uniffi::export]
pub fn gallery_spring_ms() -> i64 {
    GALLERY_SPRING_MS
}

/// What a drag in the gallery rests on, for what opens when rested on long enough: a stack (by
/// folder), or "" the way back out of the stack open.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DragRest {
    /// What it rests on, since when (milliseconds), and whether that has opened already.
    on: Option<(String, i64, bool)>,
}

impl DragRest {
    /// The drag is over `on` (none: over nothing that opens) at `now_ms`: true the moment it has
    /// rested there `GALLERY_SPRING_MS`, once; moved off and back, it waits again.
    pub fn over(&mut self, on: Option<&str>, now_ms: i64) -> bool {
        let Some(on) = on else {
            self.on = None;
            return false;
        };
        match &mut self.on {
            Some((was, since, opened)) if was == on => {
                if !*opened && now_ms - *since >= GALLERY_SPRING_MS {
                    *opened = true;
                    return true;
                }
                false
            }
            _ => {
                self.on = Some((on.to_owned(), now_ms, false));
                false
            }
        }
    }

    /// What it rests on and has not opened yet.
    pub fn resting_on(&self) -> Option<&str> {
        self.on.as_ref().filter(|(_, _, opened)| !opened).map(|(on, _, _)| on.as_str())
    }

    /// How long until what it rests on opens (none: nothing to wait for).
    pub fn waiting(&self, now_ms: i64) -> Option<i64> {
        self.on
            .as_ref()
            .filter(|(_, _, opened)| !opened)
            .map(|(_, since, _)| (since + GALLERY_SPRING_MS - now_ms).max(0))
    }
}

/// What Select's actions act on, the same in every app.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct GalleryPick {
    /// The entries picked (folders), in the order shown: what Duplicate and Delete act on, a stack
    /// whole.
    pub dirs: Vec<String>,
    /// What Preview shows and Share shares: the artworks picked in the order shown, a picked
    /// stack's all of them in its own order.
    pub artworks: Vec<GalleryArtwork>,
    /// How many of those picked are stacks.
    pub stacks: u32,
    /// Stack puts two or more together (artworks or stacks); a stack has no Stack of its own.
    pub can_stack: bool,
    /// Delete asks first: its question and what it says.
    pub delete_title: String,
    pub delete_message: String,
}

/// What Delete's question ends with on a tablet, where a deleted artwork is gone.
pub const DELETE_UNDONE: &str = crate::message!("This can't be undone.");

/// Of the `entries` shown (the gallery's, or `in_stack` a stack's), those `picked` (by folder) as
/// Select's actions take them; folders no longer shown are left out.
#[uniffi::export]
pub fn gallery_pick(entries: Vec<GalleryEntry>, picked: Vec<String>, in_stack: bool) -> GalleryPick {
    gallery_pick_ending(entries, picked, in_stack, crate::tr(DELETE_UNDONE))
}

/// [`gallery_pick`], Delete's question ending with `ending` in place of [`DELETE_UNDONE`] (the
/// desktop's deletes go to the system's trash). Preserve the owned Rust
/// entry point and the existing UniFFI adapter.
pub fn gallery_pick_ending(
    entries: Vec<GalleryEntry>,
    picked: Vec<String>,
    in_stack: bool,
    ending: &str,
) -> GalleryPick {
    gallery_pick_ending_ref(&entries, &picked, in_stack, ending)
}

#[cfg(test)]
std::thread_local! {
    // Exact top-level membership probes and selected artwork copies.
    static PICK_WORK: std::cell::Cell<(usize,usize)> = const { std::cell::Cell::new((0,0)) };
}

fn picked_entry(selected: &std::collections::HashSet<&str>, entry: &GalleryEntry) -> bool {
    #[cfg(test)]
    PICK_WORK.with(|w| {
        let (probes, copies) = w.get();
        w.set((probes + 1, copies));
    });
    selected.contains(entry.dir())
}

/// Only what the selection buttons need in a frame. No artwork or stack
/// children are cloned, and vanished paths do not count toward eligibility.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GalleryPickAvailability {
    pub any: bool,
    pub can_stack: bool,
}

/// Borrow the current listing and count at most the two qualifying visible
/// rows. Exact folder membership, not display title or stack descendants.
pub fn gallery_pick_availability(
    entries: &[GalleryEntry],
    picked: &[String],
    in_stack: bool,
) -> GalleryPickAvailability {
    if picked.is_empty() {
        return GalleryPickAvailability::default();
    }
    let selected: std::collections::HashSet<&str> = picked.iter().map(String::as_str).collect();
    let count = entries.iter().filter(|e| picked_entry(&selected, e)).take(if in_stack { 1 } else { 2 }).count();
    GalleryPickAvailability { any: count != 0, can_stack: !in_stack && count >= 2 }
}

/// Native callers with an immutable current listing need not clone all
/// its rows just to materialize an accepted selection action. Only the
/// chosen artworks are copied; the original listing order is authoritative.
pub fn gallery_pick_ending_ref(
    entries: &[GalleryEntry],
    picked: &[String],
    in_stack: bool,
    ending: &str,
) -> GalleryPick {
    let selected: std::collections::HashSet<&str> = picked.iter().map(String::as_str).collect();
    let chosen: Vec<&GalleryEntry> =
        if selected.is_empty() { Vec::new() } else { entries.iter().filter(|e| picked_entry(&selected, e)).collect() };
    let count = chosen
        .iter()
        .map(|e| match e {
            GalleryEntry::Artwork { .. } => 1,
            GalleryEntry::Stack { artworks, .. } => artworks.len(),
        })
        .sum();
    let mut artworks = Vec::with_capacity(count);
    for entry in chosen.iter().copied() {
        match entry {
            GalleryEntry::Artwork { artwork } => artworks.push(artwork.clone()),
            GalleryEntry::Stack { artworks: children, .. } => artworks.extend(children.iter().cloned()),
        }
    }
    #[cfg(test)]
    PICK_WORK.with(|w| {
        let (probes, copies) = w.get();
        w.set((probes, copies + artworks.len()));
    });
    let stacks: Vec<(&str, usize)> = chosen
        .iter()
        .filter_map(|e| match e {
            GalleryEntry::Stack { name, artworks, .. } => Some((name.as_str(), artworks.len())),
            GalleryEntry::Artwork { .. } => None,
        })
        .collect();
    let n = chosen.len();
    let count = artworks.len();
    let (delete_title, delete_message) = match stacks.as_slice() {
        [] => (
            if n == 1 {
                crate::tr("Delete 1 artwork?").to_owned()
            } else {
                crate::trf("Delete {0} artworks?", &[("0", &n)])
            },
            ending.to_owned(),
        ),
        [(name, count)] if n == 1 => (
            crate::trf("Delete \u{201c}{0}\u{201d}?", &[("0", name)]),
            if *count == 1 {
                crate::trf("Its 1 artwork goes with it. {0}", &[("0", &ending)])
            } else {
                crate::trf("Its {0} artworks go with it. {1}", &[("0", count), ("1", &ending)])
            },
        ),
        _ if stacks.len() == n => (
            crate::trf("Delete {0} stacks?", &[("0", &n)]),
            if count == 1 {
                crate::trf("Their 1 artwork goes with them. {0}", &[("0", &ending)])
            } else {
                crate::trf("Their {0} artworks go with them. {1}", &[("0", &count), ("1", &ending)])
            },
        ),
        _ => (
            crate::trf("Delete {0} items?", &[("0", &n)]),
            if count == 1 {
                crate::trf("The stacks' artworks go with them, 1 artwork in all. {0}", &[("0", &ending)])
            } else {
                crate::trf(
                    "The stacks' artworks go with them, {0} artworks in all. {1}",
                    &[("0", &count), ("1", &ending)],
                )
            },
        ),
    };
    GalleryPick {
        dirs: chosen.iter().map(|e| e.dir().to_owned()).collect(),
        artworks,
        stacks: stacks.len() as u32,
        can_stack: !in_stack && n >= 2,
        delete_title,
        delete_message,
    }
}

/// The order of the folders `present` (name and time changed), given the order `saved` before:
/// those not placed yet first, newest first, then the rest as they were.
fn arrange(present: &[(String, i64)], saved: &[String]) -> Vec<String> {
    arrange_by(present, saved, |time| *time)
}

/// Evaluate a timestamp exactly once, and only for a genuinely unplaced name.
/// Saved names keep their prior positions independent of any timestamp.
fn arrange_by<T>(present: &[(String, T)], saved: &[String], mut when: impl FnMut(&T) -> i64) -> Vec<String> {
    use std::collections::HashSet;
    let present_names: HashSet<&str> = present.iter().map(|(name, _)| name.as_str()).collect();
    let mut placed_names = HashSet::with_capacity(present.len().min(saved.len()));
    let mut placed = Vec::new();
    // Lookup only: the persisted order and original directory iteration
    // are still the authority. In particular equal-time new entries
    // retain their original order, and repeated saved names appear once.
    for name in saved {
        if present_names.contains(name.as_str()) && placed_names.insert(name.as_str()) {
            placed.push(name.clone());
        }
    }
    let mut new: Vec<_> = present
        .iter()
        .filter(|(name, _)| !placed_names.contains(name.as_str()))
        .map(|(name, value)| (name, when(value)))
        .collect();
    new.sort_by_key(|p| std::cmp::Reverse(p.1));
    new.into_iter().map(|(p, _)| p.clone()).chain(placed).collect()
}

/// Retain the same owned directory order and names; never use this pure
/// projection as a substitute for a caller's complete identity inventory.
fn arrange_folders(dirs: &[PathBuf], saved: &[String], mut when: impl FnMut(&Path) -> i64) -> Vec<String> {
    let present: Vec<_> = dirs.iter().map(|dir| (name_of(dir), dir.as_path())).collect();
    arrange_by(&present, saved, |dir| when(dir))
}

#[cfg(test)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct OrderWork {
    timestamps: usize,
    folder_times: usize,
    stack_children: usize,
    path_indexes: usize,
    header_probes: usize,
}

#[cfg(test)]
std::thread_local! {
    static ORDER_WORK: std::cell::Cell<OrderWork> = const { std::cell::Cell::new(OrderWork {
        timestamps: 0, folder_times: 0, stack_children: 0, path_indexes: 0, header_probes: 0,
    }) };
}

#[cfg(test)]
fn order_work(add: impl FnOnce(&mut OrderWork)) {
    ORDER_WORK.with(|count| {
        let mut work = count.get();
        add(&mut work);
        count.set(work);
    });
}

// A path lookup uses its first actual projection, never the display name.
// On a fully saved order even this index is unnecessary.
fn order_path_index(read: &[GalleryEntry]) -> std::collections::HashMap<&Path, &GalleryEntry> {
    #[cfg(test)]
    order_work(|w| w.path_indexes += 1);
    let mut by_path = std::collections::HashMap::with_capacity(read.len());
    for entry in read {
        by_path.entry(Path::new(entry.dir())).or_insert(entry);
    }
    by_path
}

fn order_timestamp(dir: &Path, entry: Option<&GalleryEntry>) -> i64 {
    #[cfg(test)]
    order_work(|w| w.timestamps += 1);
    let folder_time = || {
        #[cfg(test)]
        order_work(|w| w.folder_times += 1);
        modified(dir)
    };
    match entry {
        Some(GalleryEntry::Artwork { artwork }) => artwork.modified_ms,
        Some(GalleryEntry::Stack { artworks, .. }) => {
            #[cfg(test)]
            order_work(|w| w.stack_children += artworks.len());
            artworks.iter().map(|a| a.modified_ms).max().unwrap_or_else(folder_time)
        }
        None => folder_time(),
    }
}

// Used in explicit ordering: only a new member's timestamp can require
// a document projection here. The separate control and order-admission
// checks still cover every member, whether already placed or not.
fn order_artwork(dir: &Path) -> Option<GalleryEntry> {
    if !listing_controls(dir).is_some_and(|(artwork, _)| artwork) {
        return None;
    }
    #[cfg(test)]
    order_work(|w| w.header_probes += 1);
    read_artwork(dir).map(|artwork| GalleryEntry::Artwork { artwork })
}

// Project a complete Gallery listing in the retained order, without
// repeatedly deriving/allocating every candidate name and cloning every
// full stack. Match the old first-result behavior even for a corrupt or
// lossy path-name collision: repeated order names repeat that first entry.
fn ordered_entries(read: Vec<GalleryEntry>, order: &[String]) -> Vec<GalleryEntry> {
    use std::collections::HashMap;
    let mut by_name = HashMap::with_capacity(read.len());
    for (i, entry) in read.iter().enumerate() {
        by_name.entry(name_of(Path::new(entry.dir()))).or_insert(i);
    }
    let mut read: Vec<Option<GalleryEntry>> = read.into_iter().map(Some).collect();
    let mut result = Vec::<GalleryEntry>::with_capacity(read.len());
    let mut first = HashMap::<usize, usize>::with_capacity(read.len());
    for name in order {
        let Some(&i) = by_name.get(name) else { continue };
        if let Some(entry) = read.get_mut(i).and_then(Option::take) {
            first.insert(i, result.len());
            result.push(entry);
        } else if let Some(entry) = first.get(&i).and_then(|&j| result.get(j)).cloned() {
            result.push(entry);
        }
    }
    result
}

/// `order` with `name` taken out and put back at `to` (its place in the order without it).
fn moved(order: &[String], name: &str, to: i64) -> Vec<String> {
    let mut rest: Vec<String> = order.iter().filter(|n| *n != name).cloned().collect();
    let at = to.clamp(0, rest.len() as i64) as usize;
    rest.insert(at, name.to_owned());
    rest
}

fn millis(t: SystemTime) -> i64 {
    t.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

fn modified(path: &Path) -> i64 {
    fs::metadata(path).and_then(|m| m.modified()).map_or(0, millis)
}

fn name_of(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// An import under way. Keep the actual directory and both admitted
/// markers, not a pathname that a later operation may also have used.
pub(crate) struct Importing {
    dir: Arc<DuplicateDir>,
    mark: crate::storage::OwnedPath,
    // Retain the actual native file even after unlocking at completion.
    held: fs::File,
    unsaved: Option<(crate::storage::OwnedPath, fs::File)>,
}

impl Importing {
    /// A fresh exclusive journal is written and held before any importer
    /// starts writing. A competing or legacy journal is not ours to change.
    pub(crate) fn begin(dir: &Path) -> std::io::Result<Self> {
        use std::io::Write as _;
        fs::create_dir_all(dir)?;
        let dir = Arc::new(DuplicateDir::capture(dir)?);
        if !duplicate_missing(&dir.path.join(IMPORTING)) {
            return Err(duplicate_error("existing legacy import journal")); // i18n: literal — internal custody diagnostic
        }
        let unsaved = match dir.regular(UNSAVED) {
            Ok(file) => {
                let owner = crate::storage::OwnedPath::from_open_file(&dir.path.join(UNSAVED), &file)?;
                owner.verify()?;
                Some((owner, file))
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(e),
        };
        dir.verify()?;
        let path = dir.path.join(MAKING);
        #[cfg(unix)]
        let held = {
            use rustix::fs::{Mode, OFlags, openat};
            fs::File::from(
                openat(
                    &dir._file,
                    MAKING,
                    OFlags::RDWR | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                    Mode::from_bits_truncate(0o666),
                )
                .map_err(|e| crate::storage::noted(e.into()))?,
            )
        };
        #[cfg(windows)]
        let held = {
            use std::os::windows::fs::OpenOptionsExt as _;
            fs::File::options()
                .read(true)
                .write(true)
                .create_new(true)
                .custom_flags(0x0020_0000)
                .open(&path)
                .map_err(crate::storage::noted)?
        };
        #[cfg(not(any(unix, windows)))]
        return Err(duplicate_error("import journal ownership unavailable")); // i18n: literal — internal custody diagnostic
        #[cfg(any(unix, windows))]
        {
            let mut writer = crate::storage::File::from_exclusive_open(held.try_clone()?, &path);
            let written =
                writer.write_all(std::process::id().to_string().as_bytes()).and_then(|_| writer.sync_new(&path));
            let mark = crate::storage::OwnedPath::from_open_file(&path, &held)?;
            if let Err(e) = written {
                if dir.verify().is_ok() {
                    #[cfg(unix)]
                    let _ = mark.remove_relative(&dir._file, std::ffi::OsStr::new(MAKING));
                    #[cfg(windows)]
                    let _ = mark.remove();
                }
                return Err(e);
            }
            let importing = Self { dir, mark, held, unsaved };
            importing.verify()?;
            importing.held.try_lock_shared().map_err(|e| std::io::Error::other(e.to_string()))?;
            importing.verify()?;
            Ok(importing)
        }
    }

    fn verify(&self) -> std::io::Result<()> {
        self.dir.verify()?;
        if !duplicate_missing(&self.dir.path.join(IMPORTING)) {
            return Err(duplicate_error("legacy import journal appeared")); // i18n: literal — internal custody diagnostic
        }
        self.mark.verify()?;
        self.dir.verify()
    }

    fn remove_marker(&self) -> std::io::Result<()> {
        #[cfg(unix)]
        {
            use rustix::fs::{AtFlags, unlinkat};
            unlinkat(&self.dir._file, MAKING, AtFlags::empty()).map_err(std::io::Error::from)
        }
        #[cfg(windows)]
        {
            fs::remove_file(self.dir.path.join(MAKING))
        }
        #[cfg(not(any(unix, windows)))]
        Err(duplicate_error("import journal removal unavailable")) // i18n: literal — internal custody diagnostic
    }

    /// Completion may retry removal, but never switches marker identity.
    /// Any already-published but uncertain artwork is retained for recovery.
    pub(crate) fn done(self) -> bool {
        self.done_with(Self::remove_marker, std::thread::sleep)
    }

    fn done_with(
        mut self,
        mut remove: impl FnMut(&Self) -> std::io::Result<()>,
        mut wait: impl FnMut(Duration),
    ) -> bool {
        let result = (|| -> std::io::Result<()> {
            self.verify()?;
            // Release the lock, not the original file identity.
            self.held.unlock()?;
            if let Some((unsaved, _held)) = self.unsaved.take() {
                // A normal canvas save may have removed its first-save note
                // already. An unexpectedly replaced one is never ours.
                if !duplicate_missing(&self.dir.path.join(UNSAVED)) {
                    self.verify()?;
                    unsaved.verify()?;
                    #[cfg(unix)]
                    unsaved.remove_relative(&self.dir._file, std::ffi::OsStr::new(UNSAVED))?;
                    #[cfg(windows)]
                    unsaved.remove()?;
                }
            } else if !duplicate_missing(&self.dir.path.join(UNSAVED)) {
                return Err(duplicate_error("new first-save marker appeared during import")); // i18n: literal — internal custody diagnostic
            }
            let mut waits = [10, 50, 200].into_iter();
            loop {
                self.verify()?;
                match remove(&self) {
                    Ok(()) => return Ok(()),
                    Err(e) => {
                        let Some(ms) = waits.next() else { return Err(e) };
                        wait(Duration::from_millis(ms));
                    }
                }
            }
        })();
        if let Err(e) = result {
            log::warn!("retaining unconfirmed import journal: {e}");
            false
        } else {
            true
        }
    }
}

/// Only a journal from an understood ordinary process may authorize
/// retiring an import. A current or future dedicated restore journal
/// can contain recoverable artwork even without a final marker.
#[derive(Clone, Copy)]
enum SweepImportRun {
    Process(u32),
    NativeBackupRestore,
}

fn sweep_import_run(text: &str) -> Option<SweepImportRun> {
    if text == NATIVE_BACKUP_RESTORE {
        return Some(SweepImportRun::NativeBackupRestore);
    }
    // The producer writes process::id().to_string(). Continue accepting
    // historical surrounding ASCII whitespace, but not signs, zero,
    // overflowing, noncanonical or unknown journal text.
    let text = text.trim_ascii();
    let pid = text.parse::<u32>().ok()?;
    (pid != 0 && text == pid.to_string()).then_some(SweepImportRun::Process(pid))
}

/// An observed actual import journal. Unknown/unreadable or newly
/// substituted notes never authorize sweeping an import subtree.
struct SweepImportNote {
    name: &'static str,
    run: SweepImportRun,
    mark: crate::storage::OwnedPath,
    _opened: fs::File,
}

fn sweep_import_notes(dir: &DuplicateDir) -> std::io::Result<Vec<SweepImportNote>> {
    use std::io::Read as _;
    dir.verify()?;
    let mut notes = Vec::new();
    for name in [MAKING, IMPORTING] {
        let path = dir.path.join(name);
        match listing_control(&path) {
            Some(false) => continue,
            Some(true) => (),
            None => return Err(duplicate_error("unavailable import journal")), // i18n: literal — internal sweep diagnostic
        }
        let mut f = dir.regular(name)?;
        let mark = crate::storage::OwnedPath::from_open_file(&path, &f)?;
        // A journal is a process identifier (or our dedicated restore
        // value), not an arbitrary document. An unusual journal is kept.
        let mut run = String::new();
        (&mut f).take(1025).read_to_string(&mut run)?;
        if run.len() > 1024 {
            return Err(duplicate_error("unavailable import journal")); // i18n: literal — internal sweep diagnostic
        }
        mark.verify()?;
        let run = sweep_import_run(&run).ok_or_else(|| duplicate_error("unknown import journal"))?; // i18n: literal — internal sweep diagnostic
        notes.push(SweepImportNote { name, run, mark, _opened: f });
    }
    dir.verify()?;
    Ok(notes)
}

fn verify_sweep_import_notes(dir: &DuplicateDir, notes: &[SweepImportNote]) -> std::io::Result<()> {
    dir.verify()?;
    for name in [MAKING, IMPORTING] {
        if let Some(note) = notes.iter().find(|note| note.name == name) {
            note.mark.verify()?;
        } else if !duplicate_missing(&dir.path.join(name)) {
            return Err(duplicate_error("import journal changed during sweep")); // i18n: literal — internal sweep diagnostic
        }
    }
    dir.verify()
}

fn abandoned_import_still_observed(dir: &DuplicateDir, notes: &[SweepImportNote]) -> bool {
    verify_sweep_import_notes(dir, notes).is_ok()
        && !note_held(&dir.path)
        && verify_sweep_import_notes(dir, notes).is_ok()
}

/// Takes away the absent-document imports a run of the app that ended left half made. A complete
/// import (see [`import_completion_checked`]) is kept and its own journal removed. A present but
/// unreadable/unverified final document is retained; it is not proof of an abandoned partial import.
///
/// An import whose note a run of the app holds ([`note_held`]: another window importing now) is
/// left alone. Where a note can't be held (an earlier version's, a storage that keeps no holds)
/// an absent-document import goes only once nothing in it has changed for [`IMPORT_KEPT`].
/// A link is never followed.
fn sweep_imports(root: &Path, now: SystemTime) {
    let own = std::process::id();
    for dir in gallery_folders(root) {
        if !being_made(&dir) || is_link(&dir) {
            continue;
        }
        let Ok(owner) = DuplicateDir::capture(&dir) else { continue };
        let notes = match sweep_import_notes(&owner) {
            Ok(notes) => notes,
            Err(e) => {
                log::warn!("import sweep retained {}: {e}", dir.display());
                continue;
            }
        };
        if notes.is_empty()
            || notes.iter().any(|n| !matches!(n.run, SweepImportRun::Process(pid) if pid != own))
            || !abandoned_import_still_observed(&owner, &notes)
        {
            continue;
        }

        match import_completion_checked(&dir) {
            Ok(ImportCompletion::Whole) => {
                // Re-observe the actual document before retiring the
                // originally admitted notes. Unavailability keeps it hidden.
                if let Err(e) = verify_sweep_import_notes(&owner, &notes) {
                    log::warn!("import sweep retained {}: {e}", dir.display());
                    continue;
                }
                match import_completion_checked(&dir) {
                    Ok(ImportCompletion::Whole) if abandoned_import_still_observed(&owner, &notes) => {
                        log::warn!(
                            "an artwork noted as being made by a run that has ended is whole, kept: {}",
                            dir.display()
                        );
                        for note in notes {
                            if let Err(e) = owner.verify().and_then(|()| note.mark.remove()) {
                                log::warn!("an import's note retained: {e}");
                                break;
                            }
                        }
                    }
                    Err(e) => log::warn!("import sweep retained {}: {e}", dir.display()),
                    _ => (),
                }
            }
            Ok(ImportCompletion::Absent)
                if last_change(&dir)
                    .is_some_and(|at| now.duration_since(at).is_ok_and(|since| since >= IMPORT_KEPT)) =>
            {
                // Age alone tells nothing about whether a final document
                // could be read. Check again after the recursive age walk.
                if !abandoned_import_still_observed(&owner, &notes) {
                    continue;
                }
                match import_completion_checked(&dir) {
                    Ok(ImportCompletion::Absent) if abandoned_import_still_observed(&owner, &notes) => {
                        log::warn!("an import cut short by the app stopping, taken away: {}", dir.display());
                        if let Err(e) = fs::remove_dir_all(&dir) {
                            log::warn!("an incomplete import retained at {}: {e}", dir.display());
                        }
                    }
                    Err(e) => log::warn!("import sweep retained {}: {e}", dir.display()),
                    _ => (),
                }
            }
            Ok(ImportCompletion::Unverified) => {
                log::warn!("unverified import document retained at {}", dir.display());
            }
            Err(e) => log::warn!("import sweep retained {}: {e}", dir.display()),
            _ => (),
        }
    }
}

/// When anything in the folder `dir` (it too) last changed, through no link; none if anything in it
/// can't be read.
fn last_change(dir: &Path) -> Option<SystemTime> {
    let changed = |p: &Path| fs::symlink_metadata(p).and_then(|m| m.modified()).ok();
    let mut last = changed(dir)?;
    let mut look = vec![dir.to_path_buf()];
    while let Some(at) = look.pop() {
        for entry in fs::read_dir(&at).ok()? {
            let entry = entry.ok()?;
            last = last.max(changed(&entry.path())?);
            if entry.file_type().ok()?.is_dir() {
                look.push(entry.path());
            }
        }
    }
    Some(last)
}

/// Takes away the folders of new canvases a run of the app that ended left before their first save
/// (the app stopped with one open), in the gallery and in its stacks: no artwork, never shown, and
/// nothing else would take them away. Only a folder the gallery made for a new canvas and noted so
/// ([`UNSAVED`], named as [`fresh_name`] names one) holding no file but that note and its
/// time-lapse's frames and settings, and at least one of those, no link, and nothing in it changed
/// for [`UNSAVED_KEPT`] before `now`. One holding any other file (a document, whole or not, a layer,
/// a thumbnail, a save's files beside their places, a stack's name, an import's note, a file a
/// computer's file browser leaves, anyone else's file) is kept as it is, and so is one open in this
/// run or saved into now. The artworks' folder can be one people see and copy (on a computer), so a
/// folder without the note (an earlier version's, a copy's, someone's own), an empty one, and one of
/// empty folders always stay; a link is never followed.
///
/// A folder found so is renamed out of the way first ([`GONE`]) and looked at once more there: anything
/// that came into it meanwhile (another run of the app saving into it) puts it back under its name,
/// whole. One a sweep cut short left so is settled at the next ([`settle_gone`]); a document beside
/// a note (the app ended as a first save was put in place) takes the note away.
pub(crate) fn sweep_unsaved(root: &Path, now: SystemTime) {
    let _keeping = keeping();
    for dir in gallery_folders(root) {
        let Some(name) = dir.file_name().and_then(|n| n.to_str()) else { continue };
        if let Some(was) = name.strip_prefix('.').and_then(|n| n.strip_suffix(GONE)).filter(|n| is_fresh_name(n)) {
            settle_gone(&dir, &dir.with_file_name(was), now);
        } else if is_fresh_name(name) {
            take_if_left(&dir, now);
        }
    }
}

/// Whether `path` is named as something deleted is while it is removed (see [`DELETED`]).
pub(crate) fn is_deleted(path: &Path) -> bool {
    let name = path.file_name().and_then(|n| n.to_str()).and_then(|n| n.strip_prefix('.')?.strip_suffix(DELETED));
    name.is_some_and(is_fresh_name)
}

/// What a run of the app that ended while it deleted something left of it in the gallery's folder
/// `root` (see [`DELETED`]).
fn deleted_left(root: &Path) -> Vec<PathBuf> {
    let entries = fs::read_dir(root).into_iter().flatten().filter_map(Result::ok);
    entries.map(|e| e.path()).filter(|p| is_deleted(p) && p.is_dir()).collect()
}

/// Removes `gone`, deleted already and out of sight; what can't be removed now goes as the gallery
/// next opens.
fn remove_deleted(gone: &Path) {
    match fs::remove_dir_all(gone) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            log::warn!("something deleted not removed whole yet, tried again as the gallery next opens: {e}");
        }
        _ => {}
    }
}

/// The folders in the gallery and in its stacks (named ones), none looked into through a link.
fn gallery_folders(root: &Path) -> Vec<PathBuf> {
    let inside = |d: &PathBuf| if !is_link(d) && d.join(STACK_FILE).is_file() { folders(d) } else { Vec::new() };
    folders(root).iter().flat_map(|d| std::iter::once(d.clone()).chain(inside(d))).collect()
}

/// Whether `path` is a link (a symbolic link, or on Windows a junction too).
fn is_link(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink())
}

/// The fresh-named folder `dir` taken away if a new canvas left it before its first save (see
/// [`sweep_unsaved`]).
fn take_if_left(dir: &Path, now: SystemTime) {
    if is_link(dir) || !dir.join(UNSAVED).exists() {
        return;
    }
    // a document there: never taken; one that reads is an artwork, its note left by a run that
    // ended as its first save was put in place (or by an import that writes no note's end)
    if dir.join(ARTWORK_FILE).exists() {
        if crate::project::whole_document(&dir.join(ARTWORK_FILE)) {
            artwork_made(dir);
        }
        return;
    }
    let in_use = || crate::folders::is_open(dir) || crate::project::being_saved(dir);
    if in_use() || !left_unsaved(dir, now, true) {
        return;
    }
    let Some(gone) = dir.file_name().map(|n| dir.with_file_name(format!(".{}{GONE}", n.to_string_lossy()))) else {
        return;
    };
    // something under that name already: nothing done
    if fs::symlink_metadata(&gone).is_ok() {
        return;
    }
    sweep_hook::taking(dir);
    // (in use by another program, or gone: kept, or nothing to do)
    if let Err(e) = fs::rename(dir, &gone) {
        log::warn!("a new canvas's folder left before its first save, not moved out of the way: {e}");
        return;
    }
    if !in_use() && left_unsaved(&gone, now, true) {
        log::warn!("a new canvas left before its first save, its folder taken away: {}", dir.display());
        take_away(&gone);
    } else {
        put_back(&gone, dir);
    }
}

/// A folder a sweep cut short left under its passing name (see [`sweep_unsaved`]), `dir` its own:
/// taken away if it still is one a new canvas left (with or without a frame: it was being taken
/// away), left as it is a while yet if it is but changed lately, else put back under its name (if
/// that is free).
fn settle_gone(gone: &Path, dir: &Path, now: SystemTime) {
    if is_link(gone) {
        return;
    }
    match unsaved_changed(gone, false) {
        Some(changed) if now.duration_since(changed).is_ok_and(|since| since >= UNSAVED_KEPT) => {
            log::warn!("a new canvas's folder a sweep cut short left, taken away: {}", gone.display());
            take_away(gone);
        }
        Some(_) => {}
        None if fs::symlink_metadata(dir).is_err() => put_back(gone, dir),
        None => log::warn!("a folder a sweep cut short left, its name taken since, kept: {}", gone.display()),
    }
}

/// The folder `gone` put back as `dir`.
fn put_back(gone: &Path, dir: &Path) {
    log::warn!("a folder changed as the gallery was taking it away, kept: {}", dir.display());
    if let Err(e) = fs::rename(gone, dir) {
        log::warn!("putting it back under its name: {e}");
    }
}

/// Takes away the folder `dir` a new canvas left, its note last: one that can't be taken away whole
/// still holds it, and goes at a later sweep.
fn take_away(dir: &Path) {
    let note = dir.join(UNSAVED);
    let Ok(Ok(rest)) =
        fs::read_dir(dir).map(|entries| entries.map(|e| e.map(|e| e.path())).collect::<Result<Vec<_>, _>>())
    else {
        return;
    };
    for path in rest.into_iter().filter(|p| *p != note) {
        let taken = if fs::symlink_metadata(&path).is_ok_and(|m| m.is_dir()) {
            fs::remove_dir_all(&path)
        } else {
            fs::remove_file(&path)
        };
        if let Err(e) = taken {
            log::warn!("taking it away: {e}");
            return;
        }
    }
    if let Err(e) = fs::remove_file(&note).and_then(|()| fs::remove_dir(dir)) {
        log::warn!("taking it away: {e}");
    }
}

/// Whether the folder `dir` is one a new canvas left before its first save (see [`unsaved_changed`],
/// a frame in it if `frame`) and nothing in it has changed for [`UNSAVED_KEPT`] before `now`.
fn left_unsaved(dir: &Path, now: SystemTime, frame: bool) -> bool {
    !is_link(dir) && unsaved_changed(dir, frame).is_some_and(|c| now.duration_since(c).is_ok_and(|s| s >= UNSAVED_KEPT))
}

/// When anything in the folder `dir` last changed, if it is a new canvas's left before its first
/// save: noted so ([`UNSAVED`]), holding no file but that note and its time-lapse's, at least one of
/// those if `frame` (see [`sweep_unsaved`]). None if it holds any other file, a link, a file a
/// computer's file browser leaves (see [`browser_file`]), or anything in it can't be read.
fn unsaved_changed(dir: &Path, frame: bool) -> Option<SystemTime> {
    let changed = |p: &Path| fs::symlink_metadata(p).and_then(|m| m.modified()).ok();
    let mut last = changed(dir)?;
    let mut noted = false;
    // outside its time-lapse first: any file there ends the look, before the frames are gone through
    let mut look = vec![dir.to_path_buf()];
    let mut lapse = Vec::new();
    while let Some(at) = look.pop() {
        for entry in fs::read_dir(&at).ok()? {
            let entry = entry.ok()?;
            let kind = entry.file_type().ok()?;
            let path = entry.path();
            last = last.max(changed(&path)?);
            let top = at == dir;
            if kind.is_symlink() {
                return None;
            } else if top && kind.is_file() && entry.file_name() == UNSAVED {
                noted = true;
            } else if !kind.is_dir() {
                return None;
            } else if top && entry.file_name() == TIME_LAPSE {
                lapse.push(path);
            } else {
                look.push(path);
            }
        }
    }
    if !noted {
        return None;
    }
    let mut frames = 0;
    while let Some(at) = lapse.pop() {
        for entry in fs::read_dir(&at).ok()? {
            let entry = entry.ok()?;
            let kind = entry.file_type().ok()?;
            last = last.max(changed(&entry.path())?);
            if kind.is_dir() {
                lapse.push(entry.path());
            } else if kind.is_file() && !browser_file(&entry.file_name()) {
                frames += 1;
            } else {
                return None;
            }
        }
    }
    (frames > 0 || !frame).then_some(last)
}

/// Whether `name` is a file a computer's file browser leaves in a folder someone looked at in it
/// (or a hidden one, as theirs are): never one of a time-lapse's.
fn browser_file(name: &std::ffi::OsStr) -> bool {
    let name = name.to_string_lossy().to_lowercase();
    name.starts_with('.') || ["desktop.ini", "thumbs.db", "ehthumbs.db", "icon\r"].contains(&name.as_str())
}

/// What runs as the gallery's sweep is about to take a folder away (see [`sweep_unsaved`]), once it
/// has found it left: in tests, something writing into it at that moment.
#[cfg(test)]
pub(crate) mod sweep_hook {
    use std::cell::RefCell;
    use std::path::Path;

    type Hook = Box<dyn FnMut(&Path)>;

    thread_local! {
        static TAKING: RefCell<Option<Hook>> = const { RefCell::new(None) };
    }

    /// What runs, on this thread, as the sweep is about to take a folder away (none: nothing).
    pub(crate) fn on_taking(hook: Option<Hook>) {
        TAKING.with(|h| *h.borrow_mut() = hook);
    }

    pub(crate) fn taking(dir: &Path) {
        TAKING.with(|h| {
            if let Some(hook) = h.borrow_mut().as_mut() {
                hook(dir);
            }
        });
    }
}

#[cfg(not(test))]
mod sweep_hook {
    pub(crate) fn taking(_: &std::path::Path) {}
}

/// Whether `name` is one [`fresh_name`] makes: a random UUID, lower case.
pub(crate) fn is_fresh_name(name: &str) -> bool {
    let b = name.as_bytes();
    b.len() == 36
        && b.iter().enumerate().all(|(i, &c)| match i {
            8 | 13 | 18 | 23 => c == b'-',
            _ => c.is_ascii_digit() || (b'a'..=b'f').contains(&c),
        })
        && b.get(14) == Some(&b'4')
        && matches!(b.get(19).copied(), Some(b'8' | b'9' | b'a' | b'b'))
}

enum ImportCompletion {
    Whole,
    /// Both final markers genuinely absent; older partial imports may expire.
    Absent,
    /// The final document exists but could not be verified as a whole artwork.
    Unverified,
}

/// Whether a noted import/write actually finished. A stack's regular name
/// marker is its final publication as before. For an artwork document,
/// distinguish its genuine absence, a successful incomplete read, and I/O
/// refusal. Only genuine absence authorizes the aged-import cleanup.
fn import_completion_checked(dir: &Path) -> std::io::Result<ImportCompletion> {
    match listing_control(&dir.join(STACK_FILE)) {
        Some(true) => return Ok(ImportCompletion::Whole),
        Some(false) => (),
        None => return Err(duplicate_error("unavailable imported stack marker")), // i18n: literal — internal sweep diagnostic
    }
    let document = dir.join(ARTWORK_FILE);
    match listing_control(&document) {
        Some(false) => Ok(ImportCompletion::Absent),
        Some(true) => crate::project::whole_document_checked(&document)
            .map(|whole| if whole { ImportCompletion::Whole } else { ImportCompletion::Unverified }),
        None => Err(duplicate_error("unavailable imported artwork document")), // i18n: literal — internal sweep diagnostic
    }
}

/// The folders in `at`, but those deleted (see [`DELETED`]).
fn folders(at: &Path) -> Vec<PathBuf> {
    fs::read_dir(at).map_or_else(
        |_| Vec::new(),
        |entries| entries.filter_map(Result::ok).map(|e| e.path()).filter(|p| !is_deleted(p) && p.is_dir()).collect(),
    )
}

/// A listing is not a maintenance authorization if enumeration skipped even one entry. Do not
/// follow links here (including a link to another Gallery). Other mutation owners have their own
/// folder discovery; this is the exact listing/ordering observation.
struct ListingFolders {
    dirs: Vec<PathBuf>,
    complete: bool,
}

fn listing_folders(at: &Path) -> ListingFolders {
    let mut listed = ListingFolders { dirs: Vec::new(), complete: true };
    let Ok(entries) = fs::read_dir(at) else {
        listed.complete = false;
        return listed;
    };
    for entry in entries {
        let Ok(entry) = entry else {
            listed.complete = false;
            continue;
        };
        #[cfg(test)]
        if listing_hook::skip(at, &entry.file_name()) {
            listed.complete = false;
            continue;
        }
        let Ok(kind) = entry.file_type() else {
            listed.complete = false;
            continue;
        };
        if kind.is_symlink() || (!kind.is_dir() && !kind.is_file()) || entry.file_name().to_str().is_none() {
            listed.complete = false;
            continue;
        }
        if kind.is_dir() && !is_deleted(&entry.path()) {
            listed.dirs.push(entry.path());
        }
    }
    listed
}

#[cfg(test)]
pub(crate) mod listing_hook {
    use std::cell::RefCell;
    use std::ffi::{OsStr, OsString};
    use std::path::{Path, PathBuf};

    type PendingChange = RefCell<Option<(PathBuf, Box<dyn FnOnce()>)>>;

    thread_local! {
        static MISSING: RefCell<Option<(PathBuf, OsString)>> = const { RefCell::new(None) };
        static AFTER_INVENTORY: PendingChange = RefCell::new(None);
        #[cfg(unix)]
        static AFTER_ORDER_STAGE: PendingChange = RefCell::new(None);
    }

    /// Exercise the production partial-enumeration path without depending on chmod/root or timing.
    pub(crate) fn with_missing<T>(at: &Path, name: &OsStr, run: impl FnOnce() -> T) -> T {
        struct Clear(Option<(PathBuf, OsString)>);
        impl Drop for Clear {
            fn drop(&mut self) {
                MISSING.with(|s| *s.borrow_mut() = self.0.take());
            }
        }
        let old = MISSING.with(|s| s.replace(Some((at.to_path_buf(), name.to_os_string()))));
        let _clear = Clear(old);
        run()
    }

    pub(crate) fn after_inventory<T>(at: &Path, change: impl FnOnce() + 'static, run: impl FnOnce() -> T) -> T {
        struct Reset;
        impl Drop for Reset {
            fn drop(&mut self) {
                AFTER_INVENTORY.with(|s| {
                    s.borrow_mut().take();
                });
            }
        }
        AFTER_INVENTORY.with(|s| *s.borrow_mut() = Some((at.to_path_buf(), Box::new(change))));
        let _reset = Reset;
        run()
    }

    #[cfg(unix)]
    pub(crate) fn after_order_stage<T>(at: &Path, change: impl FnOnce() + 'static, run: impl FnOnce() -> T) -> T {
        struct Reset;
        impl Drop for Reset {
            fn drop(&mut self) {
                AFTER_ORDER_STAGE.with(|s| {
                    s.borrow_mut().take();
                });
            }
        }
        AFTER_ORDER_STAGE.with(|s| *s.borrow_mut() = Some((at.to_path_buf(), Box::new(change))));
        let _reset = Reset;
        run()
    }

    #[cfg(unix)]
    pub(super) fn staged(at: &Path) {
        let change = AFTER_ORDER_STAGE.with(|s| {
            let mut slot = s.borrow_mut();
            if slot.as_ref().is_some_and(|(folder, _)| folder == at) { slot.take().map(|(_, f)| f) } else { None }
        });
        if let Some(change) = change {
            change();
        }
    }

    pub(super) fn inventoried(at: &Path) {
        let change = AFTER_INVENTORY.with(|s| {
            let mut slot = s.borrow_mut();
            if slot.as_ref().is_some_and(|(folder, _)| folder == at) { slot.take().map(|(_, f)| f) } else { None }
        });
        if let Some(change) = change {
            change();
        }
    }

    pub(super) fn skip(at: &Path, name: &OsStr) -> bool {
        MISSING.with(|s| {
            s.borrow().as_ref().is_some_and(|(folder, missing)| folder.as_path() == at && missing.as_os_str() == name)
        })
    }
}

/// A regular control file, or a genuinely missing one; None is unknown/foreign (e.g. a link).
fn listing_control(file: &Path) -> Option<bool> {
    match fs::symlink_metadata(file) {
        Ok(m) if m.file_type().is_file() => Some(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(false),
        _ => None,
    }
}

fn listing_dir(at: &Path) -> bool {
    fs::symlink_metadata(at).is_ok_and(|m| m.file_type().is_dir())
}

fn listing_controls(dir: &Path) -> Option<(bool, bool)> {
    if !listing_dir(dir) {
        return None;
    }
    Some((listing_control(&dir.join(ARTWORK_FILE))?, listing_control(&dir.join(STACK_FILE))?))
}

#[cfg(test)]
std::thread_local! {
    static LISTING_ORDER_OBSERVATIONS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// An unreadable, linked or otherwise unexpected order file is not permission to replace it.
fn listing_saved_order(at: &Path) -> Option<Vec<String>> {
    #[cfg(test)]
    LISTING_ORDER_OBSERVATIONS.with(|n| n.set(n.get() + 1));
    match listing_control(&at.join(ORDER_FILE))? {
        false => Some(Vec::new()),
        true => {
            use std::io::Read as _;
            const LIMIT: u64 = MAX_ORDER_BYTES as u64;
            let file = fs::File::open(at.join(ORDER_FILE)).ok()?;
            let meta = file.metadata().ok()?;
            if !meta.is_file() || meta.len() > LIMIT {
                return None;
            }
            let mut text = String::new();
            file.take(LIMIT + 1).read_to_string(&mut text).ok()?;
            if text.len() as u64 > LIMIT {
                return None;
            }
            Some(text.lines().filter(|l| !l.trim().is_empty()).map(str::to_owned).collect())
        }
    }
}

/// A first-save repair reads the folder and its layers. Do not start it on a partially enumerated
/// folder or by following a foreign layers directory. The actual saved-document parser is unchanged.
fn listing_repair_possible(dir: &Path) -> bool {
    let scan = listing_folders(dir);
    if !listing_dir(dir) || !scan.complete {
        return false;
    }
    let layers = dir.join("layers");
    match fs::symlink_metadata(&layers) {
        Ok(m) if m.file_type().is_dir() => listing_folders(&layers).complete,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => true,
        _ => false,
    }
}

/// A malformed named stack may be projected with the fallback label, but not maintained.
fn listing_stack_named(dir: &Path) -> bool {
    listing_control(&dir.join(STACK_FILE)) == Some(true)
        && fs::read(dir.join(STACK_FILE))
            .ok()
            .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
            .is_some_and(|j| j.get("name").and_then(serde_json::Value::as_str).is_some())
}

/// Preflight only the containers/candidates explicit listing maintenance could change. Ordinary
/// published artworks need not have their layer trees scanned. A partial root/stack makes that
/// whole listing observational, before any pruning, recovery or order-file update starts.
fn listing_inputs_complete(at: &Path, listed: &ListingFolders, top: bool) -> bool {
    listed.complete
        && listing_saved_order(at).is_some()
        && listed.dirs.iter().all(|dir| {
            let Some((artwork, stack)) = listing_controls(dir) else { return false };
            if artwork {
                return true;
            }
            if top && stack {
                return listing_inputs_complete(dir, &listing_folders(dir), false);
            }
            if stack {
                return true; // nested stacks are not listed/repaired as artworks
            }
            if !listing_repair_possible(dir) || (!being_made(dir) && crate::project::first_save_available(dir).is_err())
            {
                return false;
            }
            // A missing name file can be repaired on a complete direct container. If it does hold
            // artworks, its subsequent child listing must also be complete before naming it.
            if top {
                let children = listing_folders(dir);
                if children.dirs.iter().any(|d| listing_controls(d).is_some_and(|(artwork, _)| artwork)) {
                    return listing_inputs_complete(dir, &children, false);
                }
            }
            true
        })
}

/// A folder name no other has: 128 random bits written as a UUID.
pub(crate) fn fresh_name() -> String {
    use std::hash::{BuildHasher, Hasher};
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let half = |k: u8| {
        // each RandomState is keyed afresh
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u128(now);
        h.write_u8(k);
        h.finish()
    };
    let (a, b) = (half(0), half(1));
    // the version (4) and variant bits of a random UUID
    let a = (a & !0xF000) | 0x4000;
    let b = (b & !(0xC << 60)) | (0x8 << 60);
    format!(
        "{:08x}-{:04x}-{:04x}-{:04x}-{:012x}",
        a >> 32,
        (a >> 16) & 0xFFFF,
        a & 0xFFFF,
        b >> 48,
        b & 0xFFFF_FFFF_FFFF
    )
}

fn duplicate_error(why: &str) -> std::io::Error {
    std::io::Error::other(why)
}

/// Real directories and regular files only. The identity of a directory is kept alive through
/// the duplicate, preventing an unrelated folder reusing its name/inode during publication.
struct DuplicateDir {
    path: PathBuf,
    #[cfg(unix)]
    _file: fs::File,
    #[cfg(unix)]
    key: (u64, u64),
    #[cfg(windows)]
    key: same_file::Handle,
}

impl DuplicateDir {
    fn capture(path: &Path) -> std::io::Result<Self> {
        if !fs::symlink_metadata(path)?.file_type().is_dir() {
            return Err(duplicate_error("duplicate folder is not a real directory"));
        }
        #[cfg(unix)]
        let pin = {
            use std::os::unix::fs::MetadataExt as _;
            let file = fs::File::open(path)?;
            let meta = file.metadata()?;
            if !meta.is_dir() || meta.ino() == 0 {
                return Err(duplicate_error("duplicate identity unavailable"));
            }
            Self { path: path.to_path_buf(), key: (meta.dev(), meta.ino()), _file: file }
        };
        #[cfg(windows)]
        let pin = Self { path: path.to_path_buf(), key: same_file::Handle::from_path(path)? };
        #[cfg(not(any(unix, windows)))]
        return Err(duplicate_error("duplicate identity unavailable"));
        #[cfg(any(unix, windows))]
        {
            pin.verify()?;
            Ok(pin)
        }
    }

    fn verify(&self) -> std::io::Result<()> {
        self.verify_at(&self.path)
    }

    /// Open an existing file through this directory's retained identity when supported.
    fn regular(&self, name: &str) -> std::io::Result<fs::File> {
        #[cfg(unix)]
        {
            use rustix::fs::{Mode, OFlags, openat};
            Ok(fs::File::from(openat(
                &self._file,
                name,
                OFlags::RDONLY | OFlags::NONBLOCK | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                Mode::empty(),
            )?))
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt as _;
            self.verify()?;
            fs::File::options().read(true).custom_flags(0x0020_0000).open(self.path.join(name))
        }
        #[cfg(not(any(unix, windows)))]
        Err(duplicate_error("ordering folder identity unavailable"))
    }

    fn same_owner(&self, other: &Self) -> bool {
        self.path == other.path && self.same_directory(other)
    }

    fn same_directory(&self, other: &Self) -> bool {
        #[cfg(any(unix, windows))]
        {
            self.key == other.key
        }
        #[cfg(not(any(unix, windows)))]
        {
            false
        }
    }

    fn verify_at(&self, path: &Path) -> std::io::Result<()> {
        let meta = fs::symlink_metadata(path)?;
        if !meta.file_type().is_dir() {
            return Err(duplicate_error("duplicate folder changed"));
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt as _;
            if (meta.dev(), meta.ino()) != self.key {
                return Err(duplicate_error("duplicate folder changed"));
            }
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt as _;
            const REPARSE_POINT: u32 = 0x400;
            if meta.file_attributes() & REPARSE_POINT != 0 || same_file::Handle::from_path(path)? != self.key {
                return Err(duplicate_error("duplicate folder changed"));
            }
        }
        Ok(())
    }
}

/// A plugin import's newly saved document, captured before its import marker is cleared. The
/// revision alone is a change count, not a unique document identity. Keep the actual Gallery
/// root, parent and artwork identities and the opened artwork file's state until the response.
pub(crate) struct ImportPublication {
    root: DuplicateDir,
    parent: Option<DuplicateDir>,
    member: DuplicateDir,
    saved: crate::storage::OwnedPath,
    revision: String,
}

impl ImportPublication {
    fn identity_matches(&self, store: &ArtworkStore) -> bool {
        store.root == self.root.path
            && self.root.verify().is_ok()
            && self.parent.as_ref().is_none_or(|p| p.verify().is_ok())
            && self.member.verify().is_ok()
            && self.member.path.parent().is_some_and(|p| store.owns_listing(p))
            && listing_controls(&self.member.path) == Some((true, false))
            && self.saved.verify().is_ok()
            && self.member.verify().is_ok()
            && self.parent.as_ref().is_none_or(|p| p.verify().is_ok())
            && self.root.verify().is_ok()
    }

    /// Check the still-published member, rather than a different document at the same pathname.
    pub(crate) fn published(&self, store: &ArtworkStore) -> bool {
        !being_made(&self.member.path)
            && !crate::project::being_saved(&self.member.path)
            && self.identity_matches(store)
    }

    pub(crate) fn matches_revision(&self, revision: &str) -> bool {
        self.revision == revision
    }

    /// Before replacing any other artwork, verify the incoming document is still the one saved.
    pub(crate) fn still_expected(&self, store: &ArtworkStore) -> bool {
        self.published(store)
            && crate::folders::revision_of(&self.member.path).is_some_and(|r| self.matches_revision(&r))
            && self.published(store)
    }
}

/// Copy only files observed in a complete source inventory. A read or copy error is not an
/// optional missing artwork. Stamps are conservative change witnesses, not content hashes.
#[derive(Clone, Debug, PartialEq, Eq)]
struct DuplicateStamp {
    directory: bool,
    size: u64,
    modified: SystemTime,
    created: Option<SystemTime>,
    #[cfg(unix)]
    key: (u64, u64, i64, i64),
    #[cfg(windows)]
    key: (u32, u64, u64),
}

impl DuplicateStamp {
    fn from(meta: fs::Metadata) -> std::io::Result<Self> {
        if !meta.file_type().is_dir() && !meta.file_type().is_file() {
            return Err(duplicate_error("duplicate source contains a link or special file"));
        }
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt as _;
        #[cfg(windows)]
        use std::os::windows::fs::MetadataExt as _;
        #[cfg(windows)]
        if meta.file_attributes() & 0x400 != 0 {
            return Err(duplicate_error("duplicate source contains a reparse point"));
        }
        Ok(Self {
            directory: meta.is_dir(),
            size: meta.len(),
            modified: meta.modified()?,
            created: meta.created().ok(),
            #[cfg(unix)]
            key: (meta.dev(), meta.ino(), meta.ctime(), meta.ctime_nsec()),
            #[cfg(windows)]
            key: (meta.file_attributes(), meta.creation_time(), meta.last_write_time()),
        })
    }
    fn read(path: &Path) -> std::io::Result<Self> {
        Self::from(fs::symlink_metadata(path)?)
    }
}

type DuplicateInventory = Vec<(PathBuf, DuplicateStamp)>;

/// Same exclusions as ordinary Duplicate: no previous versions or unsaved.new note. A marked
/// nested import/copy is not ours to read. No links are followed, even a link to a regular file.
fn duplicate_inventory(root: &Path, destination: bool, own_mark: bool) -> std::io::Result<DuplicateInventory> {
    duplicate_inventory_with_versions(root, destination, own_mark, false)
}

fn duplicate_inventory_with_versions(
    root: &Path,
    destination: bool,
    own_mark: bool,
    include_versions: bool,
) -> std::io::Result<DuplicateInventory> {
    let mut out = Vec::new();
    let mut look = vec![PathBuf::new()];
    while let Some(rel) = look.pop() {
        for entry in fs::read_dir(root.join(&rel))? {
            let entry = entry?;
            let name = entry.file_name();
            let kind = entry.file_type()?;
            if !destination
                && (name == UNSAVED
                    || (!include_versions
                        && kind.is_dir()
                        && crate::previous::is_version_folder(&name.to_string_lossy())))
            {
                continue;
            }
            if name == MAKING || name == IMPORTING {
                if destination && own_mark && rel.as_os_str().is_empty() && name == MAKING {
                    continue; // the strictly held outer copy journal, never a copied source file
                }
                return Err(duplicate_error("duplicate inventory contains an active or uncertain import"));
            }
            let child = rel.join(name);
            let stamp = DuplicateStamp::read(&root.join(&child))?;
            if stamp.directory {
                look.push(child.clone());
            }
            out.push((child, stamp));
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(out)
}

struct DuplicateArtwork {
    dir: DuplicateDir,
    files: DuplicateInventory,
    include_versions: bool,
}

impl DuplicateArtwork {
    fn capture(path: &Path) -> std::io::Result<Self> {
        Self::capture_with_versions(path, false)
    }

    fn capture_with_versions(path: &Path, include_versions: bool) -> std::io::Result<Self> {
        let dir = DuplicateDir::capture(path)?;
        if being_made(path)
            || crate::project::being_saved(path)
            || crate::folders::is_open(path)
            || !regular_duplicate_file(&path.join(ARTWORK_FILE))
            || read_artwork(path).is_none()
            || !duplicate_missing(&path.join(STACK_FILE))
        {
            return Err(duplicate_error("duplicate requires a closed published artwork"));
        }
        let files = duplicate_inventory_with_versions(path, false, false, include_versions)?;
        let plan = Self { dir, files, include_versions };
        plan.verify()?;
        Ok(plan)
    }

    fn verify(&self) -> std::io::Result<()> {
        self.dir.verify()?;
        if being_made(&self.dir.path)
            || crate::project::being_saved(&self.dir.path)
            || crate::folders::is_open(&self.dir.path)
            || !regular_duplicate_file(&self.dir.path.join(ARTWORK_FILE))
            || duplicate_inventory_with_versions(&self.dir.path, false, false, self.include_versions)? != self.files
        {
            return Err(duplicate_error("duplicate artwork changed"));
        }
        Ok(())
    }

    fn copy_to(&self, to: &Path, own_mark: bool) -> std::io::Result<DuplicateInventory> {
        crate::folders::unless_in_use(&self.dir.path, || {
            use std::io::{Read as _, Write as _};
            self.verify()?;
            let destination = DuplicateDir::capture(to)?;
            // The parent/stage root was freshly created; never merge into a preexisting child.
            for (rel, _) in self.files.iter().filter(|(_, s)| s.directory) {
                fs::create_dir(to.join(rel))?;
            }
            let mut buffer = vec![0u8; 128 * 1024];
            // An artwork document is written only after all its other files succeed.
            for (rel, expected) in self
                .files
                .iter()
                .filter(|(p, s)| !s.directory && p.as_path() != Path::new(ARTWORK_FILE))
                .chain(self.files.iter().filter(|(p, s)| !s.directory && p.as_path() == Path::new(ARTWORK_FILE)))
            {
                destination.verify()?;
                let source = self.dir.path.join(rel);
                let dest = to.join(rel);
                let document = rel.as_path() == Path::new(ARTWORK_FILE);
                let temporary =
                    if document { dest.with_extension(format!("{}.copying", fresh_name())) } else { dest.clone() };
                if DuplicateStamp::read(&source)? != *expected {
                    return Err(duplicate_error("duplicate source file changed"));
                }
                let mut from = fs::File::open(&source)?;
                if DuplicateStamp::from(from.metadata()?)? != *expected {
                    return Err(duplicate_error("duplicate opened a changed file"));
                }
                #[cfg(windows)]
                let opened = same_file::Handle::from_file(from.try_clone()?)?;
                let mut out = crate::storage::create_new(&temporary)?;
                let mut left = expected.size;
                loop {
                    let n = from.read(&mut buffer)?;
                    if n == 0 {
                        break;
                    }
                    left = left.checked_sub(n as u64).ok_or_else(|| duplicate_error("duplicate source grew"))?;
                    out.write_all(buffer.get(..n).ok_or_else(|| duplicate_error("invalid duplicate read"))?)?;
                }
                if left != 0
                    || DuplicateStamp::from(from.metadata()?)? != *expected
                    || DuplicateStamp::read(&source)? != *expected
                {
                    return Err(duplicate_error("duplicate source changed while reading"));
                }
                #[cfg(windows)]
                if same_file::Handle::from_path(&source)? != opened {
                    return Err(duplicate_error("duplicate source path changed"));
                }
                out.flush()?;
                out.sync_new(&temporary)?;
                let owned = out.owned_path(&temporary)?;
                owned.verify()?;
                drop(out);
                if document {
                    if !duplicate_missing(&dest) {
                        return Err(duplicate_error("duplicate destination already exists"));
                    }
                    // The original and its duplicate retain the same recency, as before.
                    fs::File::options().write(true).open(&temporary)?.set_modified(expected.modified)?;
                    fs::rename(&temporary, &dest)?;
                }
            }
            self.verify()?;
            destination.verify()?;
            let copied = duplicate_inventory(to, true, own_mark)?;
            if copied.len() != self.files.len()
                || copied
                    .iter()
                    .zip(&self.files)
                    .any(|((p, a), (q, b))| p != q || a.directory != b.directory || (!a.directory && a.size != b.size))
                || read_artwork_header(to).is_none()
            {
                return Err(duplicate_error("duplicate destination is incomplete"));
            }
            crate::project::cut_short::step();
            Ok(copied)
        })
        .ok_or_else(|| duplicate_error("duplicate source is open"))?
    }
}

fn regular_duplicate_file(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_file())
}

fn duplicate_missing(path: &Path) -> bool {
    matches!(fs::symlink_metadata(path), Err(e) if e.kind() == std::io::ErrorKind::NotFound)
}

/// An exact fresh name is reserved, and a complete owned marker strictly held, before any child
/// can be written. The outer journal covers the entire duplicate, including individually complete
/// children. Ordinary refused copies remove only their own verified reservation; interruption
/// leaves the same journal for the existing startup sweep.
struct DuplicateStage {
    dir: DuplicateDir,
    mark: crate::storage::OwnedPath,
    held: Option<fs::File>,
}

impl DuplicateStage {
    fn reserve(path: &Path) -> std::io::Result<Self> {
        Self::reserve_with_note(path, std::process::id().to_string().as_bytes())
    }

    fn reserve_with_note(path: &Path, journal: &[u8]) -> std::io::Result<Self> {
        use std::io::Write as _;
        fs::create_dir(path)?;
        let dir = DuplicateDir::capture(path)?;
        let mark = path.join(MAKING);
        let mut note = match crate::storage::create_new(&mark) {
            Ok(note) => note,
            Err(e) => {
                if dir.verify().is_ok() {
                    let _ = fs::remove_dir(path);
                }
                return Err(e);
            }
        };
        let written = note.write_all(journal).and_then(|()| note.flush()).and_then(|()| note.sync_new(&mark));
        let identity = note.owned_path(&mark);
        drop(note);
        let mark = match (written, identity) {
            (Ok(()), Ok(owned)) => owned,
            (written, identity) => {
                if let Ok(owned) = identity
                    && dir.verify().is_ok()
                {
                    let _ = owned.remove();
                    let _ = fs::remove_dir(path);
                }
                return Err(written.err().unwrap_or_else(|| duplicate_error("duplicate note identity unavailable")));
            }
        };
        let hold = fs::File::open(path.join(MAKING)).and_then(|f| {
            f.try_lock_shared().map_err(|e| std::io::Error::other(e.to_string()))?;
            Ok(f)
        });
        match hold {
            Ok(held) => {
                let stage = Self { dir, mark, held: Some(held) };
                stage.verify()?;
                Ok(stage)
            }
            Err(e) => {
                if dir.verify().is_ok() {
                    let _ = mark.remove();
                    let _ = fs::remove_dir(path);
                }
                Err(e)
            }
        }
    }

    fn verify(&self) -> std::io::Result<()> {
        self.dir.verify()?;
        self.mark.verify()?;
        if self.held.is_none() {
            return Err(duplicate_error("duplicate journal is not held"));
        }
        Ok(())
    }

    fn discard(mut self) {
        // No guessed cleanup of a substituted folder/journal.
        if self.verify().is_ok() {
            drop(self.held.take());
            if let Err(e) = fs::remove_dir_all(&self.dir.path) {
                log::warn!("refused duplicate retained: {e}");
            }
        } else {
            log::warn!("duplicate ownership changed; leaving uncertain contents alone");
        }
    }

    fn publish(mut self) -> std::io::Result<()> {
        self.verify()?;
        drop(self.held.take());
        self.mark.remove()?;
        if being_made(&self.dir.path) {
            return Err(duplicate_error("duplicate is still hidden"));
        }
        Ok(())
    }
}

/// Metadata and immediate membership of the selected original stack. Unshown, unmarked
/// unknown folders stay in the original for explicit Recovery, as before; a readable source
/// artwork is mandatory once included, not something a failed copy may silently skip.
#[derive(PartialEq, Eq)]
struct DuplicateStack {
    name: Vec<u8>,
    order: Option<String>,
    children: Vec<PathBuf>,
    files: Vec<PathBuf>,
    shown: Vec<PathBuf>,
}

fn duplicate_stack(path: &Path) -> std::io::Result<DuplicateStack> {
    if being_made(path)
        || !regular_duplicate_file(&path.join(STACK_FILE))
        || !duplicate_missing(&path.join(ARTWORK_FILE))
    {
        return Err(duplicate_error("duplicate stack is not a published stack"));
    }
    let name = fs::read(path.join(STACK_FILE))?;
    if !serde_json::from_slice::<serde_json::Value>(&name)
        .ok()
        .is_some_and(|j| j.get("name").and_then(serde_json::Value::as_str).is_some())
    {
        return Err(duplicate_error("duplicate stack name is not readable"));
    }
    let order = if duplicate_missing(&path.join(ORDER_FILE)) {
        None
    } else if regular_duplicate_file(&path.join(ORDER_FILE)) {
        Some(fs::read_to_string(path.join(ORDER_FILE))?)
    } else {
        return Err(duplicate_error("duplicate stack order is unavailable"));
    };
    let mut children = Vec::new();
    let mut files = Vec::new();
    let mut present = Vec::new();
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        let file = entry.path();
        let stamp = DuplicateStamp::read(&file)?;
        if stamp.directory {
            children.push(file.clone());
            if !is_deleted(&file) && !crate::previous::is_version_folder(&name_of(&file)) {
                let Some(name) = file.file_name().and_then(|n| n.to_str()) else {
                    return Err(duplicate_error("duplicate stack has an ambiguous member"));
                };
                if regular_duplicate_file(&file.join(ARTWORK_FILE))
                    && let Some(artwork) = read_artwork(&file)
                {
                    present.push((name.to_owned(), artwork.modified_ms));
                }
            }
        } else {
            files.push(file);
        }
    }
    children.sort();
    files.sort();
    let saved: Vec<String> =
        order.as_deref().unwrap_or_default().lines().filter(|l| !l.trim().is_empty()).map(str::to_owned).collect();
    let shown = arrange(&present, &saved).iter().map(|n| path.join(n)).collect();
    Ok(DuplicateStack { name, order, children, files, shown })
}

struct DuplicatePlan {
    root: DuplicateDir,
    parent: Option<DuplicateDir>,
    source: DuplicateDir,
    stack: Option<DuplicateStack>,
    artworks: Vec<DuplicateArtwork>,
}

impl DuplicatePlan {
    fn capture(store: &ArtworkStore, source: &Path) -> std::io::Result<Self> {
        use std::path::Component::Normal;
        let relative = source.strip_prefix(&store.root).map_err(std::io::Error::other)?;
        let mut parts = relative.components();
        let root = DuplicateDir::capture(&store.root)?;
        let parent = match (parts.next(), parts.next(), parts.next()) {
            (Some(Normal(_)), None, None) if source.parent() == Some(store.root.as_path()) => None,
            (Some(Normal(_)), Some(Normal(_)), None) => {
                let parent = source.parent().ok_or_else(|| duplicate_error("duplicate source parent unavailable"))?;
                let pin = DuplicateDir::capture(parent)?;
                if parent.parent() != Some(store.root.as_path())
                    || being_made(parent)
                    || !regular_duplicate_file(&parent.join(STACK_FILE))
                    || !duplicate_missing(&parent.join(ARTWORK_FILE))
                    || is_deleted(parent)
                    || crate::previous::is_version_folder(&name_of(parent))
                {
                    return Err(duplicate_error("duplicate source is not in a local published stack"));
                }
                Some(pin)
            }
            _ => return Err(duplicate_error("duplicate source is not a local Gallery entry")),
        };
        if is_deleted(source) || crate::previous::is_version_folder(&name_of(source)) || being_made(source) {
            return Err(duplicate_error("duplicate source is hidden"));
        }
        let source = DuplicateDir::capture(source)?;
        let stack = if parent.is_none() && regular_duplicate_file(&source.path.join(STACK_FILE)) {
            Some(duplicate_stack(&source.path)?)
        } else {
            None
        };
        let artworks = if let Some(stack) = &stack {
            if stack.shown.is_empty() {
                return Err(duplicate_error("duplicate stack has no published artwork"));
            }
            stack.shown.iter().map(|p| DuplicateArtwork::capture(p)).collect::<std::io::Result<Vec<_>>>()?
        } else {
            vec![DuplicateArtwork::capture(&source.path)?]
        };
        let result = Self { root, parent, source, stack, artworks };
        result.verify()?;
        Ok(result)
    }

    fn parent(&self) -> &Path {
        self.parent.as_ref().map_or(self.root.path.as_path(), |p| p.path.as_path())
    }

    fn verify(&self) -> std::io::Result<()> {
        self.root.verify()?;
        if let Some(parent) = &self.parent {
            parent.verify()?;
            if being_made(&parent.path)
                || !regular_duplicate_file(&parent.path.join(STACK_FILE))
                || !duplicate_missing(&parent.path.join(ARTWORK_FILE))
            {
                return Err(duplicate_error("duplicate parent stack changed"));
            }
        }
        self.source.verify()?;
        if let Some(stack) = &self.stack
            && duplicate_stack(&self.source.path)? != *stack
        {
            return Err(duplicate_error("duplicate stack changed"));
        }
        for artwork in &self.artworks {
            artwork.verify()?;
        }
        Ok(())
    }

    /// Copy all admitted children, or refuse the entire new stack. No per-child publish marker:
    /// the held outer journal protects the whole subtree from list/recovery/sweep.
    fn build(&self, stage: &DuplicateStage) -> std::io::Result<Vec<(PathBuf, DuplicateInventory)>> {
        let mut made = Vec::new();
        for artwork in &self.artworks {
            stage.verify()?;
            let at = if self.stack.is_some() {
                let dir = stage.dir.path.join(fresh_name());
                fs::create_dir(&dir)?;
                dir
            } else {
                stage.dir.path.clone()
            };
            let copied = artwork.copy_to(&at, self.stack.is_none())?;
            made.push((at.clone(), copied));
            #[cfg(test)]
            duplicate_hook::child(&stage.dir.path, &at);
        }
        Ok(made)
    }

    fn verify_copy(&self, stage: &DuplicateStage, made: &[(PathBuf, DuplicateInventory)]) -> std::io::Result<()> {
        stage.verify()?;
        if made.len() != self.artworks.len() {
            return Err(duplicate_error("duplicate lost a child"));
        }
        for (at, copied) in made {
            if duplicate_inventory(at, true, self.stack.is_none())? != *copied || read_artwork_header(at).is_none() {
                return Err(duplicate_error("duplicate child changed or disappeared"));
            }
        }
        if self.stack.is_some() {
            let mut expected: Vec<PathBuf> = made.iter().map(|(at, _)| at.clone()).collect();
            expected.push(stage.dir.path.join(MAKING));
            expected.sort();
            let mut actual =
                fs::read_dir(&stage.dir.path)?.map(|e| e.map(|p| p.path())).collect::<std::io::Result<Vec<_>>>()?;
            actual.sort();
            if expected != actual {
                return Err(duplicate_error("duplicate stack has unexpected or missing content"));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
pub(crate) mod duplicate_hook {
    use std::cell::RefCell;
    use std::path::Path;
    type Hook = Box<dyn FnMut(&Path, &Path)>;
    thread_local! { static CHILD: RefCell<Option<Hook>> = const { RefCell::new(None) }; }
    pub(crate) fn with_child<T>(hook: Hook, run: impl FnOnce() -> T) -> T {
        struct Reset(Option<Hook>);
        impl Drop for Reset {
            fn drop(&mut self) {
                CHILD.with(|s| *s.borrow_mut() = self.0.take());
            }
        }
        let old = CHILD.with(|s| s.replace(Some(hook)));
        let _reset = Reset(old);
        run()
    }
    pub(super) fn child(stage: &Path, copied: &Path) {
        CHILD.with(|s| {
            if let Some(hook) = s.borrow_mut().as_mut() {
                hook(stage, copied);
            }
        });
    }
}

// Gallery listing needs only the two dimensions of a saved document.
// Deserialize discarded fields with the same ordinary JSON scalar/sequence
// validation as the former Value tree (including number range and nested
// parse errors), but without allocating all layers, profiles and guides.
// This is a header read, never admission of a whole saved document.
struct Discarded;
impl<'de> serde::Deserialize<'de> for Discarded {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        use serde::de::{MapAccess, SeqAccess, Visitor};
        struct Discard;
        impl<'de> Visitor<'de> for Discard {
            type Value = Discarded;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a JSON value")
            }
            fn visit_unit<E: serde::de::Error>(self) -> Result<Self::Value, E> {
                Ok(Discarded)
            }
            fn visit_bool<E: serde::de::Error>(self, _: bool) -> Result<Self::Value, E> {
                Ok(Discarded)
            }
            fn visit_i64<E: serde::de::Error>(self, _: i64) -> Result<Self::Value, E> {
                Ok(Discarded)
            }
            fn visit_u64<E: serde::de::Error>(self, _: u64) -> Result<Self::Value, E> {
                Ok(Discarded)
            }
            fn visit_f64<E: serde::de::Error>(self, _: f64) -> Result<Self::Value, E> {
                Ok(Discarded)
            }
            fn visit_str<E: serde::de::Error>(self, _: &str) -> Result<Self::Value, E> {
                Ok(Discarded)
            }
            fn visit_seq<S: SeqAccess<'de>>(self, mut seq: S) -> Result<Self::Value, S::Error> {
                while seq.next_element::<Discarded>()?.is_some() {}
                Ok(Discarded)
            }
            fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Self::Value, M::Error> {
                while map.next_entry::<String, Discarded>()?.is_some() {}
                Ok(Discarded)
            }
        }
        d.deserialize_any(Discard)
    }
}
#[derive(Default)]
struct GalleryDimensions {
    width: u32,
    height: u32,
}
impl<'de> serde::Deserialize<'de> for GalleryDimensions {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        use serde::de::{MapAccess, SeqAccess, Visitor};
        struct Dimensions;
        impl<'de> Visitor<'de> for Dimensions {
            type Value = GalleryDimensions;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("the artwork's document")
            }
            // The previous Value projection returned zero dimensions for
            // a non-object document. Keep that discoverability/fallback.
            fn visit_unit<E: serde::de::Error>(self) -> Result<Self::Value, E> {
                Ok(GalleryDimensions::default())
            }
            fn visit_bool<E: serde::de::Error>(self, _: bool) -> Result<Self::Value, E> {
                Ok(GalleryDimensions::default())
            }
            fn visit_i64<E: serde::de::Error>(self, _: i64) -> Result<Self::Value, E> {
                Ok(GalleryDimensions::default())
            }
            fn visit_u64<E: serde::de::Error>(self, _: u64) -> Result<Self::Value, E> {
                Ok(GalleryDimensions::default())
            }
            fn visit_f64<E: serde::de::Error>(self, _: f64) -> Result<Self::Value, E> {
                Ok(GalleryDimensions::default())
            }
            fn visit_str<E: serde::de::Error>(self, _: &str) -> Result<Self::Value, E> {
                Ok(GalleryDimensions::default())
            }
            fn visit_seq<S: SeqAccess<'de>>(self, mut seq: S) -> Result<Self::Value, S::Error> {
                while seq.next_element::<Discarded>()?.is_some() {}
                Ok(GalleryDimensions::default())
            }
            fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Self::Value, M::Error> {
                let mut found = GalleryDimensions::default();
                while let Some(key) = map.next_key::<String>()? {
                    match key.as_str() {
                        // retain exactly the Value::as_u64 convention,
                        // last repeated field wins, and the old u32 cast.
                        "width" => found.width = map.next_value::<serde_json::Value>()?.as_u64().unwrap_or(0) as u32,
                        "height" => found.height = map.next_value::<serde_json::Value>()?.as_u64().unwrap_or(0) as u32,
                        _ => {
                            map.next_value::<Discarded>()?;
                        }
                    }
                }
                Ok(found)
            }
        }
        d.deserialize_any(Dimensions)
    }
}

fn read_artwork(dir: &Path) -> Option<GalleryArtwork> {
    read_artwork_checked(dir).ok().flatten()
}

fn read_artwork_checked(dir: &Path) -> std::io::Result<Option<GalleryArtwork>> {
    // still being imported
    if being_made(dir) {
        return Ok(None);
    }
    read_artwork_header_checked(dir)
}

/// Verify the header inside a held duplicate journal, without granting Gallery visibility.
fn read_artwork_header(dir: &Path) -> Option<GalleryArtwork> {
    read_artwork_header_checked(dir).ok().flatten()
}

/// Ordinary projection still omits damaged headers. Recovery must also be
/// able to tell an unreadable saved file from a successfully read invalid one.
fn read_artwork_header_checked(dir: &Path) -> std::io::Result<Option<GalleryArtwork>> {
    let file = dir.join(ARTWORK_FILE);
    #[derive(serde::Deserialize)]
    struct Header {
        document: GalleryDimensions,
        #[serde(default)]
        name: serde_json::Value,
        #[serde(default, deserialize_with = "crate::artwork_title::deserialize_receipt")]
        generated_untitled_name: Option<String>,
        #[serde(default)]
        turns: serde_json::Value,
    }
    #[cfg(test)]
    crate::project::recovery_read_hook::reading(&file)?;
    let input = std::io::BufReader::new(fs::File::open(&file)?);
    let json: Header = match serde_json::from_reader(input) {
        Ok(header) => header,
        Err(e) if e.is_io() => return Err(e.into()),
        Err(_) => return Ok(None),
    };
    let raw = json.name.as_str();
    let generated_untitled =
        raw.is_some_and(|name| crate::artwork_title::generated(name, json.generated_untitled_name.as_deref()));
    Ok(Some(GalleryArtwork {
        dir: dir.to_string_lossy().into_owned(),
        name: raw.unwrap_or(crate::tr(UNTITLED)).to_owned(),
        generated_untitled,
        width: json.document.width,
        height: json.document.height,
        modified_ms: modified(&file),
        turns: json.turns.as_u64().map_or(0, |t| (t % 4) as u32),
    }))
}

/// A first save of the artwork in `dir` cut short once all of it was written, put in place (see
/// `project::finish_first_save`): not one being imported. True if it was.
fn finish_first_save(dir: &Path) -> std::io::Result<bool> {
    let _keeping = keeping();
    let finished = !being_made(dir) && crate::project::finish_first_save(dir)?;
    if finished {
        artwork_made(dir);
    }
    Ok(finished)
}

/// Recovery may not enter an import/copy/save subtree, including individually complete children
/// of a still-journaled stack duplicate. Unknown markers/links are refusal, not proof of absence.
fn recovery_owned(root: &Path, dir: &Path) -> bool {
    use std::path::Component::Normal;
    let Ok(relative) = dir.strip_prefix(root) else { return false };
    if !fs::symlink_metadata(root).is_ok_and(|m| m.file_type().is_dir()) {
        return false;
    }
    let mut at = root.to_path_buf();
    for part in relative.components() {
        let Normal(name) = part else { return false };
        at.push(name);
        let Ok(meta) = fs::symlink_metadata(&at) else { return false };
        if !meta.file_type().is_dir()
            || is_deleted(&at)
            || crate::previous::is_version_folder(&name_of(&at))
            || being_made(&at)
            || crate::project::being_saved(&at)
            || crate::folders::is_open(&at)
        {
            return false;
        }
        for name in [ARTWORK_FILE, STACK_FILE] {
            match fs::symlink_metadata(at.join(name)) {
                Ok(m) if m.file_type().is_file() => (),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
                _ => return false,
            }
        }
        match fs::symlink_metadata(at.join("layers")) {
            Ok(m) if m.file_type().is_dir() => (),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            _ => return false,
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt as _;
            if meta.file_attributes() & 0x400 != 0 {
                return false;
            }
        }
    }
    at != root
}

// Recovery inventories are observations, never mutation permission from a partial iterator.
// Retain directory evidence from both traversals, rather than inferring a loss from a missing row.
#[derive(PartialEq, Eq)]
struct RecoveryInventory {
    at: PathBuf,
    identity: DuplicateStamp,
    children: Vec<(PathBuf, DuplicateStamp)>,
}

impl RecoveryInventory {
    fn capture(at: &Path) -> std::io::Result<Self> {
        let identity = DuplicateStamp::read(at)?;
        if !identity.directory {
            return Err(duplicate_error("recovery parent changed"));
        }
        let listed = listing_folders(at);
        if !listed.complete {
            return Err(duplicate_error("recovery inventory interrupted"));
        }
        let mut children = listed
            .dirs
            .into_iter()
            .map(|dir| {
                let stamp = DuplicateStamp::read(&dir)?;
                if !stamp.directory {
                    return Err(duplicate_error("recovery child changed"));
                }
                Ok((dir, stamp))
            })
            .collect::<std::io::Result<Vec<_>>>()?;
        children.sort_by(|a, b| a.0.cmp(&b.0));
        if DuplicateStamp::read(at)? != identity {
            return Err(duplicate_error("recovery inventory changed"));
        }
        Ok(Self { at: at.to_path_buf(), identity, children })
    }

    fn verify(&self) -> bool {
        Self::capture(&self.at).is_ok_and(|actual| actual == *self)
    }
}

struct RecoveryTarget {
    owned: DuplicateDir,
    ancestors: Vec<DuplicateDir>,
    mend: Option<Box<RecoveryMend>>,
}

impl RecoveryTarget {
    fn capture(root: &Path, dir: &Path) -> std::io::Result<Self> {
        if !recovery_owned(root, dir) {
            return Err(duplicate_error("recovery child is not owned"));
        }
        let owned = DuplicateDir::capture(dir)?;
        let mut ancestors = Vec::new();
        let mut parent = dir.parent();
        while let Some(at) = parent {
            if at == root {
                break;
            }
            ancestors.push(DuplicateDir::capture(at)?);
            parent = at.parent();
        }
        if parent != Some(root) {
            return Err(duplicate_error("recovery parent changed"));
        }
        let target = Self { owned, ancestors, mend: None };
        if !target.verify(root) {
            return Err(duplicate_error("recovery identity changed"));
        }
        Ok(target)
    }

    fn path(&self) -> &Path {
        &self.owned.path
    }
    fn verify(&self, root: &Path) -> bool {
        self.owned.verify().is_ok()
            && self.ancestors.iter().all(|p| p.verify().is_ok())
            && recovery_owned(root, self.path())
    }

    fn verify_mend(&self) -> bool {
        self.mend.as_ref().is_none_or(|mend| mend.verify(&self.owned).is_ok())
    }
}

/// A genuinely missing published document differs from one that cannot
/// be opened now, including an I/O failure while streaming its header.
fn recovery_artwork(dir: &Path) -> std::io::Result<Option<GalleryArtwork>> {
    match listing_control(&dir.join(ARTWORK_FILE)) {
        Some(false) => Ok(None),
        Some(true) => read_artwork_checked(dir),
        None => Err(duplicate_error("unavailable recovery document")), // i18n: literal — internal repair diagnostic
    }
}

/// A retained actual repair file, not merely a candidate name/mtime.
/// Holding the opened file lets an exclusive rename be verified as the
/// same file at its new name, despite its legitimate change of ctime.
struct MendFile {
    path: PathBuf,
    input: fs::File,
    owner: crate::storage::OwnedPath,
    stamp: DuplicateStamp,
}

impl MendFile {
    fn capture(parent: &DuplicateDir, leaf: &str) -> std::io::Result<Self> {
        parent.verify()?;
        let path = parent.path.join(leaf);
        let input = parent.regular(leaf)?;
        let stamp = DuplicateStamp::from(input.metadata()?)?;
        if stamp.directory {
            return Err(duplicate_error("recovery file is not a regular document")); // i18n: literal — internal recovery diagnostic
        }
        let owner = crate::storage::OwnedPath::from_open_file(&path, &input)?;
        let file = Self { path, input, owner, stamp };
        file.verify(parent)?;
        Ok(file)
    }

    fn verify(&self, parent: &DuplicateDir) -> std::io::Result<()> {
        parent.verify()?;
        if self.path.parent() != Some(parent.path.as_path()) {
            return Err(duplicate_error("recovery file parent changed")); // i18n: literal — internal recovery diagnostic
        }
        if DuplicateStamp::from(self.input.metadata()?)? != self.stamp {
            return Err(duplicate_error("recovery file stamp changed")); // i18n: literal — internal recovery diagnostic
        }
        self.owner.verify()?;
        parent.verify()
    }

    fn whole(&self, parent: &DuplicateDir) -> std::io::Result<bool> {
        use std::io::{Read as _, Seek as _};
        self.verify(parent)?;
        #[cfg(test)]
        crate::project::recovery_read_hook::reading(&self.path)?;
        // Preserve the existing distinction between a successfully read
        // malformed document and an I/O refusal, but read this very file.
        let mut input = self.input.try_clone()?;
        input.rewind()?;
        let mut bytes = Vec::new();
        input.read_to_end(&mut bytes)?;
        self.verify(parent)?;
        Ok(serde_json::from_slice::<serde_json::Value>(&bytes).ok().is_some_and(|j| j.get("document").is_some()))
    }

    fn moved_to(&self, path: &Path) -> std::io::Result<crate::storage::OwnedPath> {
        let actual = DuplicateStamp::from(self.input.metadata()?)?;
        // Rename can legitimately change ctime, but not its payload size
        // or modification time. Verify the same held file at its new name.
        if actual.directory || actual.size != self.stamp.size || actual.modified != self.stamp.modified {
            return Err(duplicate_error("recovery file changed as it moved")); // i18n: literal — internal recovery diagnostic
        }
        let owner = crate::storage::OwnedPath::from_open_file(path, &self.input)?;
        owner.verify()?;
        Ok(owner)
    }
}

struct RecoveryMend {
    parent: DuplicateDir,
    current: Option<MendFile>,
    candidates: MendCandidates,
}

struct MendCandidates {
    observed: Vec<(String, DuplicateStamp)>,
    newer_malformed: Vec<MendFile>,
    staged: MendFile,
}

impl MendCandidates {
    fn verify(&self, parent: &DuplicateDir) -> std::io::Result<()> {
        if mend_inventory(parent)? != self.observed {
            return Err(duplicate_error("staged recovery inventory changed")); // i18n: literal — internal recovery diagnostic
        }
        for newer in &self.newer_malformed {
            newer.verify(parent)?;
        }
        self.staged.verify(parent)
    }

    fn read_again(&self, parent: &DuplicateDir) -> std::io::Result<()> {
        self.verify(parent)?;
        for newer in &self.newer_malformed {
            if newer.whole(parent)? {
                return Err(duplicate_error("newer recovery document became readable")); // i18n: literal — internal recovery diagnostic
            }
        }
        if !self.staged.whole(parent)? {
            return Err(duplicate_error("selected recovery document is no longer whole")); // i18n: literal — internal recovery diagnostic
        }
        self.verify(parent)
    }
}

fn verify_mend_current(parent: &DuplicateDir, current: Option<&MendFile>) -> std::io::Result<()> {
    if let Some(current) = current {
        current.verify(parent)
    } else {
        parent.verify()?;
        if !duplicate_missing(&parent.path.join(ARTWORK_FILE)) {
            return Err(duplicate_error("missing recovery document changed")); // i18n: literal — internal recovery diagnostic
        }
        parent.verify()
    }
}

impl RecoveryMend {
    fn verify(&self, original: &DuplicateDir) -> std::io::Result<()> {
        if !self.parent.same_owner(original) {
            return Err(duplicate_error("recovery document location changed")); // i18n: literal — internal recovery diagnostic
        }
        original.verify()?;
        verify_mend_current(&self.parent, self.current.as_ref())?;
        self.candidates.verify(&self.parent)?;
        original.verify()
    }
}

fn mend_files(parent: &DuplicateDir) -> std::io::Result<Vec<(String, DuplicateStamp)>> {
    parent.verify()?;
    let mut candidates = Vec::new();
    for entry in fs::read_dir(&parent.path)? {
        let entry = entry?;
        let name = entry.file_name();
        let name = name.to_str().ok_or_else(|| duplicate_error("ambiguous repair file"))?;
        if name.starts_with("artwork.") && name.ends_with(".tmp") {
            if !entry.file_type()?.is_file() {
                return Err(duplicate_error("foreign repair file"));
            }
            let stamp = DuplicateStamp::read(&entry.path())?;
            candidates.push((name.to_owned(), stamp));
        }
    }
    parent.verify()?;
    Ok(candidates)
}

fn mend_inventory(parent: &DuplicateDir) -> std::io::Result<Vec<(String, DuplicateStamp)>> {
    let mut inventory = mend_files(parent)?;
    inventory.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(inventory)
}

/// The existing damaged-document fallback uses the newest whole staged
/// document by modification time. Unavailable newer evidence is not damage.
/// Keep the original chosen file and the actually read newer malformed
/// candidates; changes/arrival of a newer candidate require a fresh repair.
fn newest_mend_document(parent: &DuplicateDir) -> std::io::Result<Option<MendCandidates>> {
    let mut candidates = mend_files(parent)?;
    let mut observed = candidates.clone();
    observed.sort_by(|a, b| a.0.cmp(&b.0));
    candidates.sort_by_key(|(_, stamp)| millis(stamp.modified));
    let mut newer_malformed = Vec::new();
    for (name, expected) in candidates.into_iter().rev() {
        let selected = MendFile::capture(parent, &name)?;
        if selected.stamp != expected {
            return Err(duplicate_error("staged recovery document changed during selection")); // i18n: literal — internal recovery diagnostic
        }
        if selected.whole(parent)? {
            let candidates = MendCandidates { observed, newer_malformed, staged: selected };
            candidates.verify(parent)?;
            return Ok(Some(candidates));
        }
        newer_malformed.push(selected);
    }
    if mend_inventory(parent)? != observed {
        return Err(duplicate_error("staged recovery inventory changed")); // i18n: literal — internal recovery diagnostic
    }
    Ok(None)
}

enum RecoveryCandidate {
    ExistingOrFirstSave,
    Mend(Box<RecoveryMend>),
}

/// Eligible evidence, read without promoting a save, renaming a file or inventing a stack name.
/// Unknown entries or a failed read of a candidate inventory never authorize recovery.
fn recovery_candidate(dir: &Path) -> std::io::Result<Option<RecoveryCandidate>> {
    if !listing_repair_possible(dir) {
        return Err(duplicate_error("incomplete repair inventory")); // i18n: literal — internal repair diagnostic
    }
    let parent = DuplicateDir::capture(dir)?;
    let current = match listing_control(&dir.join(ARTWORK_FILE)) {
        Some(false) => None,
        Some(true) => Some(MendFile::capture(&parent, ARTWORK_FILE)?),
        None => return Err(duplicate_error("unavailable recovery document")), // i18n: literal — internal repair diagnostic
    };
    let readable = recovery_artwork(dir)?.is_some();
    verify_mend_current(&parent, current.as_ref())?;
    if readable || crate::project::first_save_available(dir)? {
        return Ok(Some(RecoveryCandidate::ExistingOrFirstSave));
    }
    let Some(candidates) = newest_mend_document(&parent)? else { return Ok(None) };
    verify_mend_current(&parent, current.as_ref())?;
    candidates.verify(&parent)?;
    Ok(Some(RecoveryCandidate::Mend(Box::new(RecoveryMend { parent, current, candidates }))))
}

/// A valid direct artwork or a member of a real named direct stack is visible; an interrupted
/// first save at such a location is repaired in place, as the ordinary Gallery list would do.
fn recovery_visible_location(root: &Path, dir: &Path) -> bool {
    let Some(parent) = dir.parent() else {
        return false;
    };
    parent == root
        || (parent.parent() == Some(root) && listing_controls(parent) == Some((false, true)) && !being_made(parent))
}

/// Mends an artwork folder whose artwork file is gone or successfully
/// read as damaged from a whole staged copy, retaining the damaged file.
/// A temporary read error never grants authority to put that file aside.
fn mend_artwork(target: &RecoveryTarget) -> std::io::Result<bool> {
    let dir = target.path();
    if being_made(dir) || crate::project::being_saved(dir) || crate::folders::is_open(dir) {
        return Ok(false);
    }
    if !listing_repair_possible(dir) {
        return Err(duplicate_error("incomplete repair inventory")); // i18n: literal — internal repair diagnostic
    }
    let Some(mend) = &target.mend else {
        // The observed candidate was either already readable or an
        // interrupted first save. Preserve those existing recovery paths
        // without adopting a new damaged-document fallback by pathname.
        return if recovery_artwork(dir)?.is_some() {
            Ok(true)
        } else {
            Ok(finish_first_save(dir)? && recovery_artwork(dir)?.is_some())
        };
    };
    #[cfg(test)]
    mend_hook::hit(dir, mend_hook::Point::BeforeRead);
    mend.verify(&target.owned)?;
    // Keep the independent second read/refusal boundary of recovery. Do
    // not substitute a later valid file, or fall back to an older name.
    let readable = recovery_artwork(dir)?.is_some();
    mend.verify(&target.owned)?;
    if readable {
        return Ok(true);
    }
    mend.candidates.read_again(&mend.parent)?;
    let directory = OrderDirectory::capture(dir)?;
    if !target.owned.same_owner(&directory.pin) {
        return Err(duplicate_error("recovery publication directory changed")); // i18n: literal — internal recovery diagnostic
    }
    #[cfg(test)]
    mend_hook::hit(dir, mend_hook::Point::BeforePublish);
    directory.verify()?;
    mend.verify(&target.owned)?;
    let file = dir.join(ARTWORK_FILE);
    let damaged = dir.join(format!("{ARTWORK_FILE}.damaged"));
    let aside = if let Some(current) = &mend.current {
        // These are exclusive renames, not a check-then-replacing rename.
        // Unsupported filesystems refuse, leaving the original files alone.
        exclusive_gallery_rename(
            &directory,
            std::ffi::OsStr::new(ARTWORK_FILE),
            &directory,
            damaged.file_name().ok_or_else(|| duplicate_error("unnamed damaged document"))?, // i18n: literal — internal recovery diagnostic
        )?;
        Some((current, current.moved_to(&damaged)?))
    } else {
        None
    };
    #[cfg(test)]
    mend_hook::hit(dir, mend_hook::Point::AfterAside);
    let promoted = (|| -> std::io::Result<()> {
        directory.verify()?;
        mend.parent.verify()?;
        if let Some((_, owner)) = &aside {
            owner.verify()?;
        }
        mend.candidates.verify(&mend.parent)?;
        exclusive_gallery_rename(
            &directory,
            mend.candidates
                .staged
                .path
                .file_name()
                .ok_or_else(|| duplicate_error("unnamed staged recovery document"))?, // i18n: literal — internal recovery diagnostic
            &directory,
            std::ffi::OsStr::new(ARTWORK_FILE),
        )
    })();
    if let Err(e) = promoted {
        if let Some((old, owner)) = &aside
            && duplicate_missing(&file)
        {
            let rolled_back = (|| -> std::io::Result<()> {
                directory.verify()?;
                mend.parent.verify()?;
                owner.verify()?;
                exclusive_gallery_rename(
                    &directory,
                    damaged.file_name().ok_or_else(|| duplicate_error("unnamed damaged document"))?, // i18n: literal — internal recovery diagnostic
                    &directory,
                    std::ffi::OsStr::new(ARTWORK_FILE),
                )?;
                old.moved_to(&file)?.verify()?;
                directory.verify()
            })();
            if let Err(rollback) = rolled_back {
                log::warn!("retaining damaged artwork after refused recovery: {rollback}");
            }
        }
        return Err(e);
    }
    // A successful OS rename is not authority to read an unrelated file
    // that may have subsequently occupied its destination.
    let placed = mend.candidates.staged.moved_to(&file)?;
    directory.verify()?;
    let recovered = recovery_artwork(dir)?;
    placed.verify()?;
    if let Some((_, owner)) = aside {
        owner.verify()?;
    }
    directory.verify()?;
    Ok(recovered.is_some())
}

#[cfg(test)]
pub(crate) mod mend_hook {
    use super::*;
    use std::cell::RefCell;

    #[derive(Clone, Copy, PartialEq, Eq)]
    pub(crate) enum Point {
        BeforeRead,
        BeforePublish,
        AfterAside,
    }

    type Hook = (PathBuf, Point, Box<dyn FnOnce()>);
    thread_local! { static AT_MEND: RefCell<Option<Hook>> = const { RefCell::new(None) }; }

    pub(crate) fn at<T>(dir: &Path, point: Point, change: impl FnOnce() + 'static, run: impl FnOnce() -> T) -> T {
        struct Clear;
        impl Drop for Clear {
            fn drop(&mut self) {
                AT_MEND.with_borrow_mut(|hook| *hook = None);
            }
        }
        AT_MEND.with_borrow_mut(|hook| {
            assert!(hook.is_none());
            *hook = Some((dir.to_path_buf(), point, Box::new(change)));
        });
        let _clear = Clear;
        run()
    }

    pub(super) fn hit(dir: &Path, point: Point) {
        let change = AT_MEND.with_borrow_mut(|hook| {
            if hook.as_ref().is_some_and(|(folder, when, _)| folder == dir && *when == point) {
                hook.take().map(|(_, _, change)| change)
            } else {
                None
            }
        });
        if let Some(change) = change {
            change();
        }
    }
}

// A maintained ordering is a transaction of its admitted directory, not its reusable name.
// Unix publication is relative to the retained fd. Windows holds directories with delete-sharing
// disabled and refuses unsupported/reparse identities; no unguarded fallback for another platform.
struct OrderDirectory {
    pin: DuplicateDir,
    #[cfg(windows)]
    _no_delete: fs::File,
}

impl OrderDirectory {
    fn capture(path: &Path) -> std::io::Result<Self> {
        #[cfg(windows)]
        let no_delete = {
            use std::os::windows::fs::OpenOptionsExt as _;
            // FILE_LIST_DIRECTORY, FILE_SHARE_READ | FILE_SHARE_WRITE (not DELETE),
            // FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT.
            fs::File::options().access_mode(1).share_mode(3).custom_flags(0x0220_0000).open(path)?
        };
        let pin = DuplicateDir::capture(path)?;
        #[cfg(windows)]
        if same_file::Handle::from_file(no_delete.try_clone()?)? != pin.key {
            return Err(duplicate_error("ordering folder changed during admission"));
        }
        Ok(Self {
            pin,
            #[cfg(windows)]
            _no_delete: no_delete,
        })
    }

    fn verify(&self) -> std::io::Result<()> {
        self.pin.verify()
    }

    fn regular(&self, name: &str) -> std::io::Result<fs::File> {
        self.pin.regular(name)
    }

    // On Unix advisory lock is on the root directory inode itself, never a replaced order file.
    // Windows uses a persistent, empty root-local lock file with a non-delete-shared open handle.
    // Nonblocking: an active/unsupported lock leaves the order unchanged and a later list retries.
    fn lock(&self) -> std::io::Result<fs::File> {
        #[cfg(unix)]
        let file = self.pin._file.try_clone()?;
        #[cfg(windows)]
        let file = {
            use std::os::windows::fs::OpenOptionsExt as _;
            self.verify()?;
            let file = fs::File::options()
                .read(true)
                .write(true)
                .create(true)
                .truncate(false)
                .share_mode(3)
                .custom_flags(0x0020_0000)
                .open(self.pin.path.join(".gallery-order.lock"))?;
            if !file.metadata()?.is_file() || file.metadata()?.len() != 0 {
                return Err(duplicate_error("order lock is not an empty regular file"));
            }
            DuplicateStamp::from(file.metadata()?)?;
            file
        };
        #[cfg(any(unix, windows))]
        {
            file.try_lock().map_err(|_| duplicate_error("gallery order is busy or unavailable"))?;
            Ok(file)
        }
        #[cfg(not(any(unix, windows)))]
        Err(duplicate_error("ordering lock unavailable"))
    }
}

#[derive(PartialEq, Eq)]
struct OrderFile {
    stamp: DuplicateStamp,
    bytes: Vec<u8>,
    #[cfg(windows)]
    identity: same_file::Handle,
}

fn captured_order(dir: &OrderDirectory) -> std::io::Result<Option<OrderFile>> {
    use std::io::Read as _;
    let mut file = match dir.regular(ORDER_FILE) {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    let stamp = DuplicateStamp::from(file.metadata()?)?;
    const MAX_ORDER: u64 = MAX_ORDER_BYTES as u64;
    if stamp.directory || stamp.size > MAX_ORDER {
        return Err(duplicate_error("order is not a bounded regular file"));
    }
    let mut bytes = Vec::new();
    (&mut file).take(MAX_ORDER + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 != stamp.size
        || DuplicateStamp::from(file.metadata()?)? != stamp
        || std::str::from_utf8(&bytes).is_err()
    {
        return Err(duplicate_error("order changed while being read"));
    }
    Ok(Some(OrderFile {
        stamp,
        bytes,
        #[cfg(windows)]
        identity: same_file::Handle::from_file(file)?,
    }))
}

// The obtained handles, not a subsequent pathname lookup, identify the child
// and its exclusive first-save marker.
struct ReservedArtworkChild {
    member: DuplicateDir,
    marker: std::sync::Mutex<Option<crate::storage::OwnedPath>>,
    #[cfg(unix)]
    _marker: fs::File,
}

/// Reserve exactly one new artwork child of an already admitted parent. An occupied leaf,
/// including an empty directory, is never ours; try another generated name instead.
/// The success receipt includes the written first-save marker in our own new directory.
#[cfg(unix)]
fn reserve_artwork_child(parent: &OrderDirectory, name: &str) -> std::io::Result<Option<ReservedArtworkChild>> {
    use rustix::fs::{AtFlags, Mode, OFlags, mkdirat, openat, unlinkat};
    use std::os::unix::fs::MetadataExt as _;
    let dir = parent.pin.path.join(name);
    parent.verify()?;
    match mkdirat(&parent.pin._file, name, Mode::from_bits_truncate(0o777)) {
        Ok(()) => {}
        Err(rustix::io::Errno::EXIST) => return Ok(None),
        Err(e) => return Err(crate::storage::noted(e.into())),
    }
    let child = fs::File::from(openat(
        &parent.pin._file,
        name,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )?);
    let same = |a: &fs::Metadata, b: &fs::Metadata| a.dev() == b.dev() && a.ino() != 0 && a.ino() == b.ino();
    let verify = || -> std::io::Result<()> {
        parent.verify()?;
        let real = fs::symlink_metadata(&dir)?;
        if !real.is_dir() || !same(&real, &child.metadata()?) {
            return Err(duplicate_error("new Gallery folder changed during reservation")); // i18n: literal — internal custody diagnostic; Mini shows localized operation failure
        }
        parent.verify()
    };
    verify()?;
    let marker = fs::File::from(
        openat(
            &child,
            UNSAVED,
            OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::from_bits_truncate(0o666),
        )
        .map_err(|e| crate::storage::noted(e.into()))?,
    );
    let marker_path = dir.join(UNSAVED);
    let verify_marker = || -> std::io::Result<()> {
        verify()?;
        let real = fs::symlink_metadata(&marker_path)?;
        if !real.is_file() || !same(&real, &marker.metadata()?) {
            return Err(duplicate_error("new Gallery reservation marker changed")); // i18n: literal — internal custody diagnostic; Mini shows localized operation failure
        }
        Ok(())
    };
    let result = crate::storage::write_opened(&marker_path, &marker, std::process::id().to_string().as_bytes())
        .and_then(|_| verify_marker());
    if let Err(e) = result {
        // Clean ONLY the exact incomplete marker and empty directory we opened.
        // A substituted or unexpectedly nonempty directory is left for inspection.
        if verify_marker().is_ok() && unlinkat(&child, UNSAVED, AtFlags::empty()).is_ok() && verify().is_ok() {
            let _ = unlinkat(&parent.pin._file, name, AtFlags::REMOVEDIR);
        }
        return Err(e);
    }
    let owner = crate::storage::OwnedPath::from_open_file(&marker_path, &marker)?;
    verify_marker()?;
    owner.verify()?;
    let meta = child.metadata()?;
    let member = DuplicateDir { path: dir, key: (meta.dev(), meta.ino()), _file: child };
    Ok(Some(ReservedArtworkChild { member, marker: std::sync::Mutex::new(Some(owner)), _marker: marker }))
}

#[cfg(windows)]
fn reserve_artwork_child(parent: &OrderDirectory, name: &str) -> std::io::Result<Option<ReservedArtworkChild>> {
    use std::io::Write as _;
    let dir = parent.pin.path.join(name);
    parent.verify()?;
    match fs::create_dir(&dir) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => return Ok(None),
        Err(e) => return Err(crate::storage::noted(e)),
    }
    let child = OrderDirectory::capture(&dir)?;
    parent.verify()?;
    child.verify()?;
    let path = dir.join(UNSAVED);
    let mut marker = crate::storage::create_new(&path)?;
    let result = marker
        .write_all(std::process::id().to_string().as_bytes())
        .and_then(|_| marker.sync_new(&path))
        .and_then(|_| parent.verify())
        .and_then(|_| child.verify())
        .and_then(|_| marker.owned_path(&path)?.verify());
    if let Err(e) = result {
        let owned = marker.owned_path(&path);
        drop(marker);
        if parent.verify().is_ok() && child.verify().is_ok() && owned.is_ok_and(|m| m.remove().is_ok()) {
            // The pinned directory must be released before removing its empty name.
            let OrderDirectory { pin, _no_delete } = child;
            drop(_no_delete);
            if parent.verify().is_ok() && pin.verify().is_ok() {
                let _ = fs::remove_dir(&dir);
            }
        }
        return Err(e);
    }
    let owner = marker.owned_path(&path)?;
    parent.verify()?;
    child.verify()?;
    owner.verify()?;
    let OrderDirectory { pin: member, _no_delete } = child;
    drop(_no_delete);
    Ok(Some(ReservedArtworkChild { member, marker: std::sync::Mutex::new(Some(owner)) }))
}

#[cfg(not(any(unix, windows)))]
fn reserve_artwork_child(_: &OrderDirectory, _: &str) -> std::io::Result<Option<ReservedArtworkChild>> {
    Err(duplicate_error("exclusive Gallery reservation is unavailable")) // i18n: literal — internal custody diagnostic; Mini shows localized operation failure
}

/// The exact Gallery container chosen before a mobile operation starts decoding.
/// Holding this receipt does not prevent the user from changing the visible
/// route. The native owner must be reverified at the actual reservation.
#[derive(uniffi::Object)]
pub struct GalleryCreationDestination {
    root: DuplicateDir,
    stack: Option<DuplicateDir>,
}

impl ArtworkStore {
    fn capture_creation_destination(&self, folder: Option<String>) -> std::io::Result<GalleryCreationDestination> {
        let _keeping = keeping();
        if !self.maintain_lists {
            return Err(duplicate_error("read-only Gallery cannot reserve artwork")); // i18n: literal — internal custody diagnostic; Mini shows localized operation failure
        }
        let root = DuplicateDir::capture(&self.root)?;
        let stack = match folder {
            None => None,
            Some(folder) => {
                let path = Path::new(&folder);
                if path == self.root || !self.owns_listing(path) || !listing_stack_named(path) {
                    return Err(duplicate_error("original Gallery stack is unavailable")); // i18n: literal — internal custody diagnostic; Mini shows localized operation failure
                }
                Some(DuplicateDir::capture(path)?)
            }
        };
        root.verify()?;
        if let Some(stack) = &stack {
            stack.verify()?;
        }
        Ok(GalleryCreationDestination { root, stack })
    }

    fn reserve_creation_destination(
        &self,
        destination: &GalleryCreationDestination,
        next_name: impl FnMut() -> String,
    ) -> std::io::Result<PathBuf> {
        self.reserve_creation_child(destination, next_name).map(|child| child.member.path)
    }

    fn reserve_creation_child(
        &self,
        destination: &GalleryCreationDestination,
        mut next_name: impl FnMut() -> String,
    ) -> std::io::Result<ReservedArtworkChild> {
        let _keeping = keeping();
        if !self.maintain_lists || destination.root.path != self.root {
            return Err(duplicate_error("foreign Gallery creation destination")); // i18n: literal — internal custody diagnostic; Mini shows localized operation failure
        }
        let root = OrderDirectory::capture(&self.root)?;
        if !destination.root.same_owner(&root.pin) {
            return Err(duplicate_error("original Gallery root changed")); // i18n: literal — internal custody diagnostic; Mini shows localized operation failure
        }
        let stack = match &destination.stack {
            None => None,
            Some(captured) => {
                let stack = OrderDirectory::capture(&captured.path)?;
                if !captured.same_owner(&stack.pin)
                    || !self.owns_listing(&captured.path)
                    || !listing_stack_named(&captured.path)
                {
                    return Err(duplicate_error("original Gallery stack changed")); // i18n: literal — internal custody diagnostic; Mini shows localized operation failure
                }
                Some(stack)
            }
        };
        let parent = stack.as_ref().unwrap_or(&root);
        for _ in 0..32 {
            let name = next_name();
            if !is_fresh_name(&name) {
                return Err(duplicate_error("invalid fresh Gallery name")); // i18n: literal — internal custody diagnostic; Mini shows localized operation failure
            }
            root.verify()?;
            parent.verify()?;
            if stack.is_some() && (!self.owns_listing(&parent.pin.path) || !listing_stack_named(&parent.pin.path)) {
                return Err(duplicate_error("original Gallery stack changed")); // i18n: literal — internal custody diagnostic; Mini shows localized operation failure
            }
            if let Some(child) = reserve_artwork_child(parent, &name)? {
                root.verify()?;
                parent.verify()?;
                child.member.verify()?;
                return Ok(child);
            }
        }
        Err(duplicate_error("too many occupied Gallery reservation names")) // i18n: literal — internal custody diagnostic; Mini shows localized operation failure
    }
}

/// Exact reservation for a mobile import, including the actual created
/// child and marker. Native decoders still accept paths; this receipt
/// admits each use and never grants recursive cleanup of unknown bytes.
#[derive(uniffi::Object)]
pub struct GalleryArtworkReservation {
    destination: Arc<GalleryCreationDestination>,
    child: ReservedArtworkChild,
    work: std::sync::Mutex<()>,
    used: std::sync::atomic::AtomicBool,
    // The first actual committed manifest remains the only publication
    // authority, even if the caller releases its own copy of the receipt.
    publication: std::sync::OnceLock<Arc<GalleryMobileOpen>>,
}

impl GalleryArtworkReservation {
    fn parent(&self) -> &DuplicateDir {
        self.destination.stack.as_ref().unwrap_or(&self.destination.root)
    }

    fn verify_directory(&self, store: &ArtworkStore) -> std::io::Result<()> {
        let root = &self.destination.root;
        let parent = self.parent();
        if !store.maintain_lists
            || root.path != store.root
            || self.child.member.path.parent() != Some(parent.path.as_path())
        {
            return Err(duplicate_error("foreign Gallery import reservation")); // i18n: literal — internal custody diagnostic
        }
        root.verify()?;
        parent.verify()?;
        if !store.owns_listing(&parent.path) || (self.destination.stack.is_some() && !listing_stack_named(&parent.path))
        {
            return Err(duplicate_error("Gallery import container changed")); // i18n: literal — internal custody diagnostic
        }
        self.child.member.verify()?;
        parent.verify()?;
        root.verify()
    }

    fn current_marker(&self, store: &ArtworkStore) -> std::io::Result<()> {
        if self.used.load(std::sync::atomic::Ordering::Acquire) {
            return Err(duplicate_error("Gallery import reservation retired")); // i18n: literal — internal custody diagnostic
        }
        self.verify_directory(store)?;
        let marker = self.child.marker.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        marker.as_ref().ok_or_else(|| duplicate_error("Gallery import reservation marker retired"))?.verify()?; // i18n: literal — internal custody diagnostic
        self.verify_directory(store)
    }

    fn marker_only(&self) -> std::io::Result<()> {
        let mut entries = fs::read_dir(&self.child.member.path)?;
        match (entries.next(), entries.next()) {
            (Some(Ok(entry)), None) if entry.file_name() == UNSAVED && entry.file_type()?.is_file() => Ok(()),
            _ => Err(duplicate_error("failed import retains partial or unknown contents")), // i18n: literal — internal custody diagnostic
        }
    }

    fn current(&self, store: &ArtworkStore) -> std::io::Result<()> {
        self.current_marker(store)?;
        self.marker_only()?;
        self.current_marker(store)
    }

    // The reviewed archive reader already wrote its document last. Publish
    // that exact child by removing only the marker it really reserved.
    fn publish_archive(&self, store: &ArtworkStore) -> std::io::Result<()> {
        self.current_marker(store)?;
        let child = &self.child.member;
        let mut marker = self.child.marker.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        self.verify_directory(store)?;
        let owned = marker.take().ok_or_else(|| duplicate_error("Gallery import reservation marker retired"))?; // i18n: literal — internal custody diagnostic
        #[cfg(unix)]
        owned.remove_relative(&child._file, std::ffi::OsStr::new(UNSAVED))?;
        #[cfg(windows)]
        owned.remove()?;
        #[cfg(not(any(unix, windows)))]
        return Err(duplicate_error("Gallery reservation publication unavailable")); // i18n: literal — internal custody diagnostic
        #[cfg(any(unix, windows))]
        {
            self.used.store(true, std::sync::atomic::Ordering::Release);
            self.verify_directory(store)
        }
    }

    // A failed decoder may have written a known prefix, or a different
    // writer may have added bytes. Neither is authority to erase it.
    fn discard_empty(&self, store: &ArtworkStore) -> std::io::Result<()> {
        if self.used.swap(true, std::sync::atomic::Ordering::AcqRel) {
            return Err(duplicate_error("Gallery import reservation already retired")); // i18n: literal — internal custody diagnostic
        }
        self.verify_directory(store)?;
        let child = &self.child.member;
        let mut marker = self.child.marker.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let owned = marker.as_ref().ok_or_else(|| duplicate_error("Gallery import reservation marker retired"))?; // i18n: literal — internal custody diagnostic
        owned.verify()?;
        self.marker_only()?;
        self.verify_directory(store)?;
        owned.verify()?;
        #[cfg(unix)]
        {
            use rustix::fs::{AtFlags, unlinkat};
            let parent = self.parent();
            let leaf = child.path.file_name().ok_or_else(|| duplicate_error("missing reserved child name"))?; // i18n: literal — internal custody diagnostic
            let owned = marker.take().ok_or_else(|| duplicate_error("Gallery import reservation marker retired"))?; // i18n: literal — internal custody diagnostic
            owned.remove_relative(&child._file, std::ffi::OsStr::new(UNSAVED))?;
            let removed = self
                .verify_directory(store)
                .and_then(|_| unlinkat(&parent._file, leaf, AtFlags::REMOVEDIR).map_err(std::io::Error::from));
            if let Err(e) = removed {
                // A later entry refused the nonrecursive removal. Restore only
                // our absent marker in the same retained directory, never
                // overwrite one supplied by another writer or a replacement.
                if self.verify_directory(store).is_ok() {
                    use rustix::fs::{Mode, OFlags, openat};
                    if let Ok(file) = openat(
                        &child._file,
                        UNSAVED,
                        OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                        Mode::from_bits_truncate(0o666),
                    ) {
                        let _ = crate::storage::write_opened(
                            &child.path.join(UNSAVED),
                            &fs::File::from(file),
                            std::process::id().to_string().as_bytes(),
                        );
                    }
                }
                return Err(e);
            }
            Ok(())
        }
        #[cfg(windows)]
        {
            // The held identity is checked immediately before every operation;
            // removal is nonrecursive and refuses all unknown contents.
            let owned = marker.take().ok_or_else(|| duplicate_error("Gallery import reservation marker retired"))?; // i18n: literal — internal custody diagnostic
            owned.remove()?;
            let removed = self.verify_directory(store).and_then(|_| fs::remove_dir(&child.path));
            if let Err(e) = removed {
                if self.verify_directory(store).is_ok() {
                    let _ = crate::storage::write_new_export_bytes(
                        &child.path.join(UNSAVED),
                        std::process::id().to_string().as_bytes(),
                    );
                }
                return Err(e);
            }
            Ok(())
        }
        #[cfg(not(any(unix, windows)))]
        Err(duplicate_error("Gallery reservation cleanup unavailable")) // i18n: literal — internal custody diagnostic
    }
}

// A move is a distinct admission from an order-file update. In particular, replacing an
// empty directory on Unix is a successful ordinary rename, not a collision error. That
// directory may be another accepted artwork's new-folder reservation before its marker is
// written. Keep the exact source parent and validated member, and publish only to an absent
// destination leaf with the native exclusive operation.
struct GalleryMoveSource {
    parent: OrderDirectory,
    member: DuplicateDir,
    stack: bool,
}

impl GalleryMoveSource {
    fn capture(store: &ArtworkStore, path: &Path) -> std::io::Result<Self> {
        use std::path::Component::Normal;
        let parent = path.parent().ok_or_else(|| duplicate_error("gallery move source has no container"))?;
        let leaf = path.strip_prefix(parent).ok();
        if !store.owns_listing(parent)
            || is_deleted(path)
            || !leaf.is_some_and(|p| {
                let mut c = p.components();
                matches!((c.next(), c.next()), (Some(Normal(_)), None))
            })
        {
            return Err(duplicate_error("gallery move source is not a local direct member"));
        }
        let parent = OrderDirectory::capture(parent)?;
        let member = DuplicateDir::capture(path)?;
        let stack = match listing_controls(path) {
            Some((true, false)) if read_artwork(path).is_some() => false,
            Some((false, true)) if parent.pin.path == store.root && listing_stack_named(path) => true,
            _ => return Err(duplicate_error("gallery move source is not a published artwork or top-level stack")),
        };
        let captured = Self { parent, member, stack };
        captured.verify()?;
        Ok(captured)
    }

    fn verify(&self) -> std::io::Result<()> {
        self.parent.verify()?;
        self.member.verify()?;
        if listing_controls(&self.member.path) != Some((!self.stack, self.stack)) || being_made(&self.member.path) {
            return Err(duplicate_error("gallery move source changed kind or is being made"));
        }
        self.parent.verify()
    }

    fn move_into(&self, destination: &OrderAdmission) -> std::io::Result<()> {
        self.verify()?;
        destination.verify()?;
        let into = destination.dir();
        if self.stack && into.pin.path != destination.root.pin.path {
            return Err(duplicate_error("gallery stacks cannot be nested"));
        }
        if self.parent.pin.path == into.pin.path {
            return Ok(()); // ordering within this very directory does not rename it
        }
        let leaf = self.member.path.file_name().ok_or_else(|| duplicate_error("gallery move source has no name"))?;
        exclusive_gallery_move(&self.parent, leaf, into)
    }
}

// A between-row drag is relative to actual visible Gallery neighbors,
// not the numeric index of a filtered projection. Keep source, destination
// and anchors pinned so a refreshed/reused pathname cannot substitute them.
pub struct GalleryDragSource {
    root: DuplicateDir,
    parent: DuplicateDir,
    member: DuplicateDir,
    stack: bool,
}

impl GalleryDragSource {
    /// Native host may verify the exact held card before navigating into it.
    pub fn still_current(&self, store: &ArtworkStore) -> bool {
        self.current(store).is_some()
    }

    fn current(&self, store: &ArtworkStore) -> Option<GalleryMoveSource> {
        if self.root.path != store.root || self.root.verify().is_err() {
            return None;
        }
        let source = GalleryMoveSource::capture(store, &self.member.path).ok()?;
        (self.parent.same_owner(&source.parent.pin)
            && self.member.same_owner(&source.member)
            && self.stack == source.stack)
            .then_some(source)
    }
}

/// A captured mobile drag card. A destination stack is intentionally a
/// named container, not consent to move all of its children. Unlike a
/// multi-selection, an unreadable child need not prevent inserting beside a
/// valid visible anchor or dropping an artwork onto that container.
#[derive(uniffi::Object)]
pub struct GalleryMobileDragRow {
    source: GalleryDragSource,
    artwork: Option<GalleryArtworkReceipt>,
    stack_name: Option<String>,
}

impl GalleryMobileDragRow {
    fn path(&self) -> &Path {
        &self.source.member.path
    }

    fn current(&self, store: &ArtworkStore) -> bool {
        if !store.maintain_lists || !self.source.still_current(store) {
            return false;
        }
        if let Some(artwork) = &self.artwork {
            return artwork.still_current(store);
        }
        self.stack_name.as_ref().is_some_and(|name| {
            fs::read(self.path().join(STACK_FILE))
                .ok()
                .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
                .is_some_and(|json| json.get("name").and_then(serde_json::Value::as_str) == Some(name.as_str()))
        })
    }
}

struct GalleryGapNeighbor {
    member: DuplicateDir,
    stack: bool,
}

impl GalleryGapNeighbor {
    fn index(&self, store: &ArtworkStore, into: &OrderDirectory, order: &[&str]) -> Option<usize> {
        let current = GalleryMoveSource::capture(store, &self.member.path).ok()?;
        if self.stack != current.stack
            || !self.member.same_owner(&current.member)
            || !into.pin.same_owner(&current.parent.pin)
        {
            return None;
        }
        let name = name_of(&self.member.path);
        order.iter().position(|n| *n == name)
    }
}

/// The two adjacent visible directions at a pointer's insertion gap.
/// Physical unreadable rows may legitimately lie between these owners.
pub struct GalleryDropGap {
    root: DuplicateDir,
    into: DuplicateDir,
    before: Option<GalleryGapNeighbor>,
    after: Option<GalleryGapNeighbor>,
}

impl ArtworkStore {
    fn capture_drawn_move(&self, entry: &GalleryEntry) -> Option<GalleryMoveSource> {
        let path = Path::new(entry.dir());
        let source = GalleryMoveSource::capture(self, path).ok()?;
        let shown = match entry {
            GalleryEntry::Artwork { artwork } => {
                !source.stack && self.published_artwork_at(&artwork.dir).as_ref() == Some(artwork)
            }
            GalleryEntry::Stack { name, .. } => {
                source.stack
                    && fs::read(path.join(STACK_FILE))
                        .ok()
                        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
                        .is_some_and(|json| json.get("name").and_then(serde_json::Value::as_str) == Some(name.as_str()))
            }
        };
        (shown && source.verify().is_ok()).then_some(source)
    }

    pub fn capture_gallery_drag(&self, entry: &GalleryEntry) -> Option<GalleryDragSource> {
        let _keeping = keeping();
        let source = self.capture_drawn_move(entry)?;
        let root = DuplicateDir::capture(&self.root).ok()?;
        source.verify().ok()?;
        root.verify().ok()?;
        Some(GalleryDragSource { root, parent: source.parent.pin, member: source.member, stack: source.stack })
    }

    /// Only the actual neighboring visible entries, excluding the dragged
    /// row itself. A gap with no visible anchor is not a physical index.
    pub fn capture_gallery_drop_gap(
        &self,
        into: &str,
        before: Option<&GalleryEntry>,
        after: Option<&GalleryEntry>,
    ) -> Option<GalleryDropGap> {
        let _keeping = keeping();
        let path = Path::new(into);
        if !self.owns_listing(path) || (before.is_none() && after.is_none()) {
            return None;
        }
        let root = DuplicateDir::capture(&self.root).ok()?;
        let into = DuplicateDir::capture(path).ok()?;
        let neighbor = |entry: &GalleryEntry| {
            let source = self.capture_drawn_move(entry)?;
            into.same_owner(&source.parent.pin)
                .then_some(GalleryGapNeighbor { member: source.member, stack: source.stack })
        };
        let before = match before {
            Some(entry) => Some(neighbor(entry)?),
            None => None,
        };
        let after = match after {
            Some(entry) => Some(neighbor(entry)?),
            None => None,
        };
        if before.as_ref().zip(after.as_ref()).is_some_and(|(a, b)| a.member.path == b.member.path) {
            return None;
        }
        root.verify().ok()?;
        into.verify().ok()?;
        Some(GalleryDropGap { root, into, before, after })
    }

    /// Reorder/transfer a held row using its reviewed visible gap. None is
    /// only the existing deliberate Way Back action (front of the root).
    /// False means the admission/move refused; a completed physical move
    /// remains a move even if subsequent order publication cannot finish.
    pub fn move_gallery_drag(&self, receipt: &GalleryDragSource, gap: Option<&GalleryDropGap>) -> bool {
        self.move_gallery_drag_checked(receipt, gap, || true)
    }

    /// A gap inside a stack deliberately opened by dwelling on its card
    /// must still belong to that actual originally aimed native stack.
    pub fn move_gallery_drag_into_reviewed(
        &self,
        receipt: &GalleryDragSource,
        gap: &GalleryDropGap,
        target: &GalleryDragSource,
        reviewed: impl Fn() -> bool,
    ) -> bool {
        let _keeping = keeping();
        if !target.stack || !target.member.same_owner(&gap.into) || !target.root.same_owner(&receipt.root) {
            return false;
        }
        self.move_gallery_drag_checked(receipt, Some(gap), || target.still_current(self) && reviewed())
    }

    /// The desktop held-row owner also retains the exact displayed saved
    /// markers. Recheck that admission around the real native order plan.
    pub fn move_gallery_drag_checked(
        &self,
        receipt: &GalleryDragSource,
        gap: Option<&GalleryDropGap>,
        reviewed: impl Fn() -> bool,
    ) -> bool {
        let _keeping = keeping();
        if !reviewed() {
            return false;
        }
        let Some(source) = receipt.current(self) else { return false };
        let into = gap.map_or(self.root.as_path(), |gap| gap.into.path.as_path());
        if source.stack && into != self.root {
            return false;
        }
        let Some(snapshot) = self.order(into) else { return false };
        if !receipt.root.same_owner(&snapshot.admission.root.pin) {
            return false;
        }
        let same_parent = source.parent.pin.same_owner(&snapshot.admission.dir().pin);
        let name = name_of(&source.member.path);
        if !same_parent && snapshot.names.contains(&name) {
            return false;
        }
        let rest: Vec<&str> = snapshot.names.iter().map(String::as_str).filter(|n| *n != name).collect();
        let position = if let Some(gap) = gap {
            if !gap.root.same_owner(&snapshot.admission.root.pin) || !gap.into.same_owner(&snapshot.admission.dir().pin)
            {
                return false;
            }
            let left = match &gap.before {
                Some(anchor) => match anchor.index(self, snapshot.admission.dir(), &rest) {
                    Some(i) => Some(i),
                    None => return false,
                },
                None => None,
            };
            let right = match &gap.after {
                Some(anchor) => match anchor.index(self, snapshot.admission.dir(), &rest) {
                    Some(i) => Some(i),
                    None => return false,
                },
                None => None,
            };
            if left.zip(right).is_some_and(|(l, r)| l >= r) {
                return false;
            }
            // Preserve hidden/intervening entries in their admitted order.
            // Prefer immediately before the surviving right anchor; at the
            // visible end, just after the surviving left anchor.
            if let Some(right) = right {
                right
            } else if let Some(left) = left {
                left + 1
            } else {
                return false;
            }
        } else {
            0
        };
        let Ok(position) = i64::try_from(position) else { return false };
        if snapshot.admission.still_matches(&snapshot.names, None).is_err() || source.verify().is_err() || !reviewed() {
            return false;
        }
        let desired = moved(&snapshot.names, &name, position);
        if same_parent && desired == snapshot.names {
            return true;
        }
        if let Err(e) = source.move_into(&snapshot.admission) {
            log::warn!("reviewed gallery drag refused: {e}");
            return false;
        }
        let committed = snapshot.commit(&desired, None);
        committed || !same_parent
    }

    /// Native onto-card drop retains both original drawn card owners.
    /// Never send a target pathname through the unreviewed mobile move.
    /// The host holds the original saved-marker review and mover leases.
    pub fn put_onto_from_drag(
        &self,
        receipt: &GalleryDragSource,
        onto: &GalleryDragSource,
        all: impl Fn() -> bool,
        member: impl Fn(&Path) -> bool,
    ) -> bool {
        let _keeping = keeping();
        if !all() || !receipt.root.same_owner(&onto.root) {
            return false;
        }
        let Some(source) = receipt.current(self) else { return false };
        let Some(target) = onto.current(self) else { return false };
        if source.stack
            || source.parent.pin.path != self.root
            || target.parent.pin.path != self.root
            || source.member.path == target.member.path
            || !all()
        {
            return false;
        }
        let source_path = source.member.path.clone();
        let target_path = target.member.path.clone();
        if !target.stack {
            // Existing two-artwork stack semantics and order, with the
            // original reviewed markers checked before stack creation and
            // each physical move through the actual native plan.
            let no_old_stack = |_: &Path| true;
            let review = StackSourceReview { all: &all, member: &member, target: &no_old_stack };
            let made =
                self.make_stack_checked(&[source_path.clone(), target_path.clone()], Some(&target_path), Some(&review));
            if made.as_os_str().is_empty() {
                return false;
            }
            // A named but empty/partial newly created stack is not a
            // successful onto drop. Retain actual physical moves as ever.
            return source.member.verify_at(&made.join(name_of(&source_path))).is_ok()
                && target.member.verify_at(&made.join(name_of(&target_path))).is_ok();
        }
        let Some(snapshot) = self.order(&target_path) else { return false };
        if !target.member.same_owner(&snapshot.admission.dir().pin)
            || !receipt.root.same_owner(&snapshot.admission.root.pin)
            || snapshot.admission.still_matches(&snapshot.names, None).is_err()
            || source.verify().is_err()
            || target.verify().is_err()
            || !all()
        {
            return false;
        }
        if let Err(e) = source.move_into(&snapshot.admission) {
            log::warn!("reviewed onto-card move refused: {e}");
            return false;
        }
        snapshot.commit(&moved(&snapshot.names, &name_of(&source_path), 0), None);
        true // actual physical move, even if subsequent ordering failed
    }
}

fn exclusive_gallery_move(from: &OrderDirectory, leaf: &std::ffi::OsStr, into: &OrderDirectory) -> std::io::Result<()> {
    exclusive_gallery_rename(from, leaf, into, leaf)
}

/// Previous-version keeper uses the same real sibling-directory identity
/// and exclusive native rename as Gallery moves. An existing old version
/// eligible for intentional retirement also has an exact inventory so an
/// unexpected change does not become cleanup authority.
pub(crate) struct PreviousVersionArea {
    directory: DuplicateDir,
    contents: Option<DuplicateInventory>,
}

impl PreviousVersionArea {
    pub(crate) fn capture(path: &Path, retiring: bool) -> std::io::Result<Self> {
        let directory = DuplicateDir::capture(path)?;
        let contents = if retiring { Some(duplicate_inventory(path, true, false)?) } else { None };
        directory.verify()?;
        Ok(Self { directory, contents })
    }

    pub(crate) fn move_exclusive(&self, from: &Path, to: &Path) -> std::io::Result<()> {
        let parent_path = from.parent().ok_or_else(|| duplicate_error("previous-version stage lost its parent"))?; // i18n: literal — internal recovery diagnostic
        if to.parent() != Some(parent_path) || from == to {
            return Err(duplicate_error("previous-version stage lost its sibling destination")); // i18n: literal — internal recovery diagnostic
        }
        let from_leaf = from.file_name().ok_or_else(|| duplicate_error("unnamed previous-version stage"))?; // i18n: literal — internal recovery diagnostic
        let to_leaf = to.file_name().ok_or_else(|| duplicate_error("unnamed previous-version destination"))?; // i18n: literal — internal recovery diagnostic
        let parent = OrderDirectory::capture(parent_path)?;
        self.directory.verify_at(from)?;
        exclusive_gallery_rename(&parent, from_leaf, &parent, to_leaf)?;
        self.directory.verify_at(to)?;
        parent.verify()
    }

    /// For an old published version, verify every admitted member before
    /// retiring it. For our fresh incomplete writer area, retain the legacy
    /// subtree cleanup only while its exact original directory is still named.
    pub(crate) fn discard(self, at: &Path) -> std::io::Result<()> {
        self.directory.verify_at(at)?;
        if let Some(expected) = &self.contents
            && duplicate_inventory(at, true, false)?.as_slice() != expected.as_slice()
        {
            return Err(duplicate_error("retired previous-version contents changed")); // i18n: literal — internal recovery diagnostic
        }
        self.directory.verify_at(at)?;
        fs::remove_dir_all(at)
    }
}

#[cfg(any(target_os = "linux", target_os = "android", target_os = "macos", target_os = "ios"))]
fn exclusive_gallery_rename(
    from: &OrderDirectory,
    leaf: &std::ffi::OsStr,
    into: &OrderDirectory,
    new_leaf: &std::ffi::OsStr,
) -> std::io::Result<()> {
    use rustix::fs::{RenameFlags, renameat_with};
    from.verify()?;
    into.verify()?;
    // Pinned rustix 1.1.5 maps NOREPLACE to RENAME_NOREPLACE on Linux/Android
    // and RENAME_EXCL on Apple. Directory hard-links are not a fallback.
    // If the primitive/filesystem refuses, the artwork remains in its old place.
    renameat_with(&from.pin._file, leaf, &into.pin._file, new_leaf, RenameFlags::NOREPLACE)?;
    Ok(())
}

#[cfg(windows)]
#[allow(unsafe_code)]
fn exclusive_gallery_rename(
    from: &OrderDirectory,
    leaf: &std::ffi::OsStr,
    into: &OrderDirectory,
    new_leaf: &std::ffi::OsStr,
) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt as _;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn MoveFileExW(existing: *const u16, new: *const u16, flags: u32) -> i32;
    }
    // OrderDirectory already holds both real parent directories without delete sharing.
    // Resolve only the parents, not the destination leaf (which must not exist).
    let wide = |parent: &Path, name: &std::ffi::OsStr| -> std::io::Result<Vec<u16>> {
        let mut path: Vec<u16> = fs::canonicalize(parent)?.join(name).as_os_str().encode_wide().collect();
        if path.contains(&0) {
            return Err(duplicate_error("invalid gallery move path"));
        }
        path.push(0);
        Ok(path)
    };
    from.verify()?;
    into.verify()?;
    let source = wide(&from.pin.path, leaf)?;
    let destination = wide(&into.pin.path, new_leaf)?;
    from.verify()?;
    into.verify()?;
    // SAFETY: terminated buffers live for the synchronous call. Flags 0 prohibit
    // replacement, cross-volume copy, and delayed moves. Failure keeps the source.
    if unsafe { MoveFileExW(source.as_ptr(), destination.as_ptr(), 0) } == 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(not(any(target_os = "linux", target_os = "android", target_os = "macos", target_os = "ios", windows)))]
fn exclusive_gallery_rename(
    _: &OrderDirectory,
    _: &std::ffi::OsStr,
    _: &OrderDirectory,
    _: &std::ffi::OsStr,
) -> std::io::Result<()> {
    Err(duplicate_error("exclusive gallery moves are unavailable on this platform"))
}

/// One saved companion selected by first-save recovery. Existing names are
/// not authority to overwrite a published prefix left by an earlier run.
struct FirstSaveMemberFile {
    parent: OrderDirectory,
    source: PathBuf,
    target: PathBuf,
    input: fs::File,
    owner: crate::storage::OwnedPath,
}

fn first_save_leaf(path: &Path) -> std::io::Result<&str> {
    path.file_name().and_then(|n| n.to_str()).ok_or_else(|| duplicate_error("unnamed first-save member")) // i18n: literal — internal recovery diagnostic
}

fn first_save_regular(parent: &OrderDirectory, path: &Path) -> std::io::Result<fs::File> {
    let file = parent.regular(first_save_leaf(path)?)?;
    if DuplicateStamp::from(file.metadata()?)?.directory {
        return Err(duplicate_error("first-save member is not a regular file")); // i18n: literal — internal recovery diagnostic
    }
    parent.verify()?;
    Ok(file)
}

/// A bounded byte comparison, not a time/size heuristic or decoded-pixel
/// equivalence. A retry may leave the exact selected member at its final name.
fn same_first_save_bytes(a: &mut fs::File, b: &mut fs::File) -> std::io::Result<bool> {
    use std::io::{Read, Seek};
    let mut remaining = a.metadata()?.len();
    if remaining != b.metadata()?.len() {
        return Ok(false);
    }
    a.rewind()?;
    b.rewind()?;
    let window = remaining.min(64 * 1024) as usize;
    let mut left = vec![0; window];
    let mut right = vec![0; window];
    while remaining != 0 {
        let n = remaining.min(left.len() as u64) as usize;
        // Only the final block can be shorter than the current buffers.
        left.truncate(n);
        right.truncate(n);
        a.read_exact(&mut left)?;
        b.read_exact(&mut right)?;
        if left != right {
            return Ok(false);
        }
        remaining -= n as u64;
    }
    Ok(a.read(&mut [0])? == 0 && b.read(&mut [0])? == 0)
}

fn same_first_save_file(a: &fs::File, b: &fs::File) -> std::io::Result<bool> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt as _;
        let (a, b) = (a.metadata()?, b.metadata()?);
        Ok((a.dev(), a.ino()) == (b.dev(), b.ino()))
    }
    #[cfg(windows)]
    {
        Ok(same_file::Handle::from_file(a.try_clone()?)? == same_file::Handle::from_file(b.try_clone()?)?)
    }
    #[cfg(not(any(unix, windows)))]
    Err(duplicate_error("first-save file identity unavailable")) // i18n: literal — internal recovery diagnostic
}

/// Return false only for an unavailable supported exclusive-rename
/// primitive/flag. The file-only fallback uses a separate copied inode and
/// an exclusive link, never a check followed by ordinary replacing rename.
fn first_save_rename(parent: &OrderDirectory, from: &str, to: &str) -> std::io::Result<bool> {
    match exclusive_gallery_rename(parent, std::ffi::OsStr::new(from), parent, std::ffi::OsStr::new(to)) {
        Ok(()) => Ok(true),
        Err(e)
            if e.kind() == std::io::ErrorKind::Unsupported
                || (cfg!(any(target_os = "linux", target_os = "android"))
                    && e.kind() == std::io::ErrorKind::InvalidInput)
                || (cfg!(windows) && matches!(e.raw_os_error(), Some(50 | 120))) =>
        {
            Ok(false)
        }
        Err(e) => Err(e),
    }
}

fn reserve_first_save_copy(parent: &OrderDirectory, leaf: &str) -> std::io::Result<crate::storage::File> {
    parent.verify()?;
    #[cfg(unix)]
    {
        use rustix::fs::{Mode, OFlags, openat};
        let opened = fs::File::from(
            openat(
                &parent.pin._file,
                leaf,
                OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                Mode::from_bits_truncate(0o666),
            )
            .map_err(|e| crate::storage::noted(e.into()))?,
        );
        Ok(crate::storage::File::from_exclusive_open(opened, &parent.pin.path.join(leaf)))
    }
    #[cfg(windows)]
    {
        crate::storage::create_new(&parent.pin.path.join(leaf))
    }
    #[cfg(not(any(unix, windows)))]
    Err(duplicate_error("exclusive first-save copy unavailable")) // i18n: literal — internal recovery diagnostic
}

fn remove_first_save_owned(
    parent: &OrderDirectory,
    leaf: &str,
    file: crate::storage::OwnedPath,
) -> std::io::Result<()> {
    parent.verify()?;
    #[cfg(unix)]
    let result = file.remove_relative(&parent.pin._file, std::ffi::OsStr::new(leaf));
    #[cfg(not(unix))]
    let result = {
        let _ = leaf;
        file.remove()
    };
    result
}

/// Preserve an unreadable layer's actual bytes, independently of earlier
/// recovery copies at the same layer ID. Reuse the native pinned directory,
/// exclusive file reservation and exact cleanup primitives used by first-save
/// recovery. Prefer a separate complete copy so a failed later save still
/// has the original in place; a full disk or unreadable source may require
/// an exclusive move instead (also preserves an actual damaged directory).
pub(crate) fn preserve_unreadable_member(from: &Path, base: &Path) -> std::io::Result<()> {
    use std::io::{ErrorKind, Read as _, Seek as _};
    let changed = || duplicate_error("unreadable layer recovery source changed"); // i18n: literal — internal recovery diagnostic
    let original = match fs::symlink_metadata(from) {
        Ok(meta) => DuplicateStamp::from(meta)?,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    let source_parent = OrderDirectory::capture(from.parent().ok_or_else(changed)?)?;
    let destination_parent = OrderDirectory::capture(base.parent().ok_or_else(changed)?)?;
    let source_leaf = first_save_leaf(from)?;
    let base_leaf = first_save_leaf(base)?;
    let stem = base.file_stem().and_then(|s| s.to_str()).ok_or_else(changed)?;
    let extension = base.extension().and_then(|s| s.to_str()).ok_or_else(changed)?;
    if from == base {
        return Err(changed());
    }
    #[cfg(windows)]
    let identity = same_file::Handle::from_path(from)?;
    let mut input = if original.directory { None } else { source_parent.regular(source_leaf).ok() };
    let source = match &input {
        Some(file) => {
            if DuplicateStamp::from(file.metadata()?)? != original {
                return Err(changed());
            }
            Some(crate::storage::OwnedPath::from_open_file(from, file)?)
        }
        None => None,
    };
    let verify_source = || -> std::io::Result<()> {
        source_parent.verify()?;
        destination_parent.verify()?;
        if DuplicateStamp::read(from)? != original {
            return Err(changed());
        }
        #[cfg(windows)]
        if same_file::Handle::from_path(from)? != identity {
            return Err(changed());
        }
        if let Some(source) = &source {
            source.verify()?;
        }
        Ok(())
    };
    verify_source()?;

    for n in 1..=9999 {
        let leaf = if n == 1 { base_leaf.to_owned() } else { format!("{stem}-{n}.{extension}") };
        let to = destination_parent.pin.path.join(&leaf);
        match fs::symlink_metadata(&to) {
            Ok(_) => continue, // no existing recovery file or other leaf belongs to this write
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        verify_source()?;
        if let Some(input) = &mut input {
            let writer = reserve_first_save_copy(&destination_parent, &leaf);
            let copied = match writer {
                Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
                Err(e) => Err(e),
                Ok(mut writer) => {
                    let copied = (|| -> std::io::Result<()> {
                        input.rewind()?;
                        if std::io::copy(&mut (&mut *input).take(original.size.saturating_add(1)), &mut writer)?
                            != original.size
                        {
                            return Err(changed());
                        }
                        writer.sync_new(&to)
                    })();
                    if copied.is_ok() {
                        // Verify the actual complete destination, not merely a
                        // filename or a successfully returned write. On any
                        // uncertainty retain both and refuse the replacing save.
                        let held = writer.owned_path(&to)?;
                        held.verify()?;
                        verify_source()?;
                        let mut readback = destination_parent.regular(&leaf)?;
                        if !same_first_save_bytes(input, &mut readback)? {
                            return Err(changed());
                        }
                        held.verify()?;
                        verify_source()?;
                        return Ok(());
                    }
                    let held = writer.owned_path(&to)?;
                    drop(writer);
                    remove_first_save_owned(&destination_parent, &leaf, held)?;
                    copied
                }
            };
            if let Err(e) = copied {
                log::warn!("unreadable layer could not be copied, retaining it by move: {e}");
            }
        }
        // A copy could not be made. Move rather than silently forgetting the
        // exact source, but never replace an existing destination. If there
        // is no exclusive primitive, retain the original and fail the save.
        verify_source()?;
        match exclusive_gallery_rename(
            &source_parent,
            std::ffi::OsStr::new(source_leaf),
            &destination_parent,
            std::ffi::OsStr::new(&leaf),
        ) {
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
            Ok(()) => {}
        }
        source_parent.verify()?;
        destination_parent.verify()?;
        let moved = DuplicateStamp::read(&to)?;
        if moved.directory != original.directory || moved.size != original.size || moved.modified != original.modified {
            return Err(changed());
        }
        #[cfg(unix)]
        if (moved.key.0, moved.key.1) != (original.key.0, original.key.1) {
            return Err(changed());
        }
        #[cfg(windows)]
        if same_file::Handle::from_path(&to)? != identity {
            return Err(changed());
        }
        if let Some(input) = &input {
            crate::storage::OwnedPath::from_open_file(&to, input)?.verify()?;
        }
        if !duplicate_missing(from) {
            return Err(changed());
        }
        return Ok(());
    }
    Err(std::io::Error::new(ErrorKind::AlreadyExists, "unreadable layer recovery namespace exhausted")) // i18n: literal — internal recovery diagnostic
}

#[cfg(test)]
mod unreadable_layer_custody_tests {
    use super::*;
    use crate::storage::{FullDisk, simulated};

    #[test]
    fn unreadable_member_exact_copy_and_full_disk_move_keep_distinct_recoveries() {
        let _one = simulated::ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        simulated::fresh();
        let root = std::env::temp_dir().join(format!("menrva-unreadable-custody-{}", fresh_name()));
        let layers = root.join("layers");
        fs::create_dir_all(&layers).unwrap();
        let source = layers.join("1.png");
        let base = root.join("unreadable-1.png");
        let occupied = root.join("unreadable-1-2.png");
        let second = root.join("unreadable-1-3.png");
        let third = root.join("unreadable-1-4.png");
        preserve_unreadable_member(&source, &base).unwrap();
        assert!(!base.exists());

        fs::write(&source, b"first damaged image").unwrap(); // i18n: literal — native fixture
        preserve_unreadable_member(&source, &base).unwrap();
        assert_eq!(fs::read(&source).unwrap(), b"first damaged image");
        assert_eq!(fs::read(&base).unwrap(), b"first damaged image");

        fs::write(&occupied, b"foreign recovery name").unwrap(); // i18n: literal — native fixture
        fs::write(&source, b"second damaged image").unwrap(); // i18n: literal — native fixture
        preserve_unreadable_member(&source, &base).unwrap();
        assert_eq!(fs::read(&source).unwrap(), b"second damaged image");
        assert_eq!(fs::read(&second).unwrap(), b"second damaged image");

        // No room for a third complete copy: the instrumented partial
        // reservation is cleaned exactly, then the original file moves
        // to a new absent recovery name without replacing the earlier ones.
        fs::write(&source, b"third damaged image").unwrap(); // i18n: literal — native fixture
        let full = FullDisk::at(&root, 3);
        full.say(true);
        preserve_unreadable_member(&source, &base).unwrap();
        assert!(full.refused() > 0 && !source.exists());
        assert_eq!(fs::read(&third).unwrap(), b"third damaged image");
        assert_eq!(fs::read(&base).unwrap(), b"first damaged image");
        assert_eq!(fs::read(&occupied).unwrap(), b"foreign recovery name");
        assert_eq!(fs::read(&second).unwrap(), b"second damaged image");
        drop(full);
        simulated::fresh();
        fs::remove_dir_all(root).unwrap();
    }
}

impl FirstSaveMemberFile {
    fn open(source: &Path, target: &Path) -> std::io::Result<Self> {
        let at = source.parent().ok_or_else(|| duplicate_error("first-save member has no directory"))?; // i18n: literal — internal recovery diagnostic
        if target.parent() != Some(at) || source == target {
            return Err(duplicate_error("first-save member destination changed")); // i18n: literal — internal recovery diagnostic
        }
        let parent = OrderDirectory::capture(at)?;
        let input = first_save_regular(&parent, source)?;
        let owner = crate::storage::OwnedPath::from_open_file(source, &input)?;
        owner.verify()?;
        Ok(Self { parent, source: source.to_owned(), target: target.to_owned(), input, owner })
    }

    fn existing(&mut self) -> std::io::Result<Option<crate::storage::OwnedPath>> {
        match fs::symlink_metadata(&self.target) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e),
            Ok(meta) if !meta.file_type().is_file() => {
                return Err(duplicate_error("first-save destination is not a regular file")); // i18n: literal — internal recovery diagnostic
            }
            Ok(_) => (),
        }
        let mut actual = first_save_regular(&self.parent, &self.target)?;
        let owner = crate::storage::OwnedPath::from_open_file(&self.target, &actual)?;
        self.owner.verify()?;
        owner.verify()?;
        if same_first_save_file(&self.input, &actual)? {
            // Never authorize a live staged/final alias that a future
            // process's reused temp ordinal could truncate.
            return Err(duplicate_error("first-save destination aliases its staged member")); // i18n: literal — internal recovery diagnostic
        }
        if !same_first_save_bytes(&mut self.input, &mut actual)? {
            return Err(duplicate_error("first-save destination differs from its staged member")); // i18n: literal — internal recovery diagnostic
        }
        self.owner.verify()?;
        owner.verify()?;
        self.parent.verify()?;
        Ok(Some(owner))
    }

    fn unused_copy(&self, tmp: &Path, leaf: &str, writer: &crate::storage::File) {
        if matches!(fs::symlink_metadata(tmp), Err(e) if e.kind() == std::io::ErrorKind::NotFound) {
            return;
        }
        if let Err(e) = writer.owned_path(tmp).and_then(|owner| remove_first_save_owned(&self.parent, leaf, owner)) {
            log::warn!("leaving unverified first-save copy alone: {e}");
        }
    }

    /// Retain the original ordinal evidence by publishing an independent
    /// strictly flushed copy. Only competing candidates (or unavailable
    /// direct native rename) require this additional bounded stream.
    fn copy_new(&mut self) -> std::io::Result<crate::storage::OwnedPath> {
        use std::io::Seek;
        for _ in 0..128 {
            // Not a .tmp: a crash left during this independently reserved
            // copy must never become staged_for's evidence or collide with
            // stage_beside's process-local ordinal.
            let leaf = format!(".menrva-first-save-{}.part", fresh_name());
            let tmp = self.parent.pin.path.join(&leaf);
            let mut writer = match reserve_first_save_copy(&self.parent, &leaf) {
                Ok(writer) => writer,
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            };
            let copied = (|| -> std::io::Result<crate::storage::OwnedPath> {
                self.owner.verify()?;
                self.input.rewind()?;
                let expected = self.input.metadata()?.len();
                if std::io::copy(&mut self.input, &mut writer)? != expected {
                    return Err(duplicate_error("first-save copy length changed")); // i18n: literal — internal recovery diagnostic
                }
                writer.sync_new(&tmp)?;
                self.owner.verify()?;
                let owned = writer.owned_path(&tmp)?;
                owned.verify()?;
                let mut actual = first_save_regular(&self.parent, &tmp)?;
                if !same_first_save_bytes(&mut self.input, &mut actual)? {
                    return Err(duplicate_error("first-save copied bytes differ")); // i18n: literal — internal recovery diagnostic
                }
                drop(actual);
                self.owner.verify()?;
                owned.verify()?;
                let renamed = first_save_rename(&self.parent, &leaf, first_save_leaf(&self.target)?)?;
                if !renamed {
                    // The unique copy, never the original selected ordinal,
                    // may be linked to a final absent name.
                    #[cfg(unix)]
                    rustix::fs::linkat(
                        &self.parent.pin._file,
                        leaf.as_str(),
                        &self.parent.pin._file,
                        first_save_leaf(&self.target)?,
                        rustix::fs::AtFlags::empty(),
                    )?;
                    #[cfg(windows)]
                    fs::hard_link(&tmp, &self.target)?;
                    #[cfg(not(any(unix, windows)))]
                    return Err(duplicate_error("exclusive first-save publication unavailable")); // i18n: literal — internal recovery diagnostic
                    writer.owned_path(&self.target)?.verify()?;
                    self.unused_copy(&tmp, &leaf, &writer);
                }
                self.parent.verify()?;
                let placed = writer.owned_path(&self.target)?;
                placed.verify()?;
                self.owner.verify()?;
                Ok(placed)
            })();
            if copied.is_err() {
                self.unused_copy(&tmp, &leaf, &writer);
            }
            return copied;
        }
        Err(std::io::ErrorKind::AlreadyExists.into())
    }

    fn retained(self, target: crate::storage::OwnedPath) -> RetainedFirstSaveMember {
        RetainedFirstSaveMember { parent: self.parent, source_path: self.source, source: self.owner, target }
    }
}

/// Keep the original numeric member until the owning artwork.json commits.
/// Only remove that exact original if the independent final is still exact.
pub(crate) struct RetainedFirstSaveMember {
    parent: OrderDirectory,
    source_path: PathBuf,
    source: crate::storage::OwnedPath,
    target: crate::storage::OwnedPath,
}

impl RetainedFirstSaveMember {
    pub(crate) fn verify(&self) -> std::io::Result<()> {
        self.parent.verify()?;
        self.source.verify()?;
        self.target.verify()?;
        self.parent.verify()
    }

    pub(crate) fn release_after_publication(self) {
        let result = (|| -> std::io::Result<()> {
            self.verify()?;
            remove_first_save_owned(&self.parent, first_save_leaf(&self.source_path)?, self.source)
        })();
        if let Err(e) = result {
            log::warn!("leaving retained first-save evidence alone: {e}");
        }
    }
}

/// A known conflicting existing final name refuses in the observational
/// Gallery preflight, before unrelated repair or order maintenance starts.
/// Absent names don't need their payload opened or reread here.
pub(crate) fn check_first_save_member(
    source: &Path,
    target: &Path,
) -> std::io::Result<Option<RetainedFirstSaveMember>> {
    match fs::symlink_metadata(target) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
        Ok(_) => {
            let mut member = FirstSaveMemberFile::open(source, target)?;
            Ok(member.existing()?.map(|placed| member.retained(placed)))
        }
    }
}

/// Publish a selected saved companion without replacing an existing final.
/// Unique ordinary members still use the fast native rename; duplicates
/// preserve the selected ordinal until the document is safely in place.
pub(crate) fn publish_first_save_member(
    source: &Path,
    target: &Path,
    keep_evidence: bool,
) -> std::io::Result<Option<RetainedFirstSaveMember>> {
    let mut member = FirstSaveMemberFile::open(source, target)?;
    if let Some(placed) = member.existing()? {
        return Ok(Some(member.retained(placed)));
    }
    member.owner.verify()?;
    if !keep_evidence && first_save_rename(&member.parent, first_save_leaf(source)?, first_save_leaf(target)?)? {
        member.parent.verify()?;
        crate::storage::OwnedPath::from_open_file(target, &member.input)?.verify()?;
        return Ok(None);
    }
    let placed = member.copy_new()?;
    Ok(Some(member.retained(placed)))
}

// Exact member names, with cheap stable Unix device/inode evidence and conservative Windows
// creation/attribute evidence; the publication directory itself is retained by actual handle.
#[derive(PartialEq, Eq)]
struct OrderMember {
    #[cfg(unix)]
    identity: (u64, u64),
    #[cfg(windows)]
    identity: (u64, u32),
}

impl OrderMember {
    fn read(path: &Path) -> std::io::Result<Self> {
        let meta = fs::symlink_metadata(path)?;
        if !meta.file_type().is_dir() {
            return Err(duplicate_error("order member changed"));
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt as _;
            if meta.ino() == 0 {
                return Err(duplicate_error("order member identity unavailable"));
            }
            Ok(Self { identity: (meta.dev(), meta.ino()) })
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt as _;
            if meta.file_attributes() & 0x400 != 0 {
                return Err(duplicate_error("order member is a reparse point"));
            }
            Ok(Self { identity: (meta.creation_time(), meta.file_attributes()) })
        }
        #[cfg(not(any(unix, windows)))]
        Err(duplicate_error("order member identity unavailable"))
    }
}

fn order_members(listed: &ListingFolders) -> std::io::Result<std::collections::BTreeMap<String, OrderMember>> {
    if !listed.complete {
        return Err(duplicate_error("incomplete order inventory"));
    }
    let mut members = std::collections::BTreeMap::new();
    for path in &listed.dirs {
        let member = OrderMember::read(path)?;
        let name = name_of(path);
        if name.trim().is_empty() || name.contains(['\n', '\r']) || members.insert(name, member).is_some() {
            return Err(duplicate_error("ambiguous order membership"));
        }
    }
    Ok(members)
}

struct OrderAdmission {
    root: OrderDirectory,
    child: Option<OrderDirectory>,
    saved: Option<OrderFile>,
    before: std::collections::BTreeMap<String, OrderMember>,
}

impl OrderAdmission {
    fn begin(root: &Path, at: &Path) -> std::io::Result<Self> {
        let root = OrderDirectory::capture(root)?;
        let child = if at == root.pin.path { None } else { Some(OrderDirectory::capture(at)?) };
        let mut admitted = Self { root, child, saved: None, before: Default::default() };
        admitted.verify()?;
        admitted.saved = captured_order(admitted.dir())?;
        Ok(admitted)
    }

    fn dir(&self) -> &OrderDirectory {
        self.child.as_ref().unwrap_or(&self.root)
    }
    fn verify(&self) -> std::io::Result<()> {
        self.root.verify()?;
        self.dir().verify()
    }
    fn inventory(&mut self, listed: &ListingFolders) -> std::io::Result<()> {
        self.verify()?;
        self.before = order_members(listed)?;
        self.verify()
    }
    fn saved_names(&self) -> Vec<String> {
        self.saved
            .as_ref()
            .and_then(|f| std::str::from_utf8(&f.bytes).ok())
            .map(|s| s.lines().filter(|l| !l.trim().is_empty()).map(str::to_owned).collect())
            .unwrap_or_default()
    }

    fn still_matches(&self, names: &[String], pending_old: Option<&str>) -> std::io::Result<()> {
        self.verify()?;
        if captured_order(self.dir())? != self.saved {
            return Err(duplicate_error("order was changed by another writer"));
        }
        let actual = order_members(&listing_folders(&self.dir().pin.path))?;
        let expected: std::collections::BTreeSet<&str> = names.iter().map(String::as_str).chain(pending_old).collect();
        if expected.len() != names.len() + pending_old.is_some() as usize
            || actual.len() != expected.len()
            || !actual.keys().all(|n| expected.contains(n.as_str()))
            || actual.iter().any(|(n, member)| self.before.get(n).is_some_and(|old| old != member))
        {
            return Err(duplicate_error("order inventory changed or was incomplete"));
        }
        self.verify()
    }

    fn commit(&self, names: &[String], pending_old: Option<&str>) -> std::io::Result<()> {
        let lock = self.root.lock()?;
        // The Unix duplicate fd shares the root's open description: explicitly unlock before
        // its retained original fd drops. No nested cross-process lock in the read/projection.
        struct Unlock(fs::File);
        impl Drop for Unlock {
            fn drop(&mut self) {
                let _ = self.0.unlock();
            }
        }
        let _locked = Unlock(lock);
        self.still_matches(names, pending_old)?;
        let text: String = names.iter().map(|n| format!("{n}\n")).collect();
        if text.len() > MAX_ORDER_BYTES {
            return Err(duplicate_error("order exceeds its admission limit"));
        }
        if self.saved.as_ref().is_some_and(|s| s.bytes == text.as_bytes()) {
            return Ok(());
        }
        let dir = self.dir();
        #[cfg(unix)]
        {
            use rustix::fs::{AtFlags, Mode, OFlags, openat, renameat, unlinkat};
            let temp = format!(".order-{}.tmp", fresh_name());
            let fd = openat(
                &dir.pin._file,
                temp.as_str(),
                OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                Mode::RUSR | Mode::WUSR,
            )?;
            let file = fs::File::from(fd);
            let write = crate::storage::write_opened(&dir.pin.path.join(&temp), &file, text.as_bytes());
            #[cfg(test)]
            listing_hook::staged(&dir.pin.path);
            // Check the actual opened reservation against the same directory-relative name.
            let owned = || -> std::io::Result<bool> {
                Ok(DuplicateStamp::from(file.metadata()?)? == DuplicateStamp::from(dir.regular(&temp)?.metadata()?)?)
            };
            let result = write.and_then(|()| self.still_matches(names, pending_old)).and_then(|()| {
                if !owned()? {
                    return Err(duplicate_error("staged order changed"));
                }
                renameat(&dir.pin._file, temp.as_str(), &dir.pin._file, ORDER_FILE).map_err(std::io::Error::from)
            });
            if result.is_err() && owned().unwrap_or(false) {
                let _ = unlinkat(&dir.pin._file, temp.as_str(), AtFlags::empty());
            }
            result.map_err(crate::storage::noted)
        }
        #[cfg(windows)]
        {
            use std::io::Write as _;
            let temp = dir.pin.path.join(format!(".order-{}.tmp", fresh_name()));
            let mut file = crate::storage::create_new(&temp)?;
            let written = file.write_all(text.as_bytes()).and_then(|()| file.sync_new(&temp));
            let owned = file.owned_path(&temp)?;
            let result = written.and_then(|()| self.still_matches(names, pending_old)).and_then(|()| {
                owned.verify()?;
                fs::rename(&temp, dir.pin.path.join(ORDER_FILE))
            });
            if result.is_err() {
                let _ = owned.remove();
            }
            result.map_err(crate::storage::noted)
        }
        #[cfg(not(any(unix, windows)))]
        Err(duplicate_error("order publication unavailable"))
    }
}

struct OrderSnapshot {
    admission: OrderAdmission,
    names: Vec<String>,
}

impl OrderSnapshot {
    fn commit(&self, names: &[String], pending_old: Option<&str>) -> bool {
        match self.admission.commit(names, pending_old) {
            Ok(()) => true,
            Err(e) => {
                log::warn!("keeping gallery order refused: {e}");
                false
            }
        }
    }
}

// A visible stack title is an optimistic edit of that exact stack.json,
// not permission to write whatever directory later occupies a pathname.
const MAX_STACK_NAME_FILE: u64 = 64 * 1024;

// Locate the one top-level title in an already validated JSON object.
// Keep the other fields literally: reserializing a Value can lose numeric
// precision, field order or unknown extension syntax on a future stack.
fn stack_title_range(bytes: &[u8]) -> Option<std::ops::Range<usize>> {
    fn quoted_end(bytes: &[u8], start: usize) -> Option<usize> {
        if bytes.get(start) != Some(&b'"') {
            return None;
        }
        let mut at = start + 1;
        while let Some(&byte) = bytes.get(at) {
            match byte {
                b'"' => return Some(at + 1),
                b'\\' => at += 2,
                _ => at += 1,
            }
        }
        None
    }
    fn after_space(bytes: &[u8], mut at: usize) -> usize {
        while bytes.get(at).is_some_and(|b| matches!(*b, b' ' | b'\t' | b'\r' | b'\n')) {
            at += 1;
        }
        at
    }

    let mut at = 0;
    let mut depth = 0usize;
    let mut title = None;
    while let Some(&byte) = bytes.get(at) {
        match byte {
            b'{' | b'[' => {
                depth += 1;
                at += 1;
            }
            b'}' | b']' => {
                depth = depth.checked_sub(1)?;
                at += 1;
            }
            b'"' => {
                let end = quoted_end(bytes, at)?;
                let colon = after_space(bytes, end);
                if depth == 1
                    && bytes.get(colon) == Some(&b':')
                    && serde_json::from_slice::<String>(bytes.get(at..end)?).ok()?.as_str() == "name"
                {
                    let start = after_space(bytes, colon + 1);
                    let finish = quoted_end(bytes, start)?;
                    if title.replace(start..finish).is_some() {
                        return None; // duplicate (including escaped) top-level name is ambiguous
                    }
                    at = finish;
                } else {
                    at = end;
                }
            }
            _ => at += 1,
        }
    }
    title
}

struct StackNameVersion {
    owner: crate::storage::OwnedPath,
    _file: fs::File,
    bytes: Vec<u8>,
    name: String,
    title: std::ops::Range<usize>,
}

impl StackNameVersion {
    fn capture(stack: &OrderDirectory) -> std::io::Result<Self> {
        use std::io::Read as _;
        let mut file = stack.regular(STACK_FILE)?;
        let stamp = DuplicateStamp::from(file.metadata()?)?;
        if stamp.directory || stamp.size > MAX_STACK_NAME_FILE {
            return Err(duplicate_error("stack name is not a bounded regular file"));
        }
        let owner = crate::storage::OwnedPath::from_open_file(&stack.pin.path.join(STACK_FILE), &file)?;
        owner.verify()?;
        let mut bytes = Vec::new();
        (&mut file).take(MAX_STACK_NAME_FILE + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 != stamp.size || DuplicateStamp::from(file.metadata()?)? != stamp {
            return Err(duplicate_error("stack name changed while being read"));
        }
        owner.verify()?;
        // A fallback label is only a projection, never a descriptor edit.
        // Reject malformed/missing/ambiguous titles rather than recreating
        // their file and erasing data that this version does not understand.
        let json: serde_json::Value =
            serde_json::from_slice(&bytes).map_err(|_| duplicate_error("stack descriptor is malformed"))?;
        let name = json
            .get("name")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| duplicate_error("stack descriptor has no string title"))?
            .to_owned();
        let title = stack_title_range(&bytes).ok_or_else(|| duplicate_error("stack descriptor has no unique title"))?;
        Ok(Self { owner, _file: file, bytes, name, title })
    }

    fn still_current(&self, stack: &OrderDirectory) -> std::io::Result<()> {
        self.owner.verify()?;
        let current = Self::capture(stack)?;
        if current.bytes != self.bytes {
            return Err(duplicate_error("the saved stack name changed"));
        }
        self.owner.verify()
    }
}

/// Desktop's title edit receipt. Keeping both directory owners and the
/// original name file open separates the visible row from a replacement.
pub struct GalleryStackRename {
    root: DuplicateDir,
    stack: DuplicateDir,
    version: StackNameVersion,
}

impl GalleryStackRename {
    pub fn dir(&self) -> &Path {
        &self.stack.path
    }

    /// The exact held title file and stack owner at native field admission,
    /// as distinct from owner-only refresh after a legitimate name change.
    pub fn still_current(&self, store: &ArtworkStore) -> bool {
        store.stack_rename_owner_current(self) && self.version.owner.verify().is_ok()
    }
}

#[cfg(test)]
std::thread_local! {
    static STACK_RENAME_STAGED: std::cell::Cell<Option<Box<dyn FnOnce()>>> = const { std::cell::Cell::new(None) };
}

#[cfg(test)]
fn stack_rename_staged() {
    if let Some(callback) = STACK_RENAME_STAGED.with(std::cell::Cell::take) {
        callback();
    }
}

impl ArtworkStore {
    fn stack_rename_offer(&self, dir: &str) -> std::io::Result<GalleryStackRename> {
        let _keeping = keeping();
        let path = Path::new(dir);
        if path.parent() != Some(self.root.as_path()) || !self.owns_listing(path) {
            return Err(duplicate_error("stack title is not an owned Gallery stack"));
        }
        let root = OrderDirectory::capture(&self.root)?;
        let stack = OrderDirectory::capture(path)?;
        let version = StackNameVersion::capture(&stack)?;
        root.verify()?;
        stack.verify()?;
        if !self.owns_listing(path) {
            return Err(duplicate_error("stack title owner changed"));
        }
        version.owner.verify()?;
        Ok(GalleryStackRename { root: root.pin, stack: stack.pin, version })
    }

    /// Capture the title as actually displayed at the start of an edit.
    /// A stale visible label must be refreshed before it can be edited.
    pub fn capture_stack_rename(&self, dir: &str, displayed: &str) -> Option<GalleryStackRename> {
        self.stack_rename_offer(dir).ok().filter(|offer| offer.version.name == displayed)
    }

    /// Exact location still owned, independently of a concurrently changed
    /// title. For showing the current real title when an untouched edit ends.
    pub fn stack_rename_owner_current(&self, offer: &GalleryStackRename) -> bool {
        offer.root.path == self.root
            && offer.stack.path.parent() == Some(self.root.as_path())
            && offer.root.verify().is_ok()
            && offer.stack.verify().is_ok()
            && self.owns_listing(&offer.stack.path)
    }

    /// Publish a reviewed edit only while both directory and file preimage
    /// agree. The lock is shared by cooperating Gallery order/title writers.
    pub fn rename_stack_reviewed(&self, offer: &GalleryStackRename, name: &str) -> bool {
        self.rename_stack_checked(offer, name).inspect_err(|e| log::warn!("renaming stack refused: {e}")).is_ok()
    }

    fn rename_stack_checked(&self, offer: &GalleryStackRename, name: &str) -> std::io::Result<()> {
        let _keeping = keeping();
        if !self.stack_rename_owner_current(offer) {
            return Err(duplicate_error("stack title owner changed"));
        }
        let root = OrderDirectory::capture(&self.root)?;
        let stack = OrderDirectory::capture(offer.dir())?;
        let recheck = || -> std::io::Result<()> {
            if !offer.root.same_owner(&root.pin)
                || !offer.stack.same_owner(&stack.pin)
                || !self.stack_rename_owner_current(offer)
            {
                return Err(duplicate_error("stack title owner changed"));
            }
            root.verify()?;
            stack.verify()?;
            offer.version.still_current(&stack)
        };
        recheck()?;
        // Do not create/replace a file merely to dismiss an identical name.
        let name = if name.trim().is_empty() { STACK } else { name.trim() };
        if name == offer.version.name {
            return Ok(());
        }
        let title = serde_json::to_vec(name).map_err(|_| duplicate_error("stack title cannot be encoded"))?;
        let mut bytes = offer.version.bytes.clone();
        drop(bytes.splice(offer.version.title.clone(), title));
        if bytes.len() as u64 > MAX_STACK_NAME_FILE {
            return Err(duplicate_error("stack name exceeds its admission limit"));
        }
        struct Unlock(fs::File);
        impl Drop for Unlock {
            fn drop(&mut self) {
                let _ = self.0.unlock();
            }
        }
        let _locked = Unlock(root.lock()?);
        recheck()?;

        #[cfg(unix)]
        {
            use rustix::fs::{AtFlags, Mode, OFlags, openat, renameat, unlinkat};
            let temp = format!(".stack-rename-{}.tmp", fresh_name());
            let fd = openat(
                &stack.pin._file,
                temp.as_str(),
                OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                Mode::RUSR | Mode::WUSR,
            )?;
            let file = fs::File::from(fd);
            let write = crate::storage::write_opened(&stack.pin.path.join(&temp), &file, &bytes);
            #[cfg(test)]
            stack_rename_staged();
            let owned = || -> std::io::Result<bool> {
                Ok(DuplicateStamp::from(file.metadata()?)? == DuplicateStamp::from(stack.regular(&temp)?.metadata()?)?)
            };
            let result = write.and_then(|()| recheck()).and_then(|()| {
                if !owned()? {
                    return Err(duplicate_error("staged stack name changed"));
                }
                renameat(&stack.pin._file, temp.as_str(), &stack.pin._file, STACK_FILE).map_err(std::io::Error::from)
            });
            if result.is_err() && owned().unwrap_or(false) {
                let _ = unlinkat(&stack.pin._file, temp.as_str(), AtFlags::empty());
            }
            result.map_err(crate::storage::noted)
        }
        #[cfg(windows)]
        {
            use std::io::Write as _;
            let temp = stack.pin.path.join(format!(".stack-rename-{}.tmp", fresh_name()));
            let mut file = crate::storage::create_new(&temp)?;
            let written = file.write_all(&bytes).and_then(|()| file.sync_new(&temp));
            let owned = file.owned_path(&temp)?;
            #[cfg(test)]
            stack_rename_staged();
            let result = written.and_then(|()| recheck()).and_then(|()| {
                owned.verify()?;
                fs::rename(&temp, stack.pin.path.join(STACK_FILE))
            });
            if result.is_err() {
                let _ = owned.remove();
            }
            result.map_err(crate::storage::noted)
        }
        #[cfg(not(any(unix, windows)))]
        Err(duplicate_error("reviewed stack title publication unavailable"))
    }
}

/// Names the stack in `dir` (written whole); false if it couldn't be.
fn write_stack_name(dir: &Path, name: &str) -> bool {
    let name = if name.trim().is_empty() { STACK } else { name.trim() };
    let text = serde_json::json!({ "name": name }).to_string();
    let named = crate::project::write_atomically(&dir.join(STACK_FILE), |p| {
        crate::storage::write(p, &text).map_err(|e| crate::project::file_error(crate::message!("naming the stack"), e))
    });
    named.inspect_err(|e| log::warn!("{e}")).is_ok()
}

#[cfg(test)]
std::thread_local! {
    static STACK_REPAIR_STAGED: std::cell::Cell<Option<Box<dyn FnOnce()>>> = const { std::cell::Cell::new(None) };
}

// Most folders missing both markers are not stacks (for example a new
// unsaved artwork). Do not lock or log a repair failure for those.
fn unnamed_stack_children(dir: &Path) -> Option<ListingFolders> {
    if listing_controls(dir) != Some((false, false)) || being_made(dir) {
        return None;
    }
    let children = listing_folders(dir);
    if !listing_inputs_complete(dir, &children, false)
        || !children
            .dirs
            .iter()
            .any(|d| listing_controls(d).is_some_and(|(artwork, _)| artwork) && read_artwork(d).is_some())
    {
        return None;
    }
    Some(children)
}

/// A missing stack marker is not an edit of an existing descriptor. Keep
/// the actual admitted container, stage the complete default marker and
/// publish only to an absent leaf, even if a different writer restores it
/// after our last observation.
fn stack_lost_its_name(root: &OrderDirectory, dir: &Path, expected: impl Fn(&DuplicateDir) -> bool) -> bool {
    let _keeping = keeping();
    if unnamed_stack_children(dir).is_none() {
        return false;
    }
    let repair = || -> std::io::Result<()> {
        use std::ffi::OsStr;
        use std::io::Write as _;
        if dir.parent() != Some(root.pin.path.as_path()) || is_deleted(dir) {
            return Err(duplicate_error("unnamed stack is not a direct Gallery folder"));
        }
        let stack = OrderDirectory::capture(dir)?;
        struct Unlock(fs::File);
        impl Drop for Unlock {
            fn drop(&mut self) {
                let _ = self.0.unlock();
            }
        }
        let _locked = Unlock(root.lock()?);
        let admitted = || {
            root.verify()?;
            stack.verify()?;
            if !expected(&stack.pin) {
                return Err(duplicate_error("unnamed stack owner changed"));
            }
            let children =
                unnamed_stack_children(dir).ok_or_else(|| duplicate_error("no complete unnamed stack to repair"))?;
            let members = order_members(&children)?;
            root.verify()?;
            stack.verify()?;
            Ok(members)
        };
        let members = admitted()?;
        let bytes = serde_json::json!({ "name": STACK }).to_string();
        let temp = format!(".stack-name-{}.tmp", fresh_name());
        let temp_path = dir.join(&temp);
        #[cfg(unix)]
        let mut file = {
            use rustix::fs::{Mode, OFlags, openat};
            let fd = openat(
                &stack.pin._file,
                temp.as_str(),
                OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                Mode::RUSR | Mode::WUSR,
            )?;
            crate::storage::File::from_exclusive_open(fs::File::from(fd), &temp_path)
        };
        #[cfg(windows)]
        let mut file = crate::storage::create_new(&temp_path)?;
        #[cfg(not(any(unix, windows)))]
        return Err(duplicate_error("unnamed stack publication unavailable"));
        #[cfg(any(unix, windows))]
        {
            let written = file.write_all(bytes.as_bytes()).and_then(|()| file.sync_new(&temp_path));
            let owned = file.owned_path(&temp_path)?;
            let result = written.and_then(|()| {
                if admitted()? != members {
                    return Err(duplicate_error("unnamed stack children changed"));
                }
                owned.verify()?;
                // The fixture restores a competing descriptor precisely
                // here, after the last absence check. The native no-replace
                // operation, not a check followed by ordinary rename, wins.
                #[cfg(test)]
                if let Some(change) = STACK_REPAIR_STAGED.with(std::cell::Cell::take) {
                    change();
                }
                root.verify()?;
                owned.verify()?;
                exclusive_gallery_rename(&stack, OsStr::new(&temp), &stack, OsStr::new(STACK_FILE))
            });
            if result.is_err() {
                #[cfg(unix)]
                let _ = owned.remove_relative(&stack.pin._file, OsStr::new(&temp));
                #[cfg(windows)]
                let _ = owned.remove();
            }
            result
        }
    };
    repair().inspect_err(|e| log::warn!("repairing missing stack name refused: {e}")).is_ok()
}

/// Whether the folder `dir` holds an artwork the gallery can't show: its document there but
/// unreadable (damaged, or saved by a later version in a way this one can't read), or gone with its
/// layers left. Not a folder being made (an import's note) or saved into now, a stack, nor one
/// holding nothing of an artwork yet (a new artwork's, not saved).
fn unreadable_artwork(dir: &Path) -> bool {
    if being_made(dir)
        || dir.join(STACK_FILE).exists()
        || crate::project::being_saved(dir)
        || read_artwork(dir).is_some()
    {
        return false;
    }
    // (a save's files beside their places end .tmp until they are put there)
    let layers = fs::read_dir(dir.join("layers"))
        .is_ok_and(|mut entries| entries.any(|e| e.is_ok_and(|e| !e.file_name().to_string_lossy().ends_with(".tmp"))));
    dir.join(ARTWORK_FILE).is_file() || dir.join(format!("{ARTWORK_FILE}.damaged")).is_file() || layers
}

#[cfg(test)]
std::thread_local! {
    static UNREADABLE_MEMBERSHIP_COMPARISONS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Both vectors are sorted exactly as the notice receipt is compared.
/// Check membership, not multiset subtraction: a repeated current name
/// was already reported if *any* equal old entry exists. Only advance
/// past strictly smaller old names, so repetitions keep that meaning.
fn has_untold_unreadable(names: &[String], told: &[String]) -> bool {
    use std::cmp::Ordering;
    let mut next = 0;
    for name in names {
        loop {
            let Some(old) = told.get(next) else {
                return true;
            };
            #[cfg(test)]
            UNREADABLE_MEMBERSHIP_COMPARISONS.with(|c| c.set(c.get() + 1));
            match old.cmp(name) {
                Ordering::Less => next += 1,
                Ordering::Equal => break,
                Ordering::Greater => return true,
            }
        }
    }
    false
}

/// What the gallery tells of `count` artworks it can't show, kept in `folder`.
fn unreadable_said(count: usize, folder: &Path) -> String {
    let at = folder.display();
    if count == 1 {
        format!(
            "An artwork can't be read by this version of Menrva, so the gallery doesn't show it. It may \
             have been saved by a newer version, or be damaged. Nothing in it has been changed: it is kept \
             as it is, in {at}."
        )
    } else {
        format!(
            "{count} artworks can't be read by this version of Menrva, so the gallery doesn't show them. \
             They may have been saved by a newer version, or be damaged. Nothing in them has been changed: \
             they are kept as they are, in {at}."
        )
    }
}

/// The artworks in the app's own storage.
#[derive(uniffi::Object)]
pub struct ArtworkStore {
    root: PathBuf,
    /// A stack emptied stays, as the phone app keeps it ("0 artworks"); otherwise it goes.
    keep_empty: bool,
    /// Merely reading an already-open gallery must not run an opened store's list maintenance.
    maintain_lists: bool,
}

/// The gallery's folder an artwork saved in `dir` is in: the folder it is in, or that folder's if
/// that is a stack.
pub(crate) fn root_of(dir: &Path) -> Option<PathBuf> {
    let parent = dir.parent()?;
    if parent.join(STACK_FILE).is_file() { parent.parent().map(Path::to_path_buf) } else { Some(parent.to_path_buf()) }
}

impl ArtworkStore {
    /// The artworks kept in `root`, read as they are (nothing swept up: for reading and adding to
    /// a gallery the app has open already).
    pub(crate) fn reading(root: PathBuf) -> ArtworkStore {
        ArtworkStore { root, keep_empty: true, maintain_lists: false }
    }

    fn opened(root: String, keep_empty: bool) -> Arc<ArtworkStore> {
        Arc::new(ArtworkStore { keep_empty, ..Self::opened_at(PathBuf::from(root), SystemTime::now()) })
    }

    /// The artworks kept in `root` (see [`ArtworkStore::open`]), opened at `now`: a test's own time.
    pub(crate) fn opened_at(root: PathBuf, now: SystemTime) -> ArtworkStore {
        let _ = fs::create_dir_all(&root);
        sweep_imports(&root, now);
        sweep_unsaved(&root, now);
        let left = deleted_left(&root);
        if !left.is_empty() {
            log::info!("{} deleted before, removed now", left.len());
            // (on a thread of its own: a long time-lapse's frames take a while)
            let clear = move || left.iter().for_each(|gone| remove_deleted(gone));
            if let Err(e) = std::thread::Builder::new().name("deleted".into()).spawn(clear) {
                log::warn!("removing what was deleted before: {e}");
            }
        }
        ArtworkStore { root, keep_empty: false, maintain_lists: true }
    }

    fn at(&self, folder: Option<String>) -> PathBuf {
        folder.map_or_else(|| self.root.clone(), PathBuf::from)
    }

    fn parent_of(&self, dir: &Path) -> PathBuf {
        dir.parent().map_or_else(|| self.root.clone(), Path::to_path_buf)
    }

    /// The exact Gallery root, or a real named direct stack. A stale/foreign/nested/link path is
    /// not a listing of this store, and must never be normalized or repaired.
    fn owns_listing(&self, at: &Path) -> bool {
        if !listing_dir(&self.root) {
            return false;
        }
        if at == self.root {
            return true;
        }
        use std::path::Component::Normal;
        let direct = at.strip_prefix(&self.root).ok().is_some_and(|p| {
            let mut parts = p.components();
            matches!((parts.next(), parts.next()), (Some(Normal(_)), None))
        });
        direct
            && at.parent() == Some(self.root.as_path())
            && !is_deleted(at)
            && listing_controls(at).is_some_and(|(artwork, stack)| !artwork && stack)
            && !being_made(at)
    }

    /// Capture the saved artwork just before an import makes it visible. In particular, do not
    /// acquire the identity by looking up the path after handing the artwork to the Gallery.
    pub(crate) fn capture_import_publication(&self, dir: &Path) -> Option<ImportPublication> {
        let _keeping = keeping();
        let parent = dir.parent()?;
        if !self.owns_listing(parent) || listing_controls(dir) != Some((true, false)) {
            return None;
        }
        let root = DuplicateDir::capture(&self.root).ok()?;
        let parent = if parent == self.root.as_path() { None } else { Some(DuplicateDir::capture(parent).ok()?) };
        let member = DuplicateDir::capture(dir).ok()?;
        let path = dir.join(ARTWORK_FILE);
        let file = member.regular(ARTWORK_FILE).ok()?;
        // The no-follow opened file must be regular, not a special file/reparse point.
        if DuplicateStamp::from(file.metadata().ok()?).ok()?.directory {
            return None;
        }
        let saved = crate::storage::OwnedPath::from_open_file(&path, &file).ok()?;
        #[derive(serde::Deserialize)]
        struct Revision {
            changes: u64,
        }
        // A freshly imported artwork uses the current saved format, with a change count.
        // Read that count from the actual opened metadata file rather than a second path lookup.
        let revision = serde_json::from_reader::<_, Revision>(std::io::BufReader::new(file)).ok()?.changes.to_string();
        let publication = ImportPublication { root, parent, member, saved, revision };
        publication.identity_matches(self).then_some(publication)
    }

    /// Observe the exact current saved artwork at a direct Gallery location.
    /// This is the title/thumbnail metadata projection of one published member,
    /// not a fresh Gallery listing, order normalization, or source-copy receipt.
    /// A moved or removed row is not resolved by display name in another stack.
    pub fn published_artwork_at(&self, dir: &str) -> Option<GalleryArtwork> {
        use std::path::Component::Normal;
        let path = Path::new(dir);
        let parent = path.parent()?;
        let mut components = path.strip_prefix(parent).ok()?.components();
        if !self.owns_listing(parent)
            || !matches!((components.next(), components.next()), (Some(Normal(_)), None))
            || is_deleted(path)
            || crate::previous::is_version_folder(&name_of(path))
            || listing_controls(path) != Some((true, false))
        {
            return None;
        }
        read_artwork(path)
    }

    /// Full explicitly prunes an app-created, truly empty stack. Never infer that from an empty
    /// *artwork* projection: even a hidden child, foreign file/link or enumeration error keeps it.
    /// Remove only the two known stack metadata files, then the empty directory, not a subtree.
    fn prune_empty_stack(&self, dir: &Path) -> bool {
        use std::io::Write as _;
        let _keeping = keeping();
        if !self.owns_listing(dir) || dir == self.root || !is_fresh_name(&name_of(dir)) {
            return false;
        }
        let Ok(entries) = fs::read_dir(dir) else { return false };
        let mut files = Vec::new();
        for entry in entries {
            let Ok(entry) = entry else { return false };
            let name = entry.file_name();
            #[cfg(test)]
            if listing_hook::skip(dir, &name) {
                return false;
            }
            let Some(name) = name.to_str() else { return false };
            if !matches!(name, STACK_FILE | ORDER_FILE) || !entry.file_type().is_ok_and(|t| t.is_file()) {
                return false;
            }
            let path = entry.path();
            // Stack metadata is small; never discard unusual/unknown large files or malformed names.
            let cap = if name == STACK_FILE { 1024 * 1024 } else { 16 * 1024 * 1024 };
            if !entry.metadata().is_ok_and(|m| m.len() <= cap) {
                return false;
            }
            let Ok(bytes) = fs::read(&path) else { return false };
            if name == STACK_FILE {
                if !serde_json::from_slice::<serde_json::Value>(&bytes).ok().is_some_and(|j| {
                    j.as_object().is_some_and(|o| o.len() == 1 && o.get("name").is_some_and(|n| n.is_string()))
                }) {
                    return false;
                }
            } else if std::str::from_utf8(&bytes).is_err() {
                return false;
            }
            files.push((path, bytes));
        }
        if !files.iter().any(|(p, _)| p.file_name().is_some_and(|n| n == STACK_FILE)) {
            return false;
        }
        // Keep the name marker until last. If an outside writer added something meanwhile and
        // remove_dir refuses, keep/restore the exact removed metadata without overwriting anyone's
        // replacement. This is not a recursive deletion, even in that race.
        files.sort_by_key(|(p, _)| p.file_name().is_some_and(|n| n == STACK_FILE));
        let mut removed = 0;
        for (path, bytes) in &files {
            if listing_control(path) != Some(true)
                || fs::read(path).ok().as_ref() != Some(bytes)
                || fs::remove_file(path).is_err()
            {
                break;
            }
            removed += 1;
        }
        if removed == files.len() && fs::remove_dir(dir).is_ok() {
            return true;
        }
        if listing_dir(dir) {
            for (path, bytes) in files.iter().take(removed) {
                if listing_control(path) == Some(false)
                    && let Err(e) = crate::storage::create_new(path).and_then(|mut f| f.write_all(bytes))
                {
                    log::warn!("empty stack metadata could not be restored: {e}");
                }
            }
        }
        false
    }

    /// (Stack projection, complete direct child listing, name actually pruned).
    fn read_stack(
        &self,
        dir: &Path,
        maintain: bool,
        observe: &mut dyn FnMut(&Path, bool, Option<&GalleryEntry>),
    ) -> (Option<GalleryEntry>, bool, bool) {
        let file = dir.join(STACK_FILE);
        if !self.owns_listing(dir) {
            return (None, false, false);
        }
        let (entries, complete) = self.entries_observed(dir, maintain, observe);
        let artworks: Vec<GalleryArtwork> = entries
            .into_iter()
            .filter_map(|e| match e {
                GalleryEntry::Artwork { artwork } => Some(artwork),
                GalleryEntry::Stack { .. } => None,
            })
            .collect();
        if artworks.is_empty() && !self.keep_empty {
            let removed = maintain && complete && self.prune_empty_stack(dir);
            return (None, complete, removed);
        }
        let json: Option<serde_json::Value> = fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok());
        let name = json.as_ref().and_then(|j| j.get("name")).and_then(serde_json::Value::as_str).unwrap_or(STACK);
        (
            Some(GalleryEntry::Stack { dir: dir.to_string_lossy().into_owned(), name: name.to_owned(), artworks }),
            complete,
            false,
        )
    }

    /// Project real published entries. Only an explicit opened-store list with a complete owned
    /// enumeration can normalize order or publish previously interrupted first saves/stacks.
    /// Recent artwork and lists on the reading store have no filesystem mutation path.
    fn entries(&self, at: &Path, allow_maintenance: bool) -> (Vec<GalleryEntry>, bool) {
        self.entries_observed(at, allow_maintenance, &mut |_, _, _| {})
    }

    fn entries_observed(
        &self,
        at: &Path,
        allow_maintenance: bool,
        observe: &mut dyn FnMut(&Path, bool, Option<&GalleryEntry>),
    ) -> (Vec<GalleryEntry>, bool) {
        if !self.owns_listing(at) {
            return (Vec::new(), false);
        }
        let mut admission = allow_maintenance.then(|| OrderAdmission::begin(&self.root, at).ok()).flatten();
        let mut listed = listing_folders(at);
        if admission.as_mut().is_some_and(|a| a.inventory(&listed).is_err()) {
            admission = None;
        }
        #[cfg(test)]
        listing_hook::inventoried(at);
        let top = at == self.root;
        // Only maintenance needs an early order preflight. The detached
        // reader has no write to authorize: its order and completeness must
        // come from the same actual observation after the rows were read.
        let mut complete = listed.complete && (!allow_maintenance || listing_saved_order(at).is_some());
        if allow_maintenance && admission.as_ref().is_none_or(|a| a.verify().is_err()) {
            complete = false;
        }
        if allow_maintenance && complete {
            complete = listing_inputs_complete(at, &listed, top);
        }
        let maintain = allow_maintenance && complete && (top || listing_stack_named(at));
        let mut read = Vec::new();
        let mut pruned = std::collections::HashSet::new();
        for dir in &listed.dirs {
            let maintain = maintain && complete && admission.as_ref().is_some_and(|a| a.verify().is_ok());
            let Some((artwork_file, stack_file)) = listing_controls(dir) else {
                complete = false;
                continue;
            };
            if artwork_file {
                observe(dir, false, None);
                match read_artwork_checked(dir) {
                    Ok(Some(artwork)) => {
                        let entry = GalleryEntry::Artwork { artwork };
                        observe(dir, false, Some(&entry));
                        read.push(entry);
                        continue;
                    }
                    Ok(None) => (),
                    Err(_) => {
                        complete = false;
                        continue;
                    }
                }
            }
            if stack_file {
                if top && !artwork_file && !being_made(dir) {
                    observe(dir, true, None);
                    let (stack, child_complete, removed) = self.read_stack(dir, maintain, observe);
                    complete &= child_complete;
                    if let Some(entry) = &stack {
                        observe(dir, true, Some(entry));
                    }
                    read.extend(stack);
                    if removed {
                        pruned.insert(dir.clone());
                    }
                }
                continue;
            }
            if !maintain || artwork_file {
                continue;
            }
            if !listing_repair_possible(dir) {
                complete = false;
                continue;
            }
            match finish_first_save(dir) {
                Ok(true) => {
                    observe(dir, false, None);
                    match read_artwork_checked(dir) {
                        Ok(Some(artwork)) => {
                            let entry = GalleryEntry::Artwork { artwork };
                            observe(dir, false, Some(&entry));
                            read.push(entry);
                        }
                        Ok(None) => (),
                        Err(_) => complete = false,
                    }
                    continue;
                }
                Ok(false) => (),
                Err(e) => {
                    complete = false;
                    log::warn!("first-save repair deferred: {e}");
                    continue;
                }
            }
            let named = top
                && admission.as_ref().is_some_and(|admission| {
                    admission.before.get(&name_of(dir)).is_some_and(|member| {
                        stack_lost_its_name(&admission.root, dir, |pin| {
                            OrderMember::read(&pin.path).is_ok_and(|current| &current == member)
                        })
                    })
                });
            if named {
                observe(dir, true, None);
                let (stack, child_complete, removed) = self.read_stack(dir, true, observe);
                complete &= child_complete;
                if let Some(entry) = &stack {
                    observe(dir, true, Some(entry));
                }
                read.extend(stack);
                if removed {
                    pruned.insert(dir.clone());
                }
            }
        }
        listed.dirs.retain(|dir| !pruned.contains(dir));
        let saved = admission.as_ref().map(OrderAdmission::saved_names).or_else(|| listing_saved_order(at));
        // The fallback still shows known rows, but an unavailable order
        // must not look like a complete listing of those rows.
        complete &= saved.is_some();
        let saved = saved.unwrap_or_default();
        let order = Self::order_with(&listed.dirs, &read, &saved);
        if maintain
            && complete
            && let Some(admission) = admission
        {
            let result =
                if order != saved { admission.commit(&order, None) } else { admission.still_matches(&order, None) };
            if let Err(e) = result {
                complete = false;
                log::warn!("keeping gallery order refused: {e}");
            }
        }
        (ordered_entries(read, &order), complete)
    }

    /// Native desktop's optional source observation brackets the actual listing header
    /// read (including stack members and a newly recovered first save). The callback is
    /// observational: None starts that row, Some is the projected row. An unfinished
    /// observation is not authorization to mutate. The exported mobile list is unchanged.
    pub fn list_observed(
        &self,
        folder: Option<String>,
        mut observe: impl FnMut(&Path, bool, Option<&GalleryEntry>),
    ) -> Vec<GalleryEntry> {
        let _keeping = self.maintain_lists.then(keeping);
        self.entries_observed(&self.at(folder), self.maintain_lists, &mut observe).0
    }

    /// Full, admitted order for an explicit mutation. An interrupted scan is not an empty gallery.
    fn order(&self, at: &Path) -> Option<OrderSnapshot> {
        let _keeping = keeping();
        if !self.owns_listing(at) {
            return None;
        }
        let mut admission = OrderAdmission::begin(&self.root, at).ok()?;
        let listed = listing_folders(at);
        admission.inventory(&listed).ok()?;
        #[cfg(test)]
        listing_hook::inventoried(at);
        if !listed.dirs.iter().all(|d| listing_controls(d).is_some()) {
            return None;
        }
        let names = arrange_folders(&listed.dirs, &admission.saved_names(), |d| {
            let artwork = order_artwork(d);
            order_timestamp(d, artwork.as_ref())
        });
        admission.still_matches(&names, None).ok()?;
        Some(OrderSnapshot { admission, names })
    }

    /// The read-side projection does not have an order-file mutation path.
    fn order_with(dirs: &[PathBuf], read: &[GalleryEntry], saved: &[String]) -> Vec<String> {
        let mut by_path = None;
        // A folder being written keeps its saved place. Only a new
        // member needs its artwork/stack timestamp, or the folder's
        // timestamp if no current visible projection is available.
        arrange_folders(dirs, saved, |dir| {
            let index = by_path.get_or_insert_with(|| order_path_index(read));
            order_timestamp(dir, index.get(dir).copied())
        })
    }

    /// The artwork folder `new` takes the place of `old` in their folder's order (the two side by
    /// side, `old` about to go): an artwork brought up to date from a plugin's folder stays where it
    /// was in the gallery.
    pub(crate) fn put_in_place_of(&self, old: &Path, new: &Path) -> bool {
        let _keeping = keeping();
        let at = self.parent_of(old);
        if new.parent() != Some(at.as_path()) {
            return false;
        }
        let (old, new) = (name_of(old), name_of(new));
        let Some(before) = self.order(&at) else {
            return false;
        };
        if !before.names.contains(&old) || !before.names.contains(&new) || old == new {
            return false;
        }
        let order: Vec<String> = before
            .names
            .iter()
            .filter(|n| **n != new)
            .map(|n| if *n == old { new.clone() } else { n.clone() })
            .collect();
        before.commit(&order, Some(&old))
    }

    /// A new stack in `at` holding `artworks` (moved into it), where `place` was: by default the
    /// first of them, and they keep the gallery's order; with `place`, in the order given.
    fn make_stack(&self, artworks: &[PathBuf], place: Option<&Path>) -> PathBuf {
        self.make_stack_checked(artworks, place, None)
    }

    fn make_stack_checked(
        &self,
        artworks: &[PathBuf],
        place: Option<&Path>,
        review: Option<&StackSourceReview<'_>>,
    ) -> PathBuf {
        let _keeping = keeping();
        let Some(snapshot) = self.order(&self.root) else {
            return PathBuf::new();
        };
        let before = &snapshot.names;
        // Empty stack creation remains valid. Every supplied nonempty selection must
        // be an actual, distinct root artwork before creating a new stack.
        let mut sources = Vec::with_capacity(artworks.len());
        let mut admitted = std::collections::HashSet::new();
        for path in artworks {
            let Ok(source) = GalleryMoveSource::capture(self, path) else {
                return PathBuf::new();
            };
            if source.stack || source.parent.pin.path != self.root || !admitted.insert(path) {
                return PathBuf::new();
            }
            sources.push(source);
        }
        // Desktop review still names every original source, after the real
        // native move sources have been captured and before stack creation.
        if review.is_some_and(|review| !(review.all)()) {
            return PathBuf::new();
        }
        let names: Vec<String> = artworks.iter().map(|a| name_of(a)).collect();
        let inside: Vec<String> = if place.is_some() {
            names.clone()
        } else {
            before.iter().filter(|n| names.contains(n)).cloned().collect()
        };
        let first = place.map(name_of).or_else(|| inside.first().cloned());
        let at = first.and_then(|f| before.iter().position(|n| *n == f)).unwrap_or(0);
        let dir = self.root.join(fresh_name());
        // named first: artworks moved into a folder without its name file would be out of sight
        // (the storage full: no stack, the artworks left where they are)
        if snapshot.admission.verify().is_err() || fs::create_dir(&dir).is_err() {
            return PathBuf::new();
        }
        if !write_stack_name(&dir, STACK) {
            let _ = fs::remove_dir(&dir);
            return PathBuf::new();
        }
        let Some(child) = self.order(&dir) else {
            return dir;
        };
        let mut taken = Vec::new();
        for source in &sources {
            if snapshot.admission.verify().is_err() || child.admission.verify().is_err() {
                break;
            }
            if review.is_some_and(|review| !(review.member)(&source.member.path)) {
                continue;
            }
            if source.move_into(&child.admission).is_ok() {
                taken.push(name_of(&source.member.path));
            }
        }
        let inside: Vec<String> = inside.into_iter().filter(|n| taken.contains(n)).collect();
        child.commit(&inside, None);
        let mut rest: Vec<String> = before.iter().filter(|n| !taken.contains(n)).cloned().collect();
        rest.push(name_of(&dir));
        let to = before.iter().take(at).filter(|n| !taken.contains(n)).count();
        snapshot.commit(&moved(&rest, &name_of(&dir), to as i64), None);
        dir
    }
}

// Native host's exact displayed source evidence remains live through the
// actual preflight and each physical member move, not just at button click.
// The destination/source stack title remains independent of the intentional
// changes to membership during this operation.
struct StackSourceReview<'a> {
    all: &'a dyn Fn() -> bool,
    member: &'a dyn Fn(&Path) -> bool,
    target: &'a dyn Fn(&Path) -> bool,
}

// An explicit desktop stack pick names every displayed, published member.
// Keep the exact directory owners alive until that choice is used or cleared.
// In particular, never admit an earlier-copy publication into an older pick.
pub struct GalleryStackPick {
    root: DuplicateDir,
    stack: DuplicateDir,
    members: std::collections::BTreeMap<String, DuplicateDir>,
}

impl GalleryStackPick {
    fn matches(&self, snapshot: &OrderSnapshot) -> bool {
        self.root.same_owner(&snapshot.admission.root.pin)
            && self.stack.same_owner(&snapshot.admission.dir().pin)
            && self.root.verify().is_ok()
            && self.stack.verify().is_ok()
            && self.members.len() == snapshot.names.len()
            && snapshot.names.iter().all(|name| self.members.get(name).is_some_and(|member| member.verify().is_ok()))
            && snapshot.admission.still_matches(&snapshot.names, None).is_ok()
    }

    fn owns_source(&self, source: &GalleryMoveSource) -> bool {
        self.stack.same_owner(&source.parent.pin)
            && self.members.get(&name_of(&source.member.path)).is_some_and(|member| member.same_owner(&source.member))
    }
}

/// Exact native row and membership accepted on a mobile selection tap.
/// Paths are labels for the retained identities, not authority to recapture
/// a new owner during a deferred confirmation or worker.
#[derive(uniffi::Object)]
pub struct GalleryMobilePick {
    entry: GalleryEntry,
    source: GalleryDragSource,
    stack: Option<GalleryStackPick>,
    artworks: Vec<GalleryArtworkReceipt>,
}

impl GalleryMobilePick {
    // Unlike full membership, the stack title/identity must remain valid
    // while the reviewed native merge intentionally moves children out.
    fn target_current(&self, store: &ArtworkStore) -> bool {
        if !store.maintain_lists || !self.source.still_current(store) {
            return false;
        }
        match &self.entry {
            GalleryEntry::Artwork { .. } => true,
            GalleryEntry::Stack { dir, name, .. } => fs::read(Path::new(dir).join(STACK_FILE))
                .ok()
                .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
                .is_some_and(|json| json.get("name").and_then(serde_json::Value::as_str) == Some(name.as_str())),
        }
    }

    fn row_current(&self, store: &ArtworkStore) -> bool {
        self.target_current(store) && self.artworks.iter().all(|artwork| artwork.still_current(store))
    }

    fn current(&self, store: &ArtworkStore) -> bool {
        if !self.row_current(store) {
            return false;
        }
        if let Some(stack) = &self.stack {
            // Avoid a second order admission while the reviewed native merge
            // owns its root/stack lock. This is observation, never maintenance.
            let listed = listing_folders(&stack.stack.path);
            if !listed.complete
                || listed.dirs.len() != stack.members.len()
                || !listed.dirs.iter().all(|path| {
                    stack
                        .members
                        .get(&name_of(path))
                        .is_some_and(|member| member.path == *path && member.verify().is_ok())
                })
            {
                return false;
            }
        }
        self.row_current(store)
    }
}

impl ArtworkStore {
    /// The exact stack as displayed when the user selected it. A partial or
    /// physically newer set cannot be silently authorized by the old tile.
    /// Only the explicit selection tap does this work, never a repaint.
    pub fn capture_stack_pick(&self, picked: &GalleryEntry) -> Option<GalleryStackPick> {
        let GalleryEntry::Stack { dir, artworks, .. } = picked else { return None };
        let _keeping = keeping();
        let stack = Path::new(dir);
        if stack.parent() != Some(self.root.as_path()) {
            return None;
        }
        let snapshot = self.order(stack)?;
        if snapshot.names.len() != artworks.len() {
            return None;
        }
        let mut members = std::collections::BTreeMap::new();
        for artwork in artworks {
            let path = Path::new(&artwork.dir);
            if path.parent() != Some(stack) {
                return None;
            }
            let member = DuplicateDir::capture(path).ok()?;
            if self.published_artwork_at(&artwork.dir).as_ref() != Some(artwork)
                || member.verify().is_err()
                || members.insert(name_of(path), member).is_some()
            {
                return None;
            }
        }
        let receipt = GalleryStackPick {
            root: DuplicateDir::capture(&self.root).ok()?,
            stack: DuplicateDir::capture(stack).ok()?,
            members,
        };
        receipt.matches(&snapshot).then_some(receipt)
    }

    /// Native desktop's reviewed merge. None means preflight refused before
    /// any folder move, stack creation, pruning, or order publication.
    /// The traditional UniFFI entry point remains unchanged.
    pub fn stack_picked_reviewed(&self, dirs: Vec<String>, reviewed: &[&GalleryStackPick]) -> Option<String> {
        self.stack_picked_inner(dirs, Some(reviewed), None)
    }

    /// Native desktop's additional exact original listing review of all
    /// selected rows (including loose artworks) and their retained opener
    /// locks. Keep the existing native admitted order/member snapshots.
    pub fn stack_picked_reviewed_sources(
        &self,
        dirs: Vec<String>,
        reviewed: &[&GalleryStackPick],
        all: impl Fn() -> bool,
        member: impl Fn(&Path) -> bool,
        target: impl Fn(&Path) -> bool,
    ) -> Option<String> {
        let review = StackSourceReview { all: &all, member: &member, target: &target };
        self.stack_picked_inner(dirs, Some(reviewed), Some(&review))
    }

    fn stack_picked_inner(
        &self,
        dirs: Vec<String>,
        reviewed: Option<&[&GalleryStackPick]>,
        review: Option<&StackSourceReview<'_>>,
    ) -> Option<String> {
        let _keeping = keeping();
        if review.is_some_and(|review| !(review.all)()) {
            return None;
        }
        let root_snapshot = self.order(&self.root)?;
        let order = &root_snapshot.names;
        let wanted: Vec<String> =
            dirs.iter().map(PathBuf::from).filter(|d| self.parent_of(d) == self.root).map(|d| name_of(&d)).collect();
        let picked: Vec<PathBuf> = order.iter().filter(|n| wanted.contains(n)).map(|n| self.root.join(n)).collect();
        let stacks: Vec<&PathBuf> = picked.iter().filter(|p| p.join(STACK_FILE).is_file()).collect();
        let approved: Option<std::collections::HashMap<&Path, &GalleryStackPick>> =
            reviewed.map(|receipts| receipts.iter().map(|receipt| (receipt.stack.path.as_path(), *receipt)).collect());
        if let (Some(receipts), Some(input)) = (&approved, reviewed) {
            let wanted: std::collections::HashSet<&Path> = dirs.iter().map(Path::new).collect();
            if wanted.len() != dirs.len()
                || picked.len() != dirs.len()
                || picked.len() < 2
                || !picked.iter().all(|p| wanted.contains(p.as_path()))
                || receipts.len() != input.len()
                || receipts.len() != stacks.len()
                || !stacks.iter().all(|p| receipts.contains_key(p.as_path()))
            {
                return None;
            }
        }
        let Some(into) = stacks.first().map(|p| (**p).clone()) else {
            let made = self.make_stack_checked(&picked, None, review);
            if review.is_some() && made.as_os_str().is_empty() {
                return None;
            }
            return Some(made.to_string_lossy().into_owned());
        };
        let into_snapshot = self.order(&into)?;
        // Refuse an interrupted source inventory before starting any moves.
        let mut source_orders = std::collections::HashMap::new();
        for p in stacks.into_iter().skip(1) {
            let snapshot = self.order(p)?;
            source_orders.insert((*p).clone(), snapshot);
        }
        // All selected stacks, including the destination, must still have
        // exactly the displayed membership and owners. Keep these very same
        // snapshots for the actual merge, under KEEPING, rather than doing a
        // separate validation followed by a fresh physical scan.
        if let Some(receipts) = &approved
            && (!receipts.get(into.as_path()).is_some_and(|receipt| receipt.matches(&into_snapshot))
                || !source_orders.iter().all(|(path, snapshot)| {
                    receipts.get(path.as_path()).is_some_and(|receipt| receipt.matches(snapshot))
                })
                || root_snapshot.admission.still_matches(order, None).is_err())
        {
            return None;
        }
        // Check every selected original row again after the actual source and
        // target order snapshots, before any physical move or pruning.
        if review.is_some_and(|review| !(review.all)()) {
            return None;
        }
        // each moved whole or left where it is (a folder of that name there already, or a move
        // that failed): nothing is lost either way
        let review_refused = std::cell::Cell::new(false);
        let moved_any = std::cell::Cell::new(false);
        let refuse_move = || {
            if review.is_some() {
                review_refused.set(true);
            }
            false
        };
        let take_in = |from: &Path| {
            if review.is_some_and(|review| !(review.member)(from) || !(review.target)(&into)) {
                return refuse_move();
            }
            if root_snapshot.admission.verify().is_err() || into_snapshot.admission.verify().is_err() {
                return refuse_move();
            }
            let Ok(source) = GalleryMoveSource::capture(self, from) else {
                return refuse_move();
            };
            if let Some(receipts) = &approved
                && source.parent.pin.path != self.root
                && !receipts.get(source.parent.pin.path.as_path()).is_some_and(|receipt| receipt.owns_source(&source))
            {
                return refuse_move();
            }
            if review.is_some_and(|review| !(review.member)(from) || !(review.target)(&into)) {
                return refuse_move();
            }
            let moved = !source.stack && source.move_into(&into_snapshot.admission).is_ok();
            if moved {
                moved_any.set(true);
                true
            } else {
                refuse_move()
            }
        };
        let mut inside: Vec<String> = Vec::new();
        for p in &picked {
            if *p == into {
                inside.extend(into_snapshot.names.iter().cloned());
            } else if let Some(source) = source_orders.remove(p) {
                inside.extend(
                    source
                        .names
                        .iter()
                        .filter(|name| source.admission.verify().is_ok() && take_in(&p.join(name)))
                        .cloned(),
                );
                drop(source);
                // Emptied by this explicit move: prune only the same reviewed
                // title owner, never a newly substituted empty stack.
                if review.is_some_and(|review| !(review.target)(p) || !(review.target)(&into)) {
                    review_refused.set(true);
                } else if !review_refused.get() && self.prune_empty_stack(p) {
                    moved_any.set(true);
                }
            } else if take_in(p) {
                inside.push(name_of(p));
            }
        }
        if review.is_some_and(|review| !(review.target)(&into)) {
            review_refused.set(true);
        }
        // A late refused receipt before any actual move/prune is still a
        // refusal, not authority to rewrite either Gallery order.
        if review_refused.get() && !moved_any.get() {
            return None;
        }
        if review_refused.get() {
            log::warn!("reviewed stack source changed after a partial merge; keeping actual completed moves");
        }
        if review.is_none_or(|review| (review.target)(&into)) {
            into_snapshot.commit(&inside, None);
        }
        // where the first picked was, the others out of the gallery's order
        let gone = |n: &String| picked.iter().any(|p| name_of(p) == *n && *p != into && !p.exists());
        let at = picked.first().and_then(|f| order.iter().position(|n| *n == name_of(f))).unwrap_or(0);
        let to = order.iter().take(at).filter(|n| !picked.iter().any(|p| name_of(p) == **n)).count();
        let rest: Vec<String> = order.iter().filter(|n| !gone(n)).cloned().collect();
        root_snapshot.commit(&moved(&rest, &name_of(&into), to as i64), None);
        Some(into.to_string_lossy().into_owned())
    }
}

// A short-lived native observation of an exact published artwork, not just its reusable name.
// Retain the regular document's open identity too: replacing artwork.json inside the same
// directory is not authority to reveal another document. No delete-sharing denial is retained.
struct GalleryArtworkMarker {
    file: fs::File,
    stamp: DuplicateStamp,
    #[cfg(windows)]
    identity: same_file::Handle,
}

impl GalleryArtworkMarker {
    fn capture(dir: &DuplicateDir) -> std::io::Result<Self> {
        dir.verify()?;
        let path = dir.path.join(ARTWORK_FILE);
        let stamp = DuplicateStamp::read(&path)?;
        if stamp.directory {
            return Err(duplicate_error("published artwork marker is not a regular file")); // i18n: literal — internal custody diagnostic
        }
        let file: fs::File = {
            #[cfg(unix)]
            {
                use rustix::fs::{Mode, OFlags, openat};
                fs::File::from(openat(
                    &dir._file,
                    ARTWORK_FILE,
                    OFlags::RDONLY | OFlags::NONBLOCK | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                    Mode::empty(),
                )?)
            }
            #[cfg(windows)]
            {
                use std::os::windows::fs::OpenOptionsExt as _;
                fs::File::options().read(true).custom_flags(0x0020_0000).open(&path)?
            }
            #[cfg(not(any(unix, windows)))]
            return Err(duplicate_error("published artwork marker identity unavailable")); // i18n: literal — internal custody diagnostic
        };
        let marker = Self {
            #[cfg(windows)]
            identity: same_file::Handle::from_file(file.try_clone()?)?,
            file,
            stamp,
        };
        marker.verify_at(&path)?;
        dir.verify()?;
        Ok(marker)
    }

    fn verify_at(&self, path: &Path) -> std::io::Result<()> {
        if DuplicateStamp::from(self.file.metadata()?)? != self.stamp || DuplicateStamp::read(path)? != self.stamp {
            return Err(duplicate_error("published artwork marker changed")); // i18n: literal — internal custody diagnostic
        }
        #[cfg(windows)]
        if same_file::Handle::from_path(path)? != self.identity {
            return Err(duplicate_error("published artwork marker changed")); // i18n: literal — internal custody diagnostic
        }
        Ok(())
    }
}

/// A native Restore confirmation for the actual current artwork and its retained earlier
/// version. Both document markers and both directory owners must still match the offer.
/// This is not a whole-tree digest or a promise against an arbitrary external filesystem race.
pub struct GalleryRestoreReceipt {
    current: GalleryArtworkReceipt,
    previous: DuplicateDir,
    marker: GalleryArtworkMarker,
    kept: crate::previous::KeptVersion,
}

impl GalleryRestoreReceipt {
    pub fn path(&self) -> &str {
        self.current.path()
    }

    /// Historical native accessor. For display use info(), whose date is optional.
    /// Zero is the old compatibility sentinel, not a date to format.
    pub fn kept_ms(&self) -> u64 {
        self.kept.info.kept_ms.unwrap_or(0)
    }

    pub fn info(&self) -> crate::PreviousVersionInfo {
        self.kept.info
    }

    fn previous_current(&self) -> bool {
        !crate::project::being_saved(&self.current.member.path)
            && self.previous.path == self.current.member.path.join(crate::previous::FOLDER)
            && self.previous.verify().is_ok()
            && self.marker.verify_at(&self.previous.path.join(ARTWORK_FILE)).is_ok()
            && crate::previous::kept(&self.current.member.path).is_some_and(|kept| kept == self.kept)
            && self.previous.verify().is_ok()
    }

    fn still_current(&self, store: &ArtworkStore) -> bool {
        self.current.still_current(store) && self.previous_current() && self.current.still_current(store)
    }

    // Making an earlier copy, unlike restoring, doesn't replace the
    // current document. Its title can be renamed in the same actual
    // directory, but a different directory or a different kept version
    // is never the earlier version selected in the original question.
    fn earlier_copy_owner_current(&self, store: &ArtworkStore) -> bool {
        self.current.location_current(store) && self.previous_current() && self.current.location_current(store)
    }

    /// Actual current title of the originally reviewed location and kept
    /// version. This deliberately does not promise the current document
    /// revision is unchanged; the copy only reads the reviewed earlier one.
    pub fn earlier_copy_artwork(&self, store: &ArtworkStore) -> Option<GalleryArtwork> {
        let _keeping = keeping();
        if !self.earlier_copy_owner_current(store) {
            return None;
        }
        let artwork = store.published_artwork_at(self.path())?;
        self.earlier_copy_owner_current(store).then_some(artwork)
    }

    /// The current artwork named by the same held receipt used for the confirmation.
    pub fn artwork(&self, store: &ArtworkStore) -> Option<GalleryArtwork> {
        let _keeping = keeping();
        if !self.still_current(store) {
            return None;
        }
        let artwork = self.current.artwork(store)?;
        self.still_current(store).then_some(artwork)
    }
}

/// An explicit mobile opening holds the published directory and actual saved
/// document marker, including across an interrupted-opening confirmation.
#[derive(uniffi::Object)]
pub struct GalleryMobileOpen {
    source: GalleryArtworkReceipt,
    shown: GalleryArtwork,
    used: std::sync::atomic::AtomicBool,
}

#[uniffi::export]
impl GalleryMobileOpen {
    pub fn artwork(&self) -> GalleryArtwork {
        self.shown.clone()
    }
}

/// A private, lazy, read-only-source copy for an external mobile drag.
/// The outer journal owns cleanup; the inner artwork contains no copy marker.
#[derive(uniffi::Object)]
pub struct GalleryDragExportSnapshot {
    stage: Option<DuplicateStage>,
    source: DuplicateDir,
}

#[uniffi::export]
impl GalleryDragExportSnapshot {
    pub fn path(&self) -> Option<String> {
        self.stage.as_ref()?.verify().ok()?;
        self.source.verify().ok()?;
        Some(self.source.path.to_string_lossy().into_owned())
    }
}

impl Drop for GalleryDragExportSnapshot {
    fn drop(&mut self) {
        if let Some(stage) = self.stage.take() {
            stage.discard();
        }
    }
}

impl GalleryMobileOpen {
    fn current(&self, store: &ArtworkStore) -> bool {
        store.maintain_lists
            && self.source.still_current(store)
            && !crate::project::being_saved(Path::new(self.source.path()))
            && self.source.still_current(store)
    }

    fn read_document(&self, store: &ArtworkStore) -> Result<String, crate::MobileError> {
        use std::io::{Read, Seek, SeekFrom};
        if !self.current(store) {
            return Err(crate::MobileError::File { reason: crate::tr("This artwork can't be opened.").to_owned() });
        }
        // Read the already held document, not a fresh pathname open.
        let read = || -> std::io::Result<String> {
            let mut file = self.source.marker.file.try_clone()?;
            file.seek(SeekFrom::Start(0))?;
            let mut text = String::new();
            file.read_to_string(&mut text)?;
            Ok(text)
        };
        read().map_err(|err| crate::project::file_error(crate::message!("reading the artwork"), err))
    }
}

#[cfg(test)]
pub(crate) mod mobile_open_hook {
    use std::{cell::RefCell, path::Path};
    type Hook = Box<dyn FnOnce(&Path)>;
    thread_local! {
        static AFTER_HEADER: RefCell<Option<Hook>> = RefCell::new(None);
    }

    pub(crate) fn after_header(dir: &Path) {
        if let Some(callback) = AFTER_HEADER.with(|slot| slot.borrow_mut().take()) {
            callback(dir);
        }
    }

    pub(super) fn with_after_header<T>(hook: Hook, run: impl FnOnce() -> T) -> T {
        AFTER_HEADER.with(|slot| {
            assert!(slot.borrow_mut().replace(hook).is_none());
        });
        let result = run();
        AFTER_HEADER.with(|slot| assert!(slot.borrow_mut().take().is_none()));
        result
    }
}

/// The actual offered earlier copy on mobile, not a pathname plus digest
/// that could later be associated with different byte-identical folders.
#[derive(uniffi::Object)]
pub struct GalleryMobileEarlierCopy {
    source: GalleryRestoreReceipt,
    offered: crate::EarlierCopyOffer,
    used: std::sync::atomic::AtomicBool,
}

#[uniffi::export]
impl GalleryMobileEarlierCopy {
    pub fn offer(&self) -> crate::EarlierCopyOffer {
        self.offered.clone()
    }
}

/// Restore refusal happens before the existing in-place swap is attempted. A swap failure
/// is distinct because its historical implementation can be interrupted after starting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GalleryRestoreOutcome {
    Restored,
    Refused,
    Failed,
}

/// Native-only publication proof. Its pins are retained until the caller has
/// completed or dismissed the reveal, not exposed as a mobile pathname token.
pub struct GalleryArtworkReceipt {
    root: DuplicateDir,
    parent: DuplicateDir,
    member: DuplicateDir,
    marker: GalleryArtworkMarker,
    path: String,
}

impl GalleryArtworkReceipt {
    pub fn path(&self) -> &str {
        &self.path
    }

    fn location_current(&self, store: &ArtworkStore) -> bool {
        self.root.path == store.root
            && self.member.path.parent() == Some(self.parent.path.as_path())
            && self.root.verify().is_ok()
            && self.parent.verify().is_ok()
            && self.member.verify().is_ok()
            && store.owns_listing(&self.parent.path)
            && listing_controls(&self.member.path) == Some((true, false))
            && !being_made(&self.member.path)
            && !is_deleted(&self.member.path)
            && !crate::previous::is_version_folder(&name_of(&self.member.path))
    }

    /// Cheap named identity recheck, without recovery, ordering or a document read.
    pub fn still_current(&self, store: &ArtworkStore) -> bool {
        self.location_current(store) && self.marker.verify_at(&self.member.path.join(ARTWORK_FILE)).is_ok()
    }

    /// The actual unchanged document behind this receipt; no path-only title inference.
    pub fn artwork(&self, store: &ArtworkStore) -> Option<GalleryArtwork> {
        let _keeping = keeping();
        if !self.still_current(store) {
            return None;
        }
        let artwork = store.published_artwork_at(&self.path)?;
        self.still_current(store).then_some(artwork)
    }
}

#[cfg(test)]
std::thread_local! {
    static ARTWORK_RENAME_STAGED: std::cell::Cell<Option<Box<dyn FnOnce()>>> = const { std::cell::Cell::new(None) };
}

#[cfg(test)]
fn artwork_rename_staged() {
    if let Some(callback) = ARTWORK_RENAME_STAGED.with(std::cell::Cell::take) {
        callback();
    }
}

impl ArtworkStore {
    /// The exact artwork revision shown when the native title field was opened.
    pub fn capture_artwork_rename(&self, shown: &GalleryArtwork) -> Option<GalleryArtworkReceipt> {
        let receipt = self.capture_published_artwork_receipt(&shown.dir)?;
        (receipt.artwork(self).as_ref() == Some(shown)).then_some(receipt)
    }

    /// Dismiss an untouched title field, or show a successful edit, using the current actual
    /// title of the same directory owner. A later directory at the same path is not this row.
    pub fn artwork_after_rename(&self, offer: &GalleryArtworkReceipt) -> Option<GalleryArtwork> {
        let _keeping = keeping();
        let same_owner = || {
            offer.root.path == self.root
                && offer.member.path.parent() == Some(offer.parent.path.as_path())
                && offer.root.verify().is_ok()
                && offer.parent.verify().is_ok()
                && offer.member.verify().is_ok()
                && self.owns_listing(&offer.parent.path)
        };
        if !same_owner() {
            return None;
        }
        let current = self.published_artwork_at(offer.path())?;
        same_owner().then_some(current)
    }

    /// A Gallery title edit is a saved-artwork edit, not a request to overwrite a live session
    /// or a different revision that happens to occupy the reviewed path.
    pub fn rename_artwork_reviewed(&self, offer: &GalleryArtworkReceipt, name: &str) -> bool {
        self.rename_artwork_checked(offer, name).inspect_err(|e| log::warn!("renaming artwork refused: {e}")).is_ok()
    }

    fn rename_artwork_checked(&self, offer: &GalleryArtworkReceipt, name: &str) -> std::io::Result<()> {
        use std::io::{Seek as _, SeekFrom};
        let path = Path::new(offer.path());
        // Opening lease first, then the existing Gallery mutation lock. Desktop also holds
        // the application's cross-window artwork lease while committing the field.
        crate::folders::unless_in_use(path, || {
            let _keeping = keeping();
            if !offer.still_current(self) || crate::project::being_saved(path) {
                return Err(duplicate_error("artwork title owner or revision changed")); // i18n: literal — internal custody diagnostic
            }
            let root = OrderDirectory::capture(&self.root)?;
            let member = OrderDirectory::capture(path)?;
            let recheck = || -> std::io::Result<()> {
                if !offer.root.same_owner(&root.pin)
                    || !offer.member.same_owner(&member.pin)
                    || !offer.still_current(self)
                    || crate::project::being_saved(path)
                {
                    return Err(duplicate_error("artwork title owner or revision changed")); // i18n: literal — internal custody diagnostic
                }
                root.verify()?;
                member.verify()
            };
            struct Unlock(fs::File);
            impl Drop for Unlock {
                fn drop(&mut self) {
                    let _ = self.0.unlock();
                }
            }
            let _locked = Unlock(root.lock()?);
            recheck()?;
            // Parse the already-held artwork metadata, not a different file read by name.
            let mut source = offer.marker.file.try_clone()?;
            source.seek(SeekFrom::Start(0))?;
            let mut json: serde_json::Value =
                serde_json::from_reader(std::io::BufReader::new(source)).map_err(std::io::Error::other)?;
            recheck()?;
            let o = json.as_object_mut().ok_or_else(|| duplicate_error("artwork metadata is not an object"))?; // i18n: literal — internal custody diagnostic
            let name = name.trim();
            let old = o.get("name").and_then(serde_json::Value::as_str);
            let generated = old.is_some_and(|raw| {
                crate::artwork_title::generated(
                    raw,
                    o.get("generated_untitled_name").and_then(serde_json::Value::as_str),
                )
            });
            if old == Some(name) && !o.contains_key("generated_untitled_name") {
                return Ok(());
            }
            if old != Some(name) || generated {
                let changes = o.get("changes").and_then(serde_json::Value::as_u64).unwrap_or(0);
                o.insert("changes".into(), changes.saturating_add(1).into());
            }
            // Explicit authorship can retire generated-title provenance even for the same raw name.
            o.remove("generated_untitled_name");
            o.insert("name".into(), name.into());
            let bytes = serde_json::to_vec(&json).map_err(std::io::Error::other)?;

            #[cfg(unix)]
            {
                use rustix::fs::{AtFlags, Mode, OFlags, openat, renameat, unlinkat};
                let temp = format!(".artwork-rename-{}.tmp", fresh_name());
                let fd = openat(
                    &member.pin._file,
                    temp.as_str(),
                    OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                    Mode::RUSR | Mode::WUSR,
                )?;
                let file = fs::File::from(fd);
                let write = crate::storage::write_opened(&member.pin.path.join(&temp), &file, &bytes);
                #[cfg(test)]
                artwork_rename_staged();
                let owned = || -> std::io::Result<bool> {
                    Ok(DuplicateStamp::from(file.metadata()?)?
                        == DuplicateStamp::from(member.regular(&temp)?.metadata()?)?)
                };
                let result = write.and_then(|()| recheck()).and_then(|()| {
                    if !owned()? {
                        return Err(duplicate_error("staged artwork title changed")); // i18n: literal — internal custody diagnostic
                    }
                    renameat(&member.pin._file, temp.as_str(), &member.pin._file, ARTWORK_FILE)
                        .map_err(std::io::Error::from)
                });
                if result.is_err() && owned().unwrap_or(false) {
                    let _ = unlinkat(&member.pin._file, temp.as_str(), AtFlags::empty());
                }
                result.map_err(crate::storage::noted)
            }
            #[cfg(windows)]
            {
                use std::io::Write as _;
                let temp = member.pin.path.join(format!(".artwork-rename-{}.tmp", fresh_name()));
                let mut file = crate::storage::create_new(&temp)?;
                let written = file.write_all(&bytes).and_then(|()| file.sync_new(&temp));
                let owned = file.owned_path(&temp)?;
                #[cfg(test)]
                artwork_rename_staged();
                let result = written.and_then(|()| recheck()).and_then(|()| {
                    owned.verify()?;
                    fs::rename(&temp, member.pin.path.join(ARTWORK_FILE))
                });
                if result.is_err() {
                    let _ = owned.remove();
                }
                result.map_err(crate::storage::noted)
            }
            #[cfg(not(any(unix, windows)))]
            Err(duplicate_error("reviewed artwork title publication unavailable")) // i18n: literal — internal custody diagnostic
        })
        .ok_or_else(|| duplicate_error("artwork is open or opening"))? // i18n: literal — internal custody diagnostic
    }
}

// Earlier-copy staging is outside the Gallery sweep and the source artwork.
// A reusable pathname alone is not authority to publish or recursively remove
// an artwork. Keep the freshly reserved directory and its parent identity;
// normal refused copies clean up that exact reservation, while uncertain or
// already published contents are never searched for or removed by this owner.
pub(crate) struct EarlierCopyStage {
    parent: OrderDirectory,
    member: DuplicateDir,
    published: bool,
    retain: std::cell::Cell<bool>,
}

impl EarlierCopyStage {
    fn begin(parent: &Path) -> std::io::Result<Self> {
        let parent = OrderDirectory::capture(parent)?;
        let leaf = format!(".procraft-earlier-{}", fresh_name());
        let path = parent.pin.path.join(&leaf);
        parent.verify()?;
        let result = reserve_earlier_stage(&parent, std::ffi::OsStr::new(&leaf));
        let member = result.inspect_err(|e| {
            // A failed open after successful mkdir is ambiguous. This is
            // intentionally not a recursive cleanup of a guessed path.
            log::warn!("earlier copy stage reservation not admitted at {}: {e}", path.display());
        })?;
        let stage = Self { parent, member, published: false, retain: std::cell::Cell::new(false) };
        stage.verify()?;
        Ok(stage)
    }

    pub(crate) fn path(&self) -> &Path {
        &self.member.path
    }

    pub(crate) fn retain_uncertain(&self, reason: &str) {
        // Even inside our reserved directory, observed unadmitted bytes are
        // not authority to recursively delete that content on refusal.
        if !self.retain.replace(true) {
            log::warn!("earlier copy stage retained at {}: {reason}", self.path().display());
        }
    }

    pub(crate) fn verify(&self) -> std::io::Result<()> {
        if self.published {
            return Err(duplicate_error("earlier copy already published"));
        }
        if self.retain.get() {
            return Err(duplicate_error("earlier copy stage has uncertain contents"));
        }
        self.parent.verify()?;
        self.member.verify()?;
        self.parent.verify()
    }

    fn publish(&mut self, into: &OrderDirectory, name: &std::ffi::OsStr) -> std::io::Result<PathBuf> {
        use std::path::Component::Normal;
        let mut components = Path::new(name).components();
        if !matches!((components.next(), components.next()), (Some(Normal(_)), None)) {
            return Err(duplicate_error("invalid earlier copy destination name"));
        }
        self.verify()?;
        into.verify()?;
        let leaf = self.member.path.file_name().ok_or_else(|| duplicate_error("missing earlier copy name"))?;
        let dest = into.pin.path.join(name);
        // A check that the destination does not exist is not a reservation.
        // Reuse the pinned platform-specific no-replace directory move,
        // with a different destination leaf. No ordinary rename/copy fallback.
        exclusive_gallery_rename(&self.parent, leaf, into, name)?;
        // The old staging name is no longer ours even if subsequent checks
        // fail or another operation immediately creates a directory there.
        self.published = true;
        if let Err(e) = into.verify().and_then(|_| self.member.verify_at(&dest)).and_then(|_| into.verify()) {
            log::warn!(
                "earlier copy moved to {}, but publication identity could not be confirmed; retaining contents: {e}",
                dest.display()
            );
            return Err(e);
        }
        Ok(dest)
    }
}

#[cfg(unix)]
fn reserve_earlier_stage(parent: &OrderDirectory, leaf: &std::ffi::OsStr) -> std::io::Result<DuplicateDir> {
    use rustix::fs::{Mode, OFlags, mkdirat, openat};
    use std::os::unix::fs::MetadataExt as _;
    // Exclusive mkdir, then pin the actual directory without following a
    // substituted link or opening a special file. Keep the usual mkdir/umask
    // permissions, just as for the ordinary Gallery folder.
    mkdirat(&parent.pin._file, leaf, Mode::from_bits_truncate(0o777))?;
    let file = fs::File::from(openat(
        &parent.pin._file,
        leaf,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
        Mode::empty(),
    )?);
    let meta = file.metadata()?;
    if !meta.is_dir() || meta.ino() == 0 {
        return Err(duplicate_error("earlier copy stage identity unavailable"));
    }
    Ok(DuplicateDir { path: parent.pin.path.join(leaf), _file: file, key: (meta.dev(), meta.ino()) })
}

#[cfg(windows)]
fn reserve_earlier_stage(parent: &OrderDirectory, leaf: &std::ffi::OsStr) -> std::io::Result<DuplicateDir> {
    use std::os::windows::fs::{MetadataExt as _, OpenOptionsExt as _};
    let path = parent.pin.path.join(leaf);
    fs::create_dir(&path)?;
    // BACKUP_SEMANTICS | OPEN_REPARSE_POINT; keep the ordinary share-
    // delete access so our own later exclusive directory move can succeed.
    let file = fs::File::options().read(true).custom_flags(0x0220_0000).open(&path)?;
    let meta = file.metadata()?;
    if !meta.is_dir() || meta.file_attributes() & 0x400 != 0 {
        return Err(duplicate_error("earlier copy stage is not a real directory"));
    }
    Ok(DuplicateDir { path, key: same_file::Handle::from_file(file)? })
}

#[cfg(not(any(unix, windows)))]
fn reserve_earlier_stage(_: &OrderDirectory, _: &std::ffi::OsStr) -> std::io::Result<DuplicateDir> {
    Err(duplicate_error("earlier copy stage identity unavailable"))
}

impl Drop for EarlierCopyStage {
    fn drop(&mut self) {
        if self.published || self.retain.get() {
            return;
        }
        // This is an ownership check at the cleanup boundary, not a claim
        // of an atomic compare-and-remove against a hostile same-user writer.
        // On ambiguity leave both the original and any retained stage alone.
        if let Err(e) = self.verify() {
            log::warn!(
                "earlier copy stage ownership changed at {}; leaving uncertain contents alone: {e}",
                self.path().display()
            );
            return;
        }
        if let Err(e) = fs::remove_dir_all(self.path()) {
            log::warn!("earlier copy stage retained at {}: {e}", self.path().display());
        }
    }
}

#[cfg(test)]
mod earlier_copy_hook {
    use std::{cell::RefCell, path::Path};
    type Hook = Box<dyn FnMut(&Path, &Path)>;
    thread_local! { static BEFORE_PUBLISH: RefCell<Option<Hook>> = const { RefCell::new(None) }; }
    pub(super) fn with_before_publish<T>(hook: Hook, run: impl FnOnce() -> T) -> T {
        struct Reset(Option<Hook>);
        impl Drop for Reset {
            fn drop(&mut self) {
                BEFORE_PUBLISH.with(|s| *s.borrow_mut() = self.0.take());
            }
        }
        let old = BEFORE_PUBLISH.with(|s| s.replace(Some(hook)));
        let _reset = Reset(old);
        run()
    }
    pub(super) fn before_publish(stage: &Path, destination: &Path) {
        BEFORE_PUBLISH.with(|s| {
            if let Some(hook) = s.borrow_mut().as_mut() {
                hook(stage, destination);
            }
        });
    }
}

impl ArtworkStore {
    // Exact local Gallery entry (including a real direct stack), with
    // no symlink parent or changed, hidden or foreign folder.
    fn earlier_source(&self, dir: &Path) -> bool {
        let Some(parent) = dir.parent() else { return false };
        let real_dir = |p: &Path| fs::symlink_metadata(p).is_ok_and(|m| m.file_type().is_dir());
        let regular_file = |p: &Path| fs::symlink_metadata(p).is_ok_and(|m| m.file_type().is_file());
        // Only a direct normal child or a normal child of a direct real
        // stack. A lexical ".." can otherwise pass Path::parent checks.
        let local = dir.strip_prefix(&self.root).ok().is_some_and(|relative| {
            use std::path::Component::Normal;
            let mut parts = relative.components();
            match (parts.next(), parts.next(), parts.next()) {
                (Some(Normal(_)), None, None) => parent == self.root.as_path(),
                (Some(Normal(_)), Some(Normal(_)), None) => {
                    parent.parent() == Some(self.root.as_path())
                        && real_dir(parent)
                        && regular_file(&parent.join(STACK_FILE))
                }
                _ => false,
            }
        });
        local
            && real_dir(dir)
            && regular_file(&dir.join(ARTWORK_FILE))
            && !is_deleted(dir)
            && !being_made(dir)
            && !crate::project::being_saved(dir)
            && !crate::previous::is_version_folder(&name_of(dir))
            && read_artwork(dir).is_some()
    }

    fn with_closed_earlier_source<T>(
        &self,
        dir: &Path,
        read: impl FnOnce() -> Result<T, crate::NativeBackupError>,
    ) -> Result<T, crate::NativeBackupError> {
        use crate::NativeBackupError as Error;
        // Source opening lease first, then the established Gallery
        // order/folder lock, same ordering as the existing put_over owner.
        crate::folders::unless_in_use(dir, || {
            let _keeping = keeping();
            if !self.earlier_source(dir) {
                return Err(Error::Invalid("earlier version requires a closed local Gallery artwork".into()));
            }
            read()
        })
        .ok_or_else(|| Error::Invalid("close the artwork before copying its earlier version".into()))?
    }

    /// Capture the current exact published artwork for a native read-only action.
    pub fn capture_published_artwork_receipt(&self, dir: &str) -> Option<GalleryArtworkReceipt> {
        let _keeping = keeping();
        let path = Path::new(dir);
        let parent = path.parent()?;
        use std::path::Component::Normal;
        let mut parts = path.strip_prefix(parent).ok()?.components();
        // Admission before opening any foreign target.
        if !self.owns_listing(parent) || !matches!((parts.next(), parts.next()), (Some(Normal(_)), None)) {
            return None;
        }
        let root = DuplicateDir::capture(&self.root).ok()?;
        let parent = DuplicateDir::capture(parent).ok()?;
        let member = DuplicateDir::capture(path).ok()?;
        let marker = GalleryArtworkMarker::capture(&member).ok()?;
        let receipt = GalleryArtworkReceipt { root, parent, member, marker, path: dir.to_owned() };
        receipt.artwork(self)?;
        Some(receipt)
    }

    /// Capture the currently named Restore offer, rather than authorizing a future version by
    /// a reusable artwork path or the timestamp alone.
    pub fn previous_restore_offer(&self, dir: &str) -> Option<GalleryRestoreReceipt> {
        let _keeping = keeping();
        let path = Path::new(dir);
        if !self.earlier_source(path) {
            return None;
        }
        let current = self.capture_published_artwork_receipt(dir)?;
        let previous = DuplicateDir::capture(&path.join(crate::previous::FOLDER)).ok()?;
        let marker = GalleryArtworkMarker::capture(&previous).ok()?;
        let kept = crate::previous::kept(path)?;
        let offer = GalleryRestoreReceipt { current, previous, marker, kept };
        offer.still_current(self).then_some(offer)
    }

    /// Confirm the exact offered original and earlier markers while holding the actual source
    /// opening lease, then the existing Gallery lock. Do not acquire authority for a later
    /// version merely because it occupies the offered name.
    pub fn restore_previous_version_checked(&self, offer: GalleryRestoreReceipt) -> GalleryRestoreOutcome {
        let dir = PathBuf::from(offer.path());
        crate::folders::unless_in_use(&dir, || {
            let _keeping = keeping();
            if !self.earlier_source(&dir) || !offer.still_current(self) {
                return GalleryRestoreOutcome::Refused;
            }
            // No legitimate session opening or Gallery movement can intervene under these
            // leases. Release read-owned file/dir handles before the legacy renames (Windows).
            drop(offer);
            match crate::previous::restore(&dir) {
                Ok(true) => GalleryRestoreOutcome::Restored,
                Ok(false) => GalleryRestoreOutcome::Refused,
                Err(e) => {
                    log::error!("restoring the artwork's previous version: {e}");
                    GalleryRestoreOutcome::Failed
                }
            }
        })
        .unwrap_or(GalleryRestoreOutcome::Refused)
    }

    /// Describe the exact earlier-copy offer from the same bounded source capture. No second
    /// manifest hash or reread of the reason after the copy bytes were admitted.
    pub fn earlier_copy_review(&self, dir: String) -> Option<crate::EarlierCopyReview> {
        let dir = PathBuf::from(dir);
        self.with_closed_earlier_source(&dir, || {
            crate::project::native_backup::capture_earlier_copy(&dir, None, None)
                .map(|c| crate::EarlierCopyReview { offer: c.offer, info: c.info })
        })
        .ok()
    }

    /// Desktop's original Restore question still owns the source and kept
    /// version when the separate earlier-copy manifest is checked. Capture
    /// no new earlier owner by pathname after a queued operation starts.
    pub fn earlier_copy_review_from_restore(&self, source: &GalleryRestoreReceipt) -> Option<crate::EarlierCopyReview> {
        let dir = Path::new(source.path());
        self.with_closed_earlier_source(dir, || {
            if !source.earlier_copy_owner_current(self) {
                return Err(crate::NativeBackupError::Changed);
            }
            let capture = crate::project::native_backup::capture_earlier_copy(dir, None, None)?;
            if !source.earlier_copy_owner_current(self) {
                return Err(crate::NativeBackupError::Changed);
            }
            Ok(crate::EarlierCopyReview { offer: capture.offer, info: capture.info })
        })
        .ok()
    }

    /// Desktop's already confirmed historical bytes and the original
    /// directory/kept owner survive the actual stage and publication.
    pub fn copy_earlier_version_from_restore(
        &self,
        source: &GalleryRestoreReceipt,
        offer: crate::EarlierCopyOffer,
    ) -> Option<GalleryArtworkReceipt> {
        self.copy_earlier_version_inner(Path::new(source.path()), &offer, Some(source), false)
            .inspect_err(|e| log::warn!("copying a reviewed earlier version: {e}"))
            .ok()
    }

    /// The exact published member, retaining the worker's actual directory and document identity.
    pub fn copy_earlier_version_receipt(
        &self,
        dir: String,
        offer: crate::EarlierCopyOffer,
    ) -> Option<GalleryArtworkReceipt> {
        self.copy_earlier_version_inner(Path::new(&dir), &offer, None, false)
            .inspect_err(|e| log::warn!("copying an earlier version: {e}"))
            .ok()
    }

    fn copy_earlier_version_inner(
        &self,
        dir: &Path,
        offer: &crate::EarlierCopyOffer,
        original: Option<&GalleryRestoreReceipt>,
        exact_current: bool,
    ) -> Result<GalleryArtworkReceipt, crate::NativeBackupError> {
        use crate::NativeBackupError as Error;
        // Desktop may separately reconfirm a renamed current title; the
        // mobile question retires on a changed current document marker.
        let reviewed = || {
            original.is_none_or(|source| {
                Path::new(source.path()) == dir
                    && source.earlier_copy_owner_current(self)
                    && (!exact_current || source.still_current(self))
            })
        };
        if !reviewed() || offer.identity.len() != 64 || !offer.identity.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(Error::Changed);
        }
        let parent = self.root.parent().ok_or_else(|| Error::Invalid("missing local Gallery parent".into()))?;
        let parent = if parent.as_os_str().is_empty() { Path::new(".") } else { parent };
        // Outside the scan/recovery/sweep boundary, yet on the same storage
        // in the normal app. Capture the exact source and its destination
        // container while the source lease is held, not after rendering.
        let mut stage = EarlierCopyStage::begin(parent)?;
        let (root, source, into, capture) = self.with_closed_earlier_source(dir, || {
            if !reviewed() {
                return Err(Error::Changed);
            }
            let root = DuplicateDir::capture(&self.root)?;
            let source = DuplicateDir::capture(dir)?;
            let dest_parent = dir.parent().ok_or_else(|| Error::Invalid("missing original Gallery parent".into()))?;
            let into = OrderDirectory::capture(dest_parent)?;
            root.verify()?;
            source.verify()?;
            into.verify()?;
            stage.verify()?;
            let capture = crate::project::native_backup::capture_earlier_copy(dir, Some(&stage), Some(offer))?;
            if !reviewed() {
                return Err(Error::Changed);
            }
            root.verify()?;
            source.verify()?;
            into.verify()?;
            stage.verify()?;
            Ok((root, source, into, capture))
        })?;
        crate::project::native_backup::verify_earlier_copy(&stage, &capture)?;
        let marker = GalleryArtworkMarker::capture(&stage.member).inspect_err(|_| {
            stage.retain_uncertain("earlier copy document marker could not be held"); // i18n: literal — internal custody diagnostic
        })?;
        let publication = {
            let _keeping = keeping();
            root.verify()?;
            source.verify()?;
            into.verify()?;
            stage.verify()?;
            if !self.earlier_source(dir) || !reviewed() {
                return Err(Error::Changed);
            }
            let name = fresh_name();
            #[cfg(test)]
            earlier_copy_hook::before_publish(stage.path(), &into.pin.path.join(&name));
            // Both the stage owner and original container must still agree
            // immediately before the exclusive move. Resolve collisions at
            // publication, not by a check followed by an ordinary rename.
            root.verify()?;
            source.verify()?;
            if !reviewed() {
                return Err(Error::Changed);
            }
            marker.verify_at(&stage.path().join(ARTWORK_FILE)).inspect_err(|_| {
                stage.retain_uncertain("earlier copy document marker changed before publication"); // i18n: literal — internal custody diagnostic
            })?;
            let dest = stage
                .publish(&into, std::ffi::OsStr::new(&name))
                .map_err(|e| if e.kind() == std::io::ErrorKind::AlreadyExists { Error::Exists } else { e.into() })?;
            if let Err(e) = root.verify().and_then(|_| source.verify()).and_then(|_| into.verify()) {
                log::warn!(
                    "earlier copy published at {} but Gallery identity changed; retaining copy: {e}",
                    dest.display()
                );
                return Err(e.into());
            }
            let member = DuplicateDir::capture(&dest)?;
            if !stage.member.same_directory(&member) {
                return Err(Error::Changed);
            }
            marker.verify_at(&dest.join(ARTWORK_FILE))?;
            if let Some(snapshot) = self.order(&into.pin.path) {
                // Do not position a substituted destination's row in the new order.
                member.verify()?;
                marker.verify_at(&dest.join(ARTWORK_FILE))?;
                let order: Vec<String> = snapshot.names.iter().filter(|n| **n != name_of(&dest)).cloned().collect();
                let place = order.iter().position(|n| *n == name_of(dir)).map_or(0, |i| i + 1);
                snapshot.commit(&moved(&order, &name_of(&dest), place as i64), None);
            }
            let publication = GalleryArtworkReceipt {
                root,
                parent: into.pin,
                member,
                marker,
                path: dest.to_string_lossy().into_owned(),
            };
            if publication.artwork(self).is_none() {
                return Err(Error::Changed);
            }
            publication
        };
        Ok(publication)
    }
}

/// Actual fresh native-backup directory and its dedicated held journal.
/// Keep the Gallery's original root and destination container throughout.
pub(crate) struct NativeRestoreStage {
    root: DuplicateDir,
    parent: DuplicateDir,
    stage: DuplicateStage,
}

fn verify_native_restore_parent(root: &DuplicateDir, parent: &DuplicateDir) -> std::io::Result<()> {
    root.verify()?;
    parent.verify()?;
    if root.path != parent.path
        && (parent.path.parent() != Some(root.path.as_path())
            || listing_controls(&parent.path) != Some((false, true))
            || being_made(&parent.path))
    {
        return Err(duplicate_error("original native restore stack changed")); // i18n: literal — internal custody diagnostic
    }
    Ok(())
}

impl NativeRestoreStage {
    pub(crate) fn path(&self) -> &Path {
        &self.stage.dir.path
    }

    pub(crate) fn verify(&self) -> std::io::Result<()> {
        verify_native_restore_parent(&self.root, &self.parent)?;
        self.stage.verify()?;
        verify_native_restore_parent(&self.root, &self.parent)
    }

    // Native extraction has already reclaimed its exact admitted files
    // and empty subdirectories. We own only this verified journal now,
    // never authority to recursively erase a replacement or unknown entry.
    fn discard_empty(self) -> std::io::Result<()> {
        self.verify()?;
        let mut entries = fs::read_dir(self.path())?;
        match (entries.next(), entries.next()) {
            (Some(Ok(entry)), None)
                if entry.file_name() == std::ffi::OsStr::new(MAKING) && entry.file_type()?.is_file() => {}
            _ => return Err(duplicate_error("restore stage is not empty apart from its journal")), // i18n: literal — internal custody diagnostic
        }
        drop(entries);
        self.verify()?;
        let NativeRestoreStage { root, parent, stage: DuplicateStage { dir, mark, held } } = self;
        drop(held);
        root.verify()?;
        parent.verify()?;
        dir.verify()?;
        mark.remove()?;
        let removed = root
            .verify()
            .and_then(|_| parent.verify())
            .and_then(|_| dir.verify())
            .and_then(|_| fs::remove_dir(&dir.path));
        if let Err(e) = removed {
            // An entry arrived or the nonrecursive removal refused. Only
            // restore our dedicated marker in the same verified directory,
            // and never overwrite any other journal. Leave contents alone.
            if root.verify().is_ok() && parent.verify().is_ok() && dir.verify().is_ok() {
                let path = dir.path.join(MAKING);
                if let Err(keep) = crate::storage::write_new_export_bytes(&path, NATIVE_BACKUP_RESTORE.as_bytes()) {
                    log::warn!("could not keep retained native restore marker: {keep}");
                }
            }
            return Err(e);
        }
        Ok(())
    }
}

/// Separate native saved-project backup admission, not a compatible image
/// or layered-package import. A fresh Gallery import journal is acquired
/// before extraction, and an unknown/stale requested stack is refused.
impl ArtworkStore {
    pub fn restore_native_backup(
        &self,
        archive: &Path,
        folder: Option<String>,
        cancelled: &dyn Fn() -> bool,
        progress: &dyn Fn(f32),
    ) -> Result<(String, crate::NativeBackupReceipt), crate::NativeBackupError> {
        use crate::NativeBackupError as Error;
        let invalid = |s: &str| Error::Invalid(s.to_owned());
        let restoring = {
            let _keeping = keeping();
            let root = fs::canonicalize(&self.root)?;
            let parent = match folder {
                Some(name) => {
                    let path = PathBuf::from(name);
                    if !fs::symlink_metadata(&path)?.file_type().is_dir() {
                        return Err(invalid("requested Gallery stack is not a directory"));
                    }
                    let path = fs::canonicalize(path)?;
                    if path.parent() != Some(root.as_path())
                        || !fs::symlink_metadata(path.join(STACK_FILE)).is_ok_and(|m| m.file_type().is_file())
                    {
                        return Err(invalid("requested Gallery stack is no longer an actual local stack"));
                    }
                    path
                }
                None => root.clone(),
            };
            let root = DuplicateDir::capture(&root)?;
            let parent = DuplicateDir::capture(&parent)?;
            verify_native_restore_parent(&root, &parent)?;
            let stage =
                DuplicateStage::reserve_with_note(&parent.path.join(fresh_name()), NATIVE_BACKUP_RESTORE.as_bytes())?;
            let restoring = NativeRestoreStage { root, parent, stage };
            restoring.verify().inspect_err(|e| {
                log::warn!("native backup reservation refused at {}: {e}", restoring.path().display());
            })?;
            restoring
        };
        let destination = restoring.path().to_path_buf();
        let (result, empty) = crate::project::native_backup::restore_into_new_gallery_folder(
            archive, &restoring, MAKING, cancelled, progress,
        );
        match result {
            Ok(receipt) => {
                // Capture the exact already verified member and document
                // before clearing its actual held journal, never afterwards.
                let kept = (|| -> Result<_, Error> {
                    let _keeping = keeping();
                    restoring.verify()?;
                    let member = DuplicateDir::capture(restoring.path())?;
                    if !restoring.stage.dir.same_owner(&member) {
                        return Err(Error::Changed);
                    }
                    let marker = GalleryArtworkMarker::capture(&member)?;
                    restoring.verify()?;
                    marker.verify_at(&member.path.join(ARTWORK_FILE))?;
                    let NativeRestoreStage { root, parent, stage } = restoring;
                    stage.publish()?;
                    Ok((root, parent, member, marker))
                })()
                .inspect_err(|e| {
                    log::warn!("native backup publication refused at {}: {e}", destination.display());
                })?;
                let (root, parent, member, marker) = kept;
                let verify_publication = || -> Result<(), Error> {
                    let _keeping = keeping();
                    verify_native_restore_parent(&root, &parent)?;
                    member.verify()?;
                    marker.verify_at(&member.path.join(ARTWORK_FILE))?;
                    if being_made(&member.path) {
                        return Err(invalid("restored project retained, but the Gallery could not publish it"));
                    }
                    member.verify()?;
                    verify_native_restore_parent(&root, &parent)?;
                    Ok(())
                };
                verify_publication()?;
                if read_artwork(&member.path).is_none() {
                    return Err(invalid("restored project retained, but the Gallery could not read its header"));
                }
                verify_publication()?;
                // Report completion only after actual publication. An
                // observer at 100% cannot grant authority over a new occupant.
                progress(1.0);
                verify_publication().inspect_err(|e| {
                    log::warn!("native backup completed owner changed at {}: {e}", destination.display());
                })?;
                Ok((member.path.to_string_lossy().into_owned(), receipt))
            }
            Err(e) => {
                let _keeping = keeping();
                if empty {
                    if let Err(clean) = restoring.discard_empty() {
                        log::warn!("native backup cleanup retained at {}: {clean}", destination.display());
                    }
                } else {
                    log::warn!("native backup restore retained uncertain stage at {}", restoring.path().display());
                }
                Err(e)
            }
        }
    }
}

impl ArtworkStore {
    /// Rust-only queued Gallery duplicate. The native host retains its exact
    /// reviewed source receipt and exclusive artwork lease across this call.
    /// Unlike the historical mobile String result, None supplies no verified
    /// successful publication; an already-existing path is not a success receipt.
    pub fn duplicate_reviewed(&self, dir: String, still_reviewed: impl Fn() -> bool) -> Option<String> {
        let (copy, published) = self.duplicate_inner(dir, still_reviewed);
        published.then_some(copy)
    }

    fn duplicate_inner(&self, dir: String, still_reviewed: impl Fn() -> bool) -> (String, bool) {
        let dir = PathBuf::from(dir);
        // Failure still returns a non-created local candidate (the existing API returns String).
        // No raw caller pathname is used as a destination before local source admission.
        let mut copy = self.root.join(fresh_name());
        let prepared = (|| -> std::io::Result<(DuplicatePlan, DuplicateStage)> {
            let _keeping = keeping();
            if !still_reviewed() {
                return Err(duplicate_error("reviewed duplicate source changed")); // i18n: literal — internal source diagnostic
            }
            let plan = DuplicatePlan::capture(self, &dir)?;
            if !still_reviewed() {
                return Err(duplicate_error("reviewed duplicate source changed during admission")); // i18n: literal — internal source diagnostic
            }
            copy = plan.parent().join(fresh_name());
            let stage = DuplicateStage::reserve(&copy)?;
            Ok((plan, stage))
        })();
        let (plan, stage) = match prepared {
            Ok(pair) => pair,
            Err(e) => {
                log::warn!("duplicate not admitted: {e}");
                if !duplicate_missing(&copy) {
                    // A failed reservation may collide or retain an uncertain journal. Never
                    // return that existing path as a new successful-looking destination.
                    return (String::new(), false);
                }
                return (copy.to_string_lossy().into_owned(), false);
            }
        };
        let built = plan.build(&stage);
        // Long streaming copy above is outside the Gallery order lock; Recovery can run meanwhile
        // but must not enter the marked subtree. Publication and placement are short and serialized.
        let _keeping = keeping();
        let publishable = built.and_then(|made| {
            plan.verify()?;
            plan.verify_copy(&stage, &made)?;
            if let Some(stack) = &plan.stack {
                let names: Vec<String> = made.iter().map(|(p, _)| name_of(p)).collect();
                let text: String = names.iter().map(|n| format!("{n}\n")).collect();
                crate::project::write_atomically(&copy.join(ORDER_FILE), |p| {
                    crate::storage::write(p, &text)
                        .map_err(|e| crate::project::file_error(crate::message!("keeping the order"), e))
                })
                .map_err(|e| std::io::Error::other(e.to_string()))?;
                // The stack's name is the LAST file: startup sweep may keep a marked stack
                // with a name file only after all admitted child bytes and their order are present.
                crate::project::write_atomically(&copy.join(STACK_FILE), |p| {
                    crate::storage::write(p, &stack.name)
                        .map_err(|e| crate::project::file_error(crate::message!("naming the stack"), e))
                })
                .map_err(|e| std::io::Error::other(e.to_string()))?;
                crate::project::cut_short::step();
            }
            // The original desktop row is still the authority after the full
            // stream and its independent native copy checks, immediately before
            // clearing the outer publication journal. Never adopt a new saved
            // source solely because the queued path was valid at worker start.
            if !still_reviewed() {
                return Err(duplicate_error("reviewed duplicate source changed before publication")); // i18n: literal — internal source diagnostic
            }
            Ok(())
        });
        if let Err(e) = publishable {
            log::warn!("duplicate refused: {e}");
            stage.discard();
            if !duplicate_missing(&copy) {
                return (String::new(), false);
            }
            return (copy.to_string_lossy().into_owned(), false);
        }
        if let Err(e) = stage.publish() {
            // A whole but still journaled copy remains hidden for the existing startup sweep;
            // do not normalize placement/pretend success or delete uncertain contents.
            log::warn!("duplicate could not be published: {e}");
            return (String::new(), false);
        }
        let at = plan.parent();
        if let Some(snapshot) = self.order(at) {
            let order: Vec<String> = snapshot.names.iter().filter(|n| **n != name_of(&copy)).cloned().collect();
            let place = order.iter().position(|n| *n == name_of(&dir)).map_or(0, |i| i + 1);
            snapshot.commit(&moved(&order, &name_of(&copy), place as i64), None);
        }
        (copy.to_string_lossy().into_owned(), true)
    }
}

#[uniffi::export]
impl ArtworkStore {
    /// The artworks kept in `root` (made if it isn't there). What runs of the app that ended left
    /// that is no artwork is taken away: imports cut short, and new canvases never saved.
    #[uniffi::constructor]
    pub fn open(root: String) -> Arc<ArtworkStore> {
        Self::opened(root, false)
    }

    /// As `open`, but a stack emptied (its artworks deleted or moved out) stays in the gallery,
    /// showing none, until it is deleted itself: the phone app's gallery.
    #[uniffi::constructor]
    pub fn open_keeping_empty_stacks(root: String) -> Arc<ArtworkStore> {
        Self::opened(root, true)
    }

    /// The artworks kept in `root`, read as they are: no sweep, prune, recovery or order write in
    /// a list. For what reads the gallery while the app may have it open (the home screen's widget,
    /// shown again after every save).
    #[uniffi::constructor]
    pub fn for_reading(root: String) -> Arc<ArtworkStore> {
        Arc::new(Self::reading(PathBuf::from(root)))
    }

    pub fn root(&self) -> String {
        self.root.to_string_lossy().into_owned()
    }

    /// What is in `folder` (a real direct stack's, or none for the gallery) in its order. An
    /// explicitly opened Full Gallery may prune a verified empty local stack; a reading store
    /// and an incomplete/foreign listing never maintain it.
    pub fn list(&self, folder: Option<String>) -> Vec<GalleryEntry> {
        let _keeping = self.maintain_lists.then(keeping);
        self.entries(&self.at(folder), self.maintain_lists).0
    }

    /// The same projection and maintenance policy as list, retaining the inventory's status.
    /// A missing stack is admitted only as an absent direct child of the retained Gallery root;
    /// an unowned path, damaged descriptor or failed enumeration is not an empty stack.
    pub fn list_with_status(&self, folder: Option<String>) -> GalleryListStatus {
        let _keeping = self.maintain_lists.then(keeping);
        let at = self.at(folder);
        let direct = at.parent() == Some(self.root.as_path())
            && at.strip_prefix(&self.root).ok().is_some_and(|p| {
                use std::path::Component::Normal;
                let mut parts = p.components();
                matches!((parts.next(), parts.next()), (Some(Normal(_)), None))
            })
            && !is_deleted(&at);
        let root = direct.then(|| DuplicateDir::capture(&self.root).ok()).flatten();
        let stack = direct.then(|| DuplicateDir::capture(&at).ok()).flatten();
        let (mut entries, mut complete) = self.entries(&at, self.maintain_lists);
        let mut empty_stack = false;
        let mut missing_stack = false;
        if let Some(root) = root {
            if root.verify().is_err() || stack.as_ref().is_some_and(|s| s.verify().is_err()) {
                entries.clear();
                complete = false;
            }
            if entries.is_empty() && root.verify().is_ok() {
                // Inventory completeness is not proof that every header was readable. A
                // malformed artwork remains a real child, not permission to close its stack.
                if complete
                    && self.owns_listing(&at)
                    && listing_stack_named(&at)
                    && let Some(stack) = &stack
                {
                    let children = listing_folders(&at);
                    empty_stack = children.complete
                        && children.dirs.is_empty()
                        && stack.verify().is_ok()
                        && root.verify().is_ok();
                }
                if !complete {
                    #[cfg(unix)]
                    let absent = at.file_name().is_some_and(|name| {
                        use rustix::fs::{AtFlags, statat};
                        statat(&root._file, name, AtFlags::SYMLINK_NOFOLLOW)
                            .is_err_and(|e| e == rustix::io::Errno::NOENT)
                    });
                    #[cfg(windows)]
                    let absent = fs::symlink_metadata(&at).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound);
                    #[cfg(not(any(unix, windows)))]
                    let absent = false;
                    missing_stack = absent && root.verify().is_ok();
                }
            }
        }
        GalleryListStatus { entries, complete, empty_stack, missing_stack }
    }

    /// Resolve just this exact published local Gallery member for a mobile
    /// interface handoff. Never scan/prune the root or follow a supplied
    /// foreign, nested, hidden previous-version, or symlink pathname.
    pub fn mobile_artwork_at(&self, dir: String) -> Option<GalleryArtwork> {
        self.capture_published_artwork_receipt(&dir)?.artwork(self)
    }

    /// The handoff's exact local member is captured once, not recovered by
    /// name again when its interrupted-opening question is confirmed.
    pub fn capture_mobile_open_at(&self, dir: String) -> Option<Arc<GalleryMobileOpen>> {
        if !self.maintain_lists {
            return None;
        }
        let source = self.capture_published_artwork_receipt(&dir)?;
        let shown = source.artwork(self)?;
        let review = GalleryMobileOpen { source, shown, used: std::sync::atomic::AtomicBool::new(false) };
        review.current(self).then(|| Arc::new(review))
    }

    /// The visible artwork explicitly tapped, not any replacement of its
    /// displayed title, dimensions, timestamp or generated provenance.
    pub fn capture_mobile_open(&self, shown: GalleryArtwork) -> Option<Arc<GalleryMobileOpen>> {
        let review = self.capture_mobile_open_at(shown.dir.clone())?;
        (review.shown == shown).then_some(review)
    }

    /// One observational recent selection, with the actual receipt retained
    /// as it leaves the worker. Reopening never selects the next newest row.
    pub fn capture_mobile_recent_open(&self) -> Option<Arc<GalleryMobileOpen>> {
        self.capture_mobile_open(self.most_recent()?)
    }

    pub fn mobile_open_current(&self, review: Arc<GalleryMobileOpen>) -> bool {
        let _keeping = keeping();
        review.current(self)
    }

    /// A retained external drag URI may demand several formats, long after
    /// Gallery navigation. Copy the exact originally reviewed closed source
    /// once, only on demand, outside the Gallery. Optional model/history
    /// resources and time-lapse rendering then touch only this private copy.
    pub fn stage_mobile_drag_export(
        &self,
        review: Arc<GalleryMobileOpen>,
        destination: String,
        include_native: bool,
    ) -> Option<Arc<GalleryDragExportSnapshot>> {
        let destination = PathBuf::from(destination);
        let parent = destination.parent()?.canonicalize().ok()?;
        let gallery = self.root.canonicalize().ok()?;
        if parent.starts_with(&gallery) || destination != parent.join(destination.file_name()?) {
            return None;
        }
        let parent = DuplicateDir::capture(&parent).ok()?;
        if !review.current(self) {
            return None;
        }
        // Only a native model archive needs the available previous-version
        // resources its original exporter includes. Ordinary still-image and
        // flat package exports use the current saved project, not its backups.
        // An unreadable kind inventory must not guess flat.
        let source = Path::new(review.source.path());
        let include_versions = include_native && crate::scene3d::gallery_share_model_kind(source).ok()?;
        let plan = DuplicateArtwork::capture_with_versions(source, include_versions).ok()?;
        if !review.current(self) || parent.verify().is_err() {
            return None;
        }
        let stage = DuplicateStage::reserve(&destination).ok()?;
        let child = destination.join("source");
        let copied = (|| -> std::io::Result<DuplicateDir> {
            stage.verify()?;
            fs::create_dir(&child)?;
            plan.copy_to(&child, false)?;
            stage.verify()?;
            parent.verify()?;
            if !review.current(self) {
                return Err(duplicate_error("drag export source changed")); // i18n: literal — internal custody diagnostic
            }
            DuplicateDir::capture(&child)
        })();
        match copied {
            Ok(source) => Some(Arc::new(GalleryDragExportSnapshot { stage: Some(stage), source })),
            Err(err) => {
                log::warn!("drag export snapshot refused: {err}"); // i18n: literal — internal custody diagnostic
                stage.discard();
                None
            }
        }
    }

    /// The actual opened document comes from the retained marker under the
    /// existing Opening registration. One admitted review opens at most once.
    pub fn open_mobile_reviewed(
        &self,
        review: Arc<GalleryMobileOpen>,
    ) -> Result<Arc<crate::CanvasSession>, crate::MobileError> {
        if !self.maintain_lists || review.used.swap(true, std::sync::atomic::Ordering::AcqRel) {
            return Err(crate::MobileError::File { reason: crate::tr("This artwork can't be opened.").to_owned() });
        }
        crate::CanvasSession::open_for_reviewed(
            review.source.path().to_owned(),
            true,
            |_| review.read_document(self),
            || review.current(self),
        )
    }

    /// The published artwork changed last, in the gallery or a stack. Always observational,
    /// even on an opened Gallery store (the widget and the action that opens its artwork).
    pub fn most_recent(&self) -> Option<GalleryArtwork> {
        self.entries(&self.root, false)
            .0
            .into_iter()
            .flat_map(|e| match e {
                GalleryEntry::Artwork { artwork } => vec![artwork],
                GalleryEntry::Stack { artworks, .. } => artworks,
            })
            .max_by_key(|a| a.modified_ms)
    }

    /// Capture the actual root or named direct stack at the user's operation
    /// admission. Unlike the legacy path-only API, none means refusal.
    pub fn capture_new_artwork_destination(&self, folder: Option<String>) -> Option<Arc<GalleryCreationDestination>> {
        self.capture_creation_destination(folder).ok().map(Arc::new)
    }

    /// Reserve exclusively in that very same container. A vanished, damaged
    /// or replaced stack is an error, not permission to fall back to root.
    pub fn reserve_new_artwork(
        &self,
        destination: Arc<GalleryCreationDestination>,
    ) -> Result<String, crate::MobileError> {
        self.reserve_creation_destination(&destination, fresh_name)
            .map(|dir| dir.to_string_lossy().into_owned())
            .map_err(|err| crate::MobileError::File { reason: err.to_string() })
    }

    /// An import keeps the exact fresh child and its marker until publication
    /// or failed cleanup. Unlike the older path-only call, a failure cannot
    /// authorize deletion of a replacement artwork.
    pub fn reserve_new_artwork_for_import(
        &self,
        destination: Arc<GalleryCreationDestination>,
    ) -> Result<Arc<GalleryArtworkReservation>, crate::MobileError> {
        self.reserve_creation_child(&destination, fresh_name)
            .map(|child| {
                Arc::new(GalleryArtworkReservation {
                    destination,
                    child,
                    work: std::sync::Mutex::new(()),
                    used: std::sync::atomic::AtomicBool::new(false),
                    publication: std::sync::OnceLock::new(),
                })
            })
            .map_err(|err| crate::MobileError::File { reason: err.to_string() })
    }

    pub fn reserved_new_artwork_path(&self, reservation: Arc<GalleryArtworkReservation>) -> Option<String> {
        let _work = reservation.work.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let _keeping = keeping();
        reservation.current(self).ok().map(|_| reservation.child.member.path.to_string_lossy().into_owned())
    }

    /// A model decoder on this route must not recursively discard a
    /// pathname on failure. Keep the receipt throughout extraction.
    pub fn unpack_reserved_model_artwork(&self, reservation: Arc<GalleryArtworkReservation>, source: String) -> bool {
        let _work = reservation.work.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if reservation.current(self).is_err() {
            return false;
        }
        if !crate::scene3d::unpack_reviewed_model_artwork(Path::new(&source), &reservation.child.member.path, || {
            reservation.current_marker(self).is_ok()
        }) {
            return false;
        }
        let _keeping = keeping();
        match reservation.publish_archive(self) {
            Ok(()) => true,
            Err(err) => {
                log::warn!("leaving unconfirmed model import alone: {err}");
                false
            }
        }
    }

    /// Legacy native artwork archive, decoded only after its literal document
    /// entry is known to exist. No failed-format recursive cleanup or
    /// fallback over a partially written reservation.
    pub fn unpack_reserved_legacy_artwork(&self, reservation: Arc<GalleryArtworkReservation>, source: String) -> bool {
        let _work = reservation.work.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if reservation.current(self).is_err() {
            return false;
        }
        let Some(zip) = menrva_engine::zip::ZipReader::open(Path::new(&source)) else { return false };
        if !zip.names().any(|n| n == ARTWORK_FILE) {
            return false;
        }
        let (doc, rest): (Vec<_>, Vec<_>) =
            zip.names().filter(|n| artwork_file_entry(n)).partition(|n| *n == ARTWORK_FILE);
        let mut seen = std::collections::HashSet::new();
        if doc.len() != 1 || rest.iter().any(|name| !seen.insert(*name)) {
            return false;
        }
        let wrote = rest.into_iter().chain(doc).try_for_each(|name| -> Result<(), ()> {
            reservation.current_marker(self).map_err(|_| ())?;
            let bytes = zip.read(name).ok_or(())?;
            let to = reservation.child.member.path.join(name);
            to.parent().map_or(Ok(()), fs::create_dir_all).map_err(|_| ())?;
            reservation.current_marker(self).map_err(|_| ())?;
            crate::storage::write_new_export_bytes(&to, &bytes).map_err(|_| ())?;
            crate::project::cut_short::step();
            Ok(())
        });
        if wrote.is_err() {
            return false;
        }
        let _keeping = keeping();
        reservation.publish_archive(self).is_ok()
    }

    /// The decoder succeeded and removed its own first-save marker. Return
    /// the exact published member for a later explicit opening, not an
    /// artwork which subsequently appeared at that pathname.
    pub fn capture_reserved_import_open(
        &self,
        reservation: Arc<GalleryArtworkReservation>,
    ) -> Option<Arc<GalleryMobileOpen>> {
        let _work = reservation.work.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let _keeping = keeping();
        reservation.verify_directory(self).ok()?;
        let member = &reservation.child.member;
        if !matches!(fs::symlink_metadata(member.path.join(UNSAVED)), Err(e) if e.kind() == std::io::ErrorKind::NotFound)
        {
            return None;
        }
        if let Some(review) = reservation.publication.get() {
            return review.current(self).then(|| Arc::clone(review));
        }
        let review = self.capture_mobile_open_at(member.path.to_string_lossy().into_owned())?;
        if !member.same_owner(&review.source.member)
            || !reservation.parent().same_owner(&review.source.parent)
            || !reservation.destination.root.same_owner(&review.source.root)
            || reservation.verify_directory(self).is_err()
            || !matches!(fs::symlink_metadata(member.path.join(UNSAVED)), Err(e) if e.kind() == std::io::ErrorKind::NotFound)
            || !review.current(self)
        {
            return None;
        }
        // The reservation's work lock covers initial capture and subsequent
        // calls. A different manifest in this same child is never a new offer.
        reservation.publication.set(Arc::clone(&review)).ok()?;
        Some(review)
    }

    pub fn discard_new_artwork_reservation(&self, reservation: Arc<GalleryArtworkReservation>) -> bool {
        let _work = reservation.work.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let _keeping = keeping();
        match reservation.discard_empty(self) {
            Ok(()) => true,
            Err(err) => {
                log::warn!("leaving uncertain failed Gallery import alone: {err}");
                false
            }
        }
    }

    /// A new, empty folder for an artwork in `folder` (a stack's, or none for the gallery). A stack
    /// gone meanwhile (emptied, deleted, the app holding on to it) isn't made again without its
    /// name file, which would hide the artwork: it goes in the gallery.
    pub fn new_folder(&self, folder: Option<String>) -> String {
        let _keeping = keeping();
        let at = self.at(folder.filter(|f| Path::new(f).join(STACK_FILE).is_file()));
        let dir = at.join(fresh_name());
        let _ = fs::create_dir_all(&dir);
        // a new canvas's until its first save is in place (see `UNSAVED`); without the note the
        // folder is never taken away unsaved
        if let Err(e) = crate::storage::write(dir.join(UNSAVED), std::process::id().to_string()) {
            log::warn!("noting a new artwork's folder: {e}");
        }
        dir.to_string_lossy().into_owned()
    }

    /// Capture the exact held artwork or aimed named container. Stack
    /// children are not granted any mutation authority by this row receipt.
    pub fn capture_mobile_gallery_drag_row(&self, entry: GalleryEntry) -> Option<Arc<GalleryMobileDragRow>> {
        let _keeping = keeping();
        if !self.maintain_lists {
            return None;
        }
        let source = self.capture_gallery_drag(&entry)?;
        let (artwork, stack_name) = match &entry {
            GalleryEntry::Artwork { artwork } => {
                let receipt = self.capture_published_artwork_receipt(&artwork.dir)?;
                if receipt.artwork(self).as_ref() != Some(artwork) {
                    return None;
                }
                (Some(receipt), None)
            }
            GalleryEntry::Stack { name, .. } => (None, Some(name.clone())),
        };
        let row = GalleryMobileDragRow { source, artwork, stack_name };
        row.current(self).then(|| Arc::new(row))
    }

    pub fn mobile_gallery_drag_row_current(&self, row: Arc<GalleryMobileDragRow>) -> bool {
        let _keeping = keeping();
        row.current(self)
    }

    /// A drop onto the exact card that completed the dwell. The existing
    /// two-artwork stack/insert-at-front native plan retains both owners.
    pub fn put_mobile_gallery_drag_onto(
        &self,
        held: Arc<GalleryMobileDragRow>,
        target: Arc<GalleryMobileDragRow>,
    ) -> bool {
        let all = || held.current(self) && target.current(self);
        let member = |path: &Path| {
            (held.path() == path && held.current(self)) || (target.path() == path && target.current(self))
        };
        self.put_onto_from_drag(&held.source, &target.source, all, member)
    }

    /// Insert at two reviewed visible anchors (rather than a displayed integer
    /// index in an order that can also contain unreadable physical folders).
    /// Only an explicitly sprung exact stack may authorize a different
    /// destination. A zero-anchor spring is permitted solely if the actual
    /// admitted destination has no physical members.
    pub fn move_mobile_gallery_drag(
        &self,
        held: Arc<GalleryMobileDragRow>,
        before: Option<GalleryEntry>,
        after: Option<GalleryEntry>,
        spring: Option<Arc<GalleryMobileDragRow>>,
    ) -> bool {
        let _keeping = keeping();
        if held.source.stack || !held.current(self) {
            return false;
        }
        let into = if let Some(target) = &spring {
            if held.source.parent.path != self.root
                || !target.source.stack
                || !target.source.root.same_owner(&held.source.root)
                || !target.current(self)
            {
                return false;
            }
            target.path()
        } else {
            held.source.parent.path.as_path()
        };
        if before.is_none() && after.is_none() {
            let Some(target) = &spring else { return false };
            let Some(snapshot) = self.order(into) else { return false };
            if !snapshot.names.is_empty()
                || !target.source.member.same_owner(&snapshot.admission.dir().pin)
                || !held.source.root.same_owner(&snapshot.admission.root.pin)
                || snapshot.admission.still_matches(&snapshot.names, None).is_err()
                || !held.current(self)
                || !target.current(self)
            {
                return false;
            }
            let Some(source) = held.source.current(self) else { return false };
            if source.move_into(&snapshot.admission).is_err() {
                return false;
            }
            snapshot.commit(&[name_of(&source.member.path)], None);
            return true; // preserve the existing completed physical move result
        }
        // Capture the exact visible neighbor owners on the release, including
        // their document markers; no lookup of a different current UI row.
        let left = match &before {
            Some(entry) => match self.capture_mobile_gallery_drag_row(entry.clone()) {
                Some(row) => Some(row),
                None => return false,
            },
            None => None,
        };
        let right = match &after {
            Some(entry) => match self.capture_mobile_gallery_drag_row(entry.clone()) {
                Some(row) => Some(row),
                None => return false,
            },
            None => None,
        };
        if left.as_ref().is_some_and(|row| row.path() == held.path())
            || right.as_ref().is_some_and(|row| row.path() == held.path())
        {
            return false;
        }
        let Some(gap) = self.capture_gallery_drop_gap(&into.to_string_lossy(), before.as_ref(), after.as_ref()) else {
            return false;
        };
        let reviewed = || {
            held.current(self)
                && left.as_ref().is_none_or(|row| row.current(self))
                && right.as_ref().is_none_or(|row| row.current(self))
        };
        if let Some(target) = spring.as_ref() {
            self.move_gallery_drag_into_reviewed(&held.source, &gap, &target.source, || {
                target.current(self) && reviewed()
            })
        } else if held.source.parent.same_owner(&gap.into) {
            self.move_gallery_drag_checked(&held.source, Some(&gap), reviewed)
        } else {
            false
        }
    }

    /// Pin the displayed row, including every exact stack member. A partial
    /// projection or a newer physical child is not a valid selection.
    pub fn capture_mobile_gallery_pick(&self, entry: GalleryEntry) -> Option<Arc<GalleryMobilePick>> {
        let _keeping = keeping();
        if !self.maintain_lists {
            return None;
        }
        let source = self.capture_gallery_drag(&entry)?;
        let shown = match &entry {
            GalleryEntry::Artwork { artwork } => std::slice::from_ref(artwork),
            GalleryEntry::Stack { artworks, .. } => artworks,
        };
        let artworks: Option<Vec<_>> = shown
            .iter()
            .map(|artwork| {
                let receipt = self.capture_published_artwork_receipt(&artwork.dir)?;
                (receipt.artwork(self).as_ref() == Some(artwork)).then_some(receipt)
            })
            .collect();
        let stack = match &entry {
            GalleryEntry::Stack { .. } => Some(self.capture_stack_pick(&entry)?),
            GalleryEntry::Artwork { .. } => None,
        };
        let pick = GalleryMobilePick { entry, source, stack, artworks: artworks? };
        pick.current(self).then(|| Arc::new(pick))
    }

    pub fn mobile_gallery_pick_current(&self, pick: Arc<GalleryMobilePick>) -> bool {
        let _keeping = keeping();
        pick.current(self)
    }

    /// One exact chosen artwork of an already admitted share row. Recheck
    /// each actual member immediately before its existing export reader.
    pub fn mobile_gallery_pick_artwork_current(&self, pick: Arc<GalleryMobilePick>, dir: String) -> bool {
        let _keeping = keeping();
        self.maintain_lists && pick.artworks.iter().any(|artwork| artwork.path() == dir && artwork.still_current(self))
    }

    pub fn duplicate_mobile_gallery_pick(&self, pick: Arc<GalleryMobilePick>) -> bool {
        self.duplicate_reviewed(pick.entry.dir().to_owned(), || pick.current(self)).is_some()
    }

    /// Reuse the existing reviewed native merge and its actual admitted
    /// physical snapshots. Do not reconstruct stack membership from strings.
    pub fn stack_mobile_gallery_picks(&self, picks: Vec<Arc<GalleryMobilePick>>) -> bool {
        let _keeping = keeping();
        let all = || picks.iter().all(|pick| pick.current(self));
        if picks.len() < 2 || !all() {
            return false;
        }
        let dirs = picks.iter().map(|pick| pick.entry.dir().to_owned()).collect();
        let stacks: Vec<_> = picks.iter().filter_map(|pick| pick.stack.as_ref()).collect();
        let member = |path: &Path| {
            picks
                .iter()
                .flat_map(|pick| &pick.artworks)
                .any(|receipt| Path::new(receipt.path()) == path && receipt.still_current(self))
        };
        let target =
            |path: &Path| picks.iter().any(|pick| Path::new(pick.entry.dir()) == path && pick.target_current(self));
        self.stack_picked_reviewed_sources(dirs, &stacks, all, member, target).is_some()
    }

    /// Move only the reviewed row into a fresh hidden deletion name. The
    /// normal long removal happens after releasing the Gallery order lock.
    pub fn delete_mobile_gallery_pick(&self, pick: Arc<GalleryMobilePick>) -> bool {
        let gone = self.root.join(format!(".{}{DELETED}", fresh_name()));
        let moved = (|| -> std::io::Result<()> {
            let _keeping = keeping();
            if !pick.current(self) {
                return Err(duplicate_error("reviewed mobile deletion changed")); // i18n: literal — internal custody diagnostic logged on refusal
            }
            let source =
                pick.source.current(self).ok_or_else(|| duplicate_error("reviewed mobile deletion source changed"))?; // i18n: literal — internal custody diagnostic logged on refusal
            let root = OrderDirectory::capture(&self.root)?;
            if !pick.source.root.same_owner(&root.pin) || !pick.current(self) {
                return Err(duplicate_error("reviewed mobile deletion root or members changed")); // i18n: literal — internal custody diagnostic logged on refusal
            }
            let leaf = source.member.path.file_name().ok_or_else(|| duplicate_error("missing deletion source name"))?; // i18n: literal — internal custody diagnostic logged on refusal
            let hidden = gone.file_name().ok_or_else(|| duplicate_error("missing deletion destination name"))?; // i18n: literal — internal custody diagnostic logged on refusal
            exclusive_gallery_rename(&source.parent, leaf, &root, hidden)?;
            source.member.verify_at(&gone)?;
            root.verify()
        })();
        if let Err(err) = moved {
            log::warn!("reviewed mobile deletion refused: {err}");
            return false;
        }
        crate::project::cut_short::step();
        if pick.source.root.verify().is_err() || pick.source.member.verify_at(&gone).is_err() {
            log::warn!("reviewed mobile deletion destination changed; leaving uncertain contents alone");
            return false;
        }
        remove_deleted(&gone);
        true
    }

    /// Deletes the artwork or stack in `dir`, giving back whether it went. It is taken out of sight
    /// in one step first (a name the gallery doesn't list), then removed: one that can't be moved
    /// stays whole, and what is left when the app ends meanwhile goes as the gallery next opens.
    pub fn delete(&self, dir: String) -> bool {
        let path = Path::new(&dir);
        // (in the gallery's own folder, out of a stack too: the one place looked in as it opens)
        let gone = self.root.join(format!(".{}{DELETED}", fresh_name()));
        let moved = {
            let _keeping = keeping();
            fs::rename(path, &gone)
        };
        if let Err(e) = moved {
            if matches!(fs::symlink_metadata(path), Err(e) if e.kind() == std::io::ErrorKind::NotFound) {
                return true;
            }
            log::warn!("not deleted, kept as it was: {dir}: {e}");
            return false;
        }
        crate::project::cut_short::step();
        remove_deleted(&gone);
        true
    }

    /// Deletes each of the artworks and stacks in `dirs` (see [`ArtworkStore::delete`]), going on past
    /// one that can't be: what to tell the person then, once for all of them; none if all went.
    pub fn delete_all(&self, dirs: Vec<String>) -> Option<String> {
        let kept = dirs.into_iter().filter(|dir| !self.delete(dir.clone())).count();
        (kept > 0).then(|| crate::tr("Couldn't be deleted").to_owned())
    }

    /// Takes away the folder `dir`, made for an artwork that didn't come to be (an import that failed
    /// or was cancelled): nobody is told if it can't be, but the log says so.
    pub fn discard(&self, dir: String) {
        self.delete(dir);
    }

    /// Mobile's one-shot question captures the displayed current artwork
    /// and exact kept directory/marker before the bounded manifest review.
    pub fn capture_mobile_earlier_copy(&self, shown: GalleryArtwork) -> Option<Arc<GalleryMobileEarlierCopy>> {
        if !self.maintain_lists {
            return None;
        }
        let source = self.previous_restore_offer(&shown.dir)?;
        if source.artwork(self).as_ref() != Some(&shown) {
            return None;
        }
        let offered = self.earlier_copy_review_from_restore(&source)?.offer;
        if source.artwork(self).as_ref() != Some(&shown) {
            return None;
        }
        Some(Arc::new(GalleryMobileEarlierCopy { source, offered, used: std::sync::atomic::AtomicBool::new(false) }))
    }

    /// Confirm only that native object. A second confirmation cannot copy
    /// again, even if the source still has the same bytes.
    pub fn copy_mobile_earlier_version(&self, review: Arc<GalleryMobileEarlierCopy>) -> bool {
        if !self.maintain_lists || review.used.swap(true, std::sync::atomic::Ordering::AcqRel) {
            return false;
        }
        self.copy_earlier_version_inner(Path::new(review.source.path()), &review.offered, Some(&review.source), true)
            .inspect_err(|err| log::warn!("copying a reviewed mobile earlier version: {err}")) // i18n: literal — internal custody diagnostic
            .is_ok()
    }

    /// Checks the bounded native earlier version, without changing it or
    /// the current artwork. The offer is exact to its copied file bytes.
    pub fn earlier_copy_offer(&self, dir: String) -> Option<crate::EarlierCopyOffer> {
        self.earlier_copy_review(dir).map(|review| review.offer)
    }

    /// Make a separately editable Gallery artwork from the earlier version
    /// offered to the user. No in-place version swap, no deletion or
    /// alteration of the original or its earlier folder.
    pub fn copy_earlier_version(&self, dir: String, offer: crate::EarlierCopyOffer) -> Option<String> {
        self.copy_earlier_version_receipt(dir, offer).map(|published| published.path().to_owned())
    }

    /// The recorded date of a retained earlier version (milliseconds since 1970), if known.
    /// A retained version with no valid recorded timestamp can still be offered for Restore.
    pub fn previous_version_at(&self, dir: String) -> Option<u64> {
        crate::previous::kept(Path::new(&dir)).and_then(|kept| kept.info.kept_ms)
    }

    /// Puts the kept version of the artwork in `dir` back (it mustn't be open), keeping the version
    /// it replaces in its place, so restoring again undoes it. False if none is kept or it couldn't
    /// be put back (the artwork then as it was, or as whole as the storage let it be).
    pub fn restore_previous_version(&self, dir: String) -> bool {
        self.previous_restore_offer(&dir)
            .is_some_and(|offer| self.restore_previous_version_checked(offer) == GalleryRestoreOutcome::Restored)
    }

    /// Duplicate a closed published local artwork, or every readable artwork in the selected
    /// published stack. A fresh strictly-held journal covers all children; the copy only becomes
    /// visible after its complete plan, source and destination have been checked.
    pub fn duplicate(&self, dir: String) -> String {
        self.duplicate_inner(dir, || true).0
    }

    /// The artwork or stack in `dir` moved to `to` (its place in the order without it) in
    /// `into`: the gallery (none) or a stack's folder, by default the one it is in; from a stack
    /// to the gallery, it is taken out of it.
    pub fn move_entry(&self, dir: String, to: i64, into: Option<String>) {
        let _keeping = keeping();
        let dir = PathBuf::from(dir);
        let into = into.map_or_else(|| self.parent_of(&dir), PathBuf::from);
        let Ok(source) = GalleryMoveSource::capture(self, &dir) else {
            return;
        };
        if source.stack && into != self.root {
            return;
        }
        let Some(snapshot) = self.order(&into) else {
            return;
        };
        if let Err(e) = source.move_into(&snapshot.admission) {
            log::warn!("gallery move refused: {e}");
            return;
        }
        snapshot.commit(&moved(&snapshot.names, &name_of(&dir), to), None);
    }

    /// The artwork in `dir` (from the gallery) dropped onto `onto`: an artwork makes a stack with
    /// it there, this one first; a stack takes it in first.
    pub fn put_onto(&self, dir: String, onto: String) {
        let _keeping = keeping();
        let (dir, onto) = (PathBuf::from(dir), PathBuf::from(onto));
        if dir == onto {
            return;
        }
        let Ok(source) = GalleryMoveSource::capture(self, &dir) else {
            return;
        };
        let Ok(target) = GalleryMoveSource::capture(self, &onto) else {
            return;
        };
        if source.stack || source.parent.pin.path != self.root || target.parent.pin.path != self.root {
            return;
        }
        if !target.stack {
            self.make_stack(&[dir, onto.clone()], Some(&onto));
            return;
        }
        let Some(snapshot) = self.order(&onto) else {
            return;
        };
        if target.verify().is_err() {
            return;
        }
        if let Err(e) = source.move_into(&snapshot.admission) {
            log::warn!("gallery stack drop refused: {e}");
            return;
        }
        snapshot.commit(&moved(&snapshot.names, &name_of(&dir), 0), None);
    }

    /// The artwork in `dir` named `name`. The existing mobile-facing signature still performs
    /// an immediate checked local edit; desktop retains the reviewed title receipt while typing.
    pub fn rename(&self, dir: String, name: String) {
        if let Some(offer) = self.capture_published_artwork_receipt(&dir) {
            self.rename_artwork_reviewed(&offer, &name);
        } else {
            log::warn!("artwork rename refused: no current published artwork");
        }
    }

    /// A new stack in the gallery holding the artworks in `dirs` (moved into it), where the first
    /// of them was, in the gallery's order; returns its folder.
    pub fn stack(&self, dirs: Vec<String>) -> String {
        let artworks: Vec<PathBuf> = dirs.into_iter().map(PathBuf::from).collect();
        self.make_stack(&artworks, None).to_string_lossy().into_owned()
    }

    /// The entries in `dirs` (artworks and stacks of the gallery, as Select picks them) put
    /// together in one stack where the first of them was, holding all their artworks in the
    /// gallery's order (a stack's in its own). Stacks never nest, so the first stack picked takes
    /// in the rest and keeps its name; the others go once emptied. With no stack picked it is a
    /// new stack, as `stack` makes. Returns its folder.
    pub fn stack_picked(&self, dirs: Vec<String>) -> String {
        self.stack_picked_inner(dirs, None, None).unwrap_or_default()
    }

    /// The stack in `dir` named `name` ("Stack" if it is empty).
    pub fn rename_stack(&self, dir: String, name: String) {
        // Preserve the UniFFI signature. Current-name clients still use
        // the same checked publication/lock as reviewed desktop edits.
        let _keeping = keeping();
        match self.stack_rename_offer(&dir) {
            Ok(offer) => {
                self.rename_stack_reviewed(&offer, &name);
            }
            Err(e) => log::warn!("renaming stack refused: {e}"),
        }
    }

    /// Looks for artworks the gallery can't show and puts them in a new stack, "Recovered
    /// Artworks", first in the gallery: artworks in a folder that is neither an artwork nor a
    /// stack (a stack that lost its name file) or kept deeper than the gallery looks, and
    /// artworks whose file is gone or unreadable but which keep a whole one from a save cut short.
    /// Returns how many it found.
    pub fn recover_lost_artworks(&self) -> u32 {
        let _keeping = keeping();
        let Ok(root) = DuplicateDir::capture(&self.root) else {
            return 0;
        };
        let visible = || -> Option<std::collections::BTreeSet<PathBuf>> {
            // Deliberately observational: no first-save promotion, marker repair, prune or order
            // write while the inventory is still being discovered.
            let (entries, complete) = self.entries(&self.root, false);
            complete.then(|| {
                entries
                    .into_iter()
                    .flat_map(|e| match e {
                        GalleryEntry::Artwork { artwork } => vec![PathBuf::from(artwork.dir)],
                        GalleryEntry::Stack { artworks, .. } => {
                            artworks.into_iter().map(|a| PathBuf::from(a.dir)).collect()
                        }
                    })
                    .collect()
            })
        };
        let Some(shown) = visible() else {
            return 0;
        };
        let mut inventory = Vec::new();
        let mut lost = Vec::<RecoveryTarget>::new();
        let mut in_place = Vec::<RecoveryTarget>::new();
        let mut unnamed_stacks = Vec::<RecoveryTarget>::new();
        let mut repair_names = std::collections::HashSet::<PathBuf>::new();
        let mut look = vec![(self.root.clone(), 0)];
        while let Some((at, depth)) = look.pop() {
            let Ok(scan) = RecoveryInventory::capture(&at) else {
                return 0;
            };
            for (dir, _) in &scan.children {
                // Kept versions, open canvases, active/uncertain import/copy journals and foreign
                // marker ownership remain excluded, including their descendants.
                if !recovery_owned(&self.root, dir) {
                    continue;
                }
                let mut mend = None;
                let candidate = if shown.contains(dir) {
                    true
                } else {
                    match recovery_candidate(dir) {
                        Ok(Some(RecoveryCandidate::ExistingOrFirstSave)) => true,
                        Ok(Some(RecoveryCandidate::Mend(receipt))) => {
                            mend = Some(receipt);
                            true
                        }
                        Ok(None) => false,
                        Err(_) => return 0,
                    }
                };
                let visible_child_of_unnamed = dir.parent().is_some_and(|p| repair_names.contains(p));
                if !shown.contains(dir) && candidate && !visible_child_of_unnamed {
                    let Ok(mut target) = RecoveryTarget::capture(&self.root, dir) else {
                        return 0;
                    };
                    target.mend = mend;
                    if !target.verify_mend() {
                        return 0;
                    }
                    let Ok(candidate_inventory) = RecoveryInventory::capture(dir) else {
                        return 0;
                    };
                    inventory.push(candidate_inventory);
                    if duplicate_missing(&dir.join(ARTWORK_FILE)) && recovery_visible_location(&self.root, dir) {
                        in_place.push(target);
                    } else {
                        lost.push(target);
                    }
                    continue;
                }
                // Preserve ordinary missing-name repair rather than stealing children from a
                // direct stack that would become visible as soon as its marker is restored.
                if depth == 0 && listing_controls(dir) == Some((false, false)) && !candidate {
                    let Ok(children) = RecoveryInventory::capture(dir) else {
                        return 0;
                    };
                    if children.children.iter().any(|(d, _)| {
                        recovery_owned(&self.root, d)
                            && listing_controls(d).is_some_and(|(artwork, _)| artwork)
                            && read_artwork(d).is_some()
                    }) {
                        let Ok(target) = RecoveryTarget::capture(&self.root, dir) else {
                            return 0;
                        };
                        repair_names.insert(dir.clone());
                        unnamed_stacks.push(target);
                    }
                    inventory.push(children);
                }
                if depth < 2 {
                    look.push((dir.clone(), depth + 1));
                }
            }
            inventory.push(scan);
        }
        // Two completely observational membership projections and complete physical inventories
        // must agree before *any* repair/move or Recovered stack creation. Changed directories and
        // changed parent classification are not evidence that a visible artwork was lost.
        if root.verify().is_err()
            || !inventory.iter().all(RecoveryInventory::verify)
            || visible().as_ref() != Some(&shown)
            || root.verify().is_err()
            || !lost.iter().chain(&in_place).chain(&unnamed_stacks).all(|c| c.verify(&self.root) && c.verify_mend())
        {
            return 0;
        }
        for target in unnamed_stacks {
            if root.verify().is_ok()
                && target.verify(&self.root)
                && let Ok(admitted_root) = OrderDirectory::capture(&self.root)
                && root.same_owner(&admitted_root.pin)
            {
                let _ = stack_lost_its_name(&admitted_root, target.path(), |pin| {
                    target.owned.same_owner(pin) && target.verify(&self.root)
                });
            }
        }
        for target in in_place {
            if root.verify().is_ok()
                && target.verify(&self.root)
                && let Err(e) = mend_artwork(&target)
            {
                log::warn!("recovery repair deferred: {e}");
                return 0;
            }
        }
        if lost.is_empty() {
            return 0;
        }
        let stack = self.root.join(fresh_name());
        // named first: if storage refuses, do not mend or move a lost source.
        if root.verify().is_err() || fs::create_dir(&stack).is_err() {
            return 0;
        }
        let Ok(destination) = DuplicateDir::capture(&stack) else {
            return 0;
        };
        if !write_stack_name(&stack, RECOVERED) {
            if destination.verify().is_ok() {
                let _ = fs::remove_dir(&stack);
            }
            return 0;
        }
        let mut moved_count = 0usize;
        let mut complete = true;
        for a in &lost {
            let source = a.path();
            let into = stack.join(name_of(source));
            if root.verify().is_err()
                || destination.verify().is_err()
                || !a.verify(&self.root)
                || (read_artwork(source).is_some() && recovery_visible_location(&self.root, source))
                || !duplicate_missing(&into)
            {
                continue;
            }
            let mended = match mend_artwork(a) {
                Ok(mended) => mended,
                Err(e) => {
                    log::warn!("recovery repair deferred: {e}");
                    complete = false;
                    break;
                }
            };
            if mended
                && root.verify().is_ok()
                && destination.verify().is_ok()
                && a.verify(&self.root)
                && duplicate_missing(&into)
                && fs::rename(source, into).is_ok()
            {
                moved_count += 1;
            }
        }
        if moved_count == 0 {
            // If still a verified, empty owned stack, the existing nonrecursive prune is safe.
            if destination.verify().is_ok() {
                let _ = self.prune_empty_stack(&stack);
            }
            return 0;
        }
        // first in the gallery, only after a complete recovery. A late
        // read refusal never authorizes normalizing the remaining order.
        if complete && let Some(snapshot) = self.order(&self.root) {
            snapshot.commit(&moved(&snapshot.names, &name_of(&stack), 0), None);
        }
        moved_count as u32
    }

    /// The folders of the artworks kept in the gallery and its stacks that it can't show: their
    /// documents damaged, or saved by a later version in a way this one can't read (see
    /// `unreadable_artwork`). They are kept as they are: never opened, written over or taken away.
    pub fn unreadable(&self) -> Vec<String> {
        self.unreadable_folders().iter().map(|d| d.to_string_lossy().into_owned()).collect()
    }

    /// What to tell the person of the artworks the gallery can't show (see
    /// [`ArtworkStore::unreadable`]), once: none when there are none, or when each was told before
    /// (noted in the gallery's folder, so later runs don't tell them again; one that reads again and
    /// later doesn't is told again). Each is named in the log as it is told.
    pub fn take_unreadable_said(&self) -> Option<String> {
        let _keeping = keeping();
        let unreadable = self.unreadable_folders();
        let mut names: Vec<String> = unreadable
            .iter()
            .map(|d| d.strip_prefix(&self.root).map_or_else(|_| name_of(d), |p| p.to_string_lossy().replace('\\', "/")))
            .collect();
        names.sort();
        let file = self.root.join(UNREADABLE_TOLD);
        let mut told: Vec<String> = fs::read_to_string(&file)
            .map(|t| t.lines().map(str::trim).filter(|l| !l.is_empty()).map(str::to_owned).collect())
            .unwrap_or_default();
        told.sort();
        // The overwhelmingly common unchanged receipt needs neither a
        // write nor a second, potentially quadratic membership walk.
        if names == told {
            return None;
        }
        let text: String = names.iter().map(|n| format!("{n}\n")).collect();
        let kept = crate::project::write_atomically(&file, |p| {
            crate::storage::write(p, &text).map_err(|e| crate::project::file_error("noting what was told", e)) // i18n: literal
        });
        if let Err(e) = kept {
            log::warn!("{e}");
        }
        // A repaired/removed artwork changes the receipt but does not
        // cause another warning. A failed receipt write still reports a
        // newly damaged artwork, exactly as before.
        if !has_untold_unreadable(&names, &told) {
            return None;
        }
        for dir in &unreadable {
            log::warn!("an artwork the gallery can't read, kept as it is: {}", dir.display());
        }
        let folder = if let [one] = unreadable.as_slice() { one.clone() } else { self.root.clone() };
        Some(unreadable_said(unreadable.len(), &folder))
    }
}

impl ArtworkStore {
    /// See [`ArtworkStore::unreadable`]: in the gallery and in its stacks (named or not), by folder.
    fn unreadable_folders(&self) -> Vec<PathBuf> {
        let mut top = folders(&self.root);
        top.sort();
        let mut found = Vec::new();
        for dir in top {
            if !recovery_owned(&self.root, &dir) {
                continue;
            }
            if unreadable_artwork(&dir) {
                found.push(dir);
            } else if read_artwork(&dir).is_none() {
                let mut inside: Vec<PathBuf> = folders(&dir)
                    .into_iter()
                    .filter(|d| recovery_owned(&self.root, d) && unreadable_artwork(d))
                    .collect();
                inside.sort();
                found.extend(inside);
            }
        }
        found
    }
}

/// What a zip file holds, told from its names alone (read from the file's end, so a big artwork
/// isn't read to find out): how Import takes it.
#[derive(uniffi::Enum, Debug, PartialEq, Eq)]
pub enum ZipKind {
    /// A model's artwork, whole.
    ModelArtwork,
    /// Not an archive that can be read.
    NotZip,
    Brushes,
    Swatches,
    /// A model, at `name` in the zip, its files beside it.
    Model {
        name: String,
    },
    /// An artwork file of ours, a layered package, or anything else.
    Other,
}

#[uniffi::export]
pub fn zip_file_kind(path: String) -> ZipKind {
    let Some(names) = menrva_engine::zip::names_in_file(Path::new(&path)) else { return ZipKind::NotZip };
    let names = || names.iter().map(String::as_str);
    if crate::brush_files::brush_names(names()) {
        ZipKind::Brushes
    } else if names().any(|n| n.rsplit('/').next() == Some(menrva_engine::palette::SWATCHES_ENTRY)) {
        ZipKind::Swatches
    } else if crate::scene3d::is_model_artwork(names()) {
        ZipKind::ModelArtwork
    } else if let Some(name) = crate::scene3d::model_name_among(names()) {
        ZipKind::Model { name }
    } else if !crate::brush_files::packed_files(names()).is_empty() {
        // a pack: brush files zipped together
        ZipKind::Brushes
    } else {
        ZipKind::Other
    }
}

/// Whether `name` is one of the files an artwork as one file holds (see [`unpack_artwork_file`]),
/// inside its folder.
fn artwork_file_entry(name: &str) -> bool {
    let inside =
        !name.contains('\\') && !name.contains(':') && name.split('/').all(|p| !p.is_empty() && p != "." && p != "..");
    inside
        && (name == ARTWORK_FILE
            || name == "thumbnail.png"
            || (name.starts_with("layers/") && name.ends_with(".png"))
            || (name.starts_with("timelapse/") && (name.ends_with(".jpg") || name == "timelapse/off"))
            || name == "about/photo.jpg"
            || name == "about/signature.json")
}

// A legacy decoder's actual outputs, not all the entries that happen to
// be in its destination when something fails. Retain directory identities
// and metadata receipts, not an open handle per potentially numerous frame.
struct LegacyImportWrites {
    known: std::collections::HashMap<PathBuf, Arc<DuplicateDir>>,
    created: Vec<(Arc<DuplicateDir>, Arc<DuplicateDir>, std::ffi::OsString)>,
    outputs: Vec<(Arc<DuplicateDir>, std::ffi::OsString, crate::storage::OwnedPath)>,
}

impl LegacyImportWrites {
    fn new() -> Self {
        Self { known: Default::default(), created: Vec::new(), outputs: Vec::new() }
    }

    fn new_directory(parent: &DuplicateDir, leaf: &std::ffi::OsStr) -> std::io::Result<Arc<DuplicateDir>> {
        parent.verify()?;
        let path = parent.path.join(leaf);
        #[cfg(unix)]
        let owner = {
            use rustix::fs::{Mode, OFlags, mkdirat, openat};
            use std::os::unix::fs::MetadataExt as _;
            mkdirat(&parent._file, leaf, Mode::from_bits_truncate(0o777))
                .map_err(|e| crate::storage::noted(e.into()))?;
            let file = fs::File::from(openat(
                &parent._file,
                leaf,
                OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                Mode::empty(),
            )?);
            let meta = file.metadata()?;
            if !meta.is_dir() || meta.ino() == 0 {
                return Err(duplicate_error("legacy import directory identity unavailable")); // i18n: literal — internal custody diagnostic
            }
            DuplicateDir { path, key: (meta.dev(), meta.ino()), _file: file }
        };
        #[cfg(windows)]
        let owner = {
            fs::create_dir(&path)?;
            DuplicateDir::capture(&path)?
        };
        #[cfg(not(any(unix, windows)))]
        return Err(duplicate_error("legacy import directory identity unavailable")); // i18n: literal — internal custody diagnostic
        #[cfg(any(unix, windows))]
        {
            owner.verify()?;
            parent.verify()?;
            Ok(Arc::new(owner))
        }
    }

    fn parent_for(&mut self, importing: &Importing, name: &Path) -> std::io::Result<Arc<DuplicateDir>> {
        use std::path::Component::Normal;
        let mut parent = importing.dir.clone();
        let parent_path = name.parent().ok_or_else(|| duplicate_error("legacy import has no parent"))?; // i18n: literal — internal custody diagnostic
        for part in parent_path.components() {
            let Normal(leaf) = part else {
                return Err(duplicate_error("invalid legacy import path")); // i18n: literal — internal custody diagnostic
            };
            importing.verify()?;
            parent.verify()?;
            let path = parent.path.join(leaf);
            let child = if let Some(child) = self.known.get(&path) {
                child.verify()?;
                child.clone()
            } else {
                let child = Self::new_directory(&parent, leaf)?;
                self.known.insert(path, child.clone());
                self.created.push((parent.clone(), child.clone(), leaf.to_owned()));
                child
            };
            parent = child;
        }
        Ok(parent)
    }

    fn write(&mut self, importing: &Importing, name: &Path, bytes: &[u8]) -> std::io::Result<()> {
        use std::io::Write as _;
        let parent = self.parent_for(importing, name)?;
        let leaf = name.file_name().ok_or_else(|| duplicate_error("legacy import has no leaf"))?.to_owned(); // i18n: literal — internal custody diagnostic
        let path = parent.path.join(&leaf);
        importing.verify()?;
        parent.verify()?;
        #[cfg(unix)]
        let file = {
            use rustix::fs::{Mode, OFlags, openat};
            fs::File::from(
                openat(
                    &parent._file,
                    leaf.as_os_str(),
                    OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                    Mode::from_bits_truncate(0o666),
                )
                .map_err(|e| crate::storage::noted(e.into()))?,
            )
        };
        #[cfg(windows)]
        let file = {
            use std::os::windows::fs::OpenOptionsExt as _;
            fs::File::options()
                .write(true)
                .create_new(true)
                .custom_flags(0x0020_0000)
                .open(&path)
                .map_err(crate::storage::noted)?
        };
        #[cfg(not(any(unix, windows)))]
        return Err(duplicate_error("legacy import file identity unavailable")); // i18n: literal — internal custody diagnostic
        #[cfg(any(unix, windows))]
        {
            let mut writer = crate::storage::File::from_exclusive_open(file, &path);
            let result = writer.write_all(bytes).and_then(|_| writer.sync_new(&path));
            let owner = writer.owned_path(&path)?;
            self.outputs.push((parent.clone(), leaf, owner));
            result?;
            self.outputs.last().ok_or(std::io::ErrorKind::InvalidData)?.2.verify()?;
            parent.verify()?;
            importing.verify()
        }
    }

    fn rollback(self, importing: &Importing) {
        // Interruption itself is recovered by the held import journal.
        // Ordinary refusal can reclaim only the unchanged opened outputs
        // and the empty child directories this writer actually created.
        for (parent, leaf, owner) in self.outputs.into_iter().rev() {
            if importing.verify().is_err() || parent.verify().is_err() {
                continue;
            }
            #[cfg(unix)]
            let removed = owner.remove_relative(&parent._file, &leaf);
            #[cfg(windows)]
            let removed = owner.remove();
            #[cfg(any(unix, windows))]
            if let Err(e) = removed {
                log::warn!("legacy import retained uncertain output: {e}");
            }
        }
        for (parent, child, leaf) in self.created.into_iter().rev() {
            if importing.verify().is_err() || parent.verify().is_err() || child.verify().is_err() {
                continue;
            }
            #[cfg(unix)]
            {
                use rustix::fs::{AtFlags, unlinkat};
                let _ = unlinkat(&parent._file, leaf.as_os_str(), AtFlags::REMOVEDIR);
            }
            #[cfg(windows)]
            let _ = fs::remove_dir(&child.path);
        }
    }
}

/// An artwork as one file, as early versions of the app shared it (its folder: the document, every
/// layer, the thumbnail and the time-lapse, in a zip at `path`), unzipped into the empty folder
/// `dir`: only the files an artwork has are taken, read an entry at a time, none outside the
/// folder. False if it isn't one or couldn't be written; only exact admitted outputs are removed
/// on refusal. Unknown contents survive. Still read; artworks are shared as packages now.
#[uniffi::export]
pub fn unpack_artwork_file(path: String, dir: String) -> bool {
    unpack_artwork_file_with(Path::new(&path), Path::new(&dir), |_| {})
}

fn unpack_artwork_file_with(path: &Path, root: &Path, after_write: impl FnMut(&Path)) -> bool {
    let Some(zip) = menrva_engine::zip::ZipReader::open(path) else { return false };
    if !zip.names().any(|n| n == ARTWORK_FILE) {
        return false;
    }
    let (doc, rest): (Vec<&str>, Vec<&str>) =
        zip.names().filter(|n| artwork_file_entry(n)).partition(|n| *n == ARTWORK_FILE);
    unpack_common_archive(&zip, root, doc, rest, after_write)
}

/// The legacy model entry accepts the same actual model ZIP members as
/// before, but uses the same exact journal and document-last writer as the
/// legacy ordinary artwork. Its arbitrary temporary pathname is not erase authority.
pub(crate) fn unpack_common_model_artwork(path: &Path, root: &Path) -> bool {
    let Some(zip) = menrva_engine::zip::ZipReader::open(path) else { return false };
    if !crate::scene3d::is_model_artwork(zip.names())
        || zip.names().any(|n| matches!(n.split('/').next(), Some(UNSAVED | MAKING | IMPORTING)))
    {
        return false;
    }
    let inside = |name: &str| {
        !name.contains('\\') && !name.contains(':') && name.split('/').all(|p| !p.is_empty() && p != "." && p != "..")
    };
    let (doc, rest): (Vec<_>, Vec<_>) =
        zip.names().filter(|n| !n.ends_with('/') && inside(n)).partition(|n| *n == ARTWORK_FILE);
    unpack_common_archive(&zip, root, doc, rest, |_| {})
}

fn unpack_common_archive(
    zip: &menrva_engine::zip::ZipReader<'_>,
    root: &Path,
    doc: Vec<&str>,
    rest: Vec<&str>,
    mut after_write: impl FnMut(&Path),
) -> bool {
    let mut seen = std::collections::HashSet::new();
    if doc.len() != 1 || rest.iter().any(|name| !seen.insert(*name)) {
        return false;
    }
    // The folder isn't an artwork until it is whole. The document goes
    // last so interrupt recovery keeps only a complete publication.
    let Ok(importing) = Importing::begin(root) else { return false };
    let mut writes = LegacyImportWrites::new();
    let wrote = rest.into_iter().chain(doc).try_for_each(|name| -> std::io::Result<()> {
        let bytes = zip.read(name).ok_or_else(|| duplicate_error("legacy archive entry unreadable"))?; // i18n: literal — internal custody diagnostic
        writes.write(&importing, Path::new(name), &bytes)?;
        after_write(&root.join(name));
        crate::project::cut_short::step();
        Ok(())
    });
    if let Err(err) = wrote {
        log::warn!("legacy artwork import refused: {err}");
        writes.rollback(&importing);
        return false;
    }
    importing.done()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn import_journal_rechecks_original_marker_and_directory_at_every_completion_retry() {
        use std::cell::Cell;
        let root = std::env::temp_dir().join(format!("menrva-import-journal-{}", fresh_name()));
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(root.clone());

        let normal = root.join("normal");
        fs::create_dir_all(&normal).unwrap();
        fs::write(normal.join(UNSAVED), b"original first-save").unwrap();
        let importing = Importing::begin(&normal).unwrap();
        fs::write(normal.join(ARTWORK_FILE), b"saved artwork").unwrap();
        let count = Cell::new(0);
        assert!(importing.done_with(
            |owner| {
                count.set(count.get() + 1);
                if count.get() == 1 {
                    Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied))
                } else {
                    owner.remove_marker()
                }
            },
            |_| {},
        ));
        assert_eq!(count.get(), 2);
        assert!(!normal.join(MAKING).exists() && !normal.join(UNSAVED).exists());
        assert_eq!(fs::read(normal.join(ARTWORK_FILE)).unwrap(), b"saved artwork");

        let replaced = root.join("replaced");
        let importing = Importing::begin(&replaced).unwrap();
        let written = fs::read(replaced.join(MAKING)).unwrap();
        let attempts = Cell::new(0);
        assert!(!importing.done_with(
            |owner| {
                attempts.set(attempts.get() + 1);
                if attempts.get() == 1 {
                    Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied))
                } else {
                    owner.remove_marker()
                }
            },
            |_| {
                fs::rename(replaced.join(MAKING), replaced.join("retired-marker")).unwrap();
                // Same bytes still aren't the original marker.
                fs::write(replaced.join(MAKING), &written).unwrap();
            },
        ));
        assert_eq!(attempts.get(), 1, "replacement was never a removal target");
        assert_eq!(fs::read(replaced.join(MAKING)).unwrap(), written);
        assert_eq!(fs::read(replaced.join("retired-marker")).unwrap(), written);

        let legacy = root.join("legacy");
        let importing = Importing::begin(&legacy).unwrap();
        fs::write(legacy.join(IMPORTING), b"another import").unwrap();
        assert!(!importing.done());
        assert_eq!(fs::read(legacy.join(IMPORTING)).unwrap(), b"another import");
        assert!(legacy.join(MAKING).is_file());

        let changed_unsaved = root.join("changed-first-save");
        fs::create_dir_all(&changed_unsaved).unwrap();
        fs::write(changed_unsaved.join(UNSAVED), b"original").unwrap();
        let importing = Importing::begin(&changed_unsaved).unwrap();
        fs::rename(changed_unsaved.join(UNSAVED), changed_unsaved.join("old-first-save")).unwrap();
        fs::write(changed_unsaved.join(UNSAVED), b"replacement").unwrap();
        assert!(!importing.done());
        assert_eq!(fs::read(changed_unsaved.join(UNSAVED)).unwrap(), b"replacement");
        assert!(changed_unsaved.join(MAKING).is_file());

        #[cfg(unix)]
        {
            let path = root.join("replaced-folder");
            let importing = Importing::begin(&path).unwrap();
            let parked = root.join("original-folder");
            fs::rename(&path, &parked).unwrap();
            fs::create_dir(&path).unwrap();
            fs::write(path.join(MAKING), b"replacement journal").unwrap();
            fs::write(path.join("sentinel"), b"replacement contents").unwrap();
            assert!(!importing.done());
            assert_eq!(fs::read(path.join(MAKING)).unwrap(), b"replacement journal");
            assert_eq!(fs::read(path.join("sentinel")).unwrap(), b"replacement contents");
            assert!(parked.join(MAKING).is_file());
        }

        let collision = root.join("collision");
        fs::create_dir_all(&collision).unwrap();
        fs::write(collision.join(MAKING), b"not ours").unwrap();
        assert!(Importing::begin(&collision).is_err());
        assert_eq!(fs::read(collision.join(MAKING)).unwrap(), b"not ours");
    }

    #[test]
    fn legacy_unpack_rollback_retains_unrelated_and_replaced_contents() {
        let root = std::env::temp_dir().join(format!("menrva-legacy-rollback-{}", fresh_name()));
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(root.clone());
        fs::create_dir_all(&root).unwrap();
        let archive = root.join("fixture.zip");
        let mut zip = menrva_engine::zip::ZipWriter::new();
        zip.add(ARTWORK_FILE, br#"{"name":"Legacy","document":{"width":8,"height":8}}"#);
        zip.add("layers/1.png", b"x");
        fs::write(&archive, zip.finish()).unwrap();

        let failed = root.join("failed");
        fs::create_dir(&failed).unwrap();
        let full = crate::storage::simulated::FullDisk::at(&failed, std::process::id().to_string().len() as u64 + 1);
        assert!(!unpack_artwork_file_with(&archive, &failed, |written| {
            assert!(written.ends_with("layers/1.png"));
            fs::write(failed.join("unknown"), b"unrelated after first write").unwrap();
        }));
        assert!(full.refused() > 0);
        drop(full);
        assert!(!failed.join("layers/1.png").exists());
        assert!(!failed.join(ARTWORK_FILE).exists());
        assert!(!failed.join("layers").exists());
        assert_eq!(fs::read(failed.join("unknown")).unwrap(), b"unrelated after first write");
        assert!(failed.join(MAKING).is_file());

        #[cfg(unix)]
        {
            let target = root.join("target");
            let retired = root.join("retired");
            assert!(!unpack_artwork_file_with(&archive, &target, |written| {
                assert!(written.ends_with("layers/1.png"));
                fs::rename(&target, &retired).unwrap();
                fs::create_dir_all(target.join("layers")).unwrap();
                fs::write(target.join("layers/1.png"), b"replacement layer").unwrap();
                fs::write(target.join("unknown"), b"replacement sentinel").unwrap();
            }));
            assert_eq!(fs::read(retired.join("layers/1.png")).unwrap(), b"x");
            assert_eq!(fs::read(target.join("layers/1.png")).unwrap(), b"replacement layer");
            assert_eq!(fs::read(target.join("unknown")).unwrap(), b"replacement sentinel");
            assert!(!target.join(ARTWORK_FILE).exists());
        }
        let valid = root.join("valid");
        assert!(unpack_artwork_file_with(&archive, &valid, |_| {}));
        assert_eq!(read_artwork(&valid).unwrap().name, "Legacy");
        assert_eq!(fs::read(valid.join("layers/1.png")).unwrap(), b"x");
        assert!(!valid.join(MAKING).exists());
    }

    #[test]
    fn common_model_unpack_uses_journal_document_last_and_only_owned_rollback() {
        let root = std::env::temp_dir().join(format!("menrva-common-model-{}", fresh_name()));
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(root.clone());
        fs::create_dir_all(&root).unwrap();
        let archive = root.join("model.zip");
        let document = br#"{"name":"Model","document":{"width":8,"height":8}}"#;
        let mut zip = menrva_engine::zip::ZipWriter::new();
        // The document comes first in the archive, but must not be visible
        // before even the first model member is fully written.
        zip.add(ARTWORK_FILE, document);
        zip.add("model.obj", b"x");
        fs::write(&archive, zip.finish()).unwrap();
        let failed = root.join("failed");
        fs::create_dir(&failed).unwrap();
        fs::write(failed.join("sentinel"), b"unrelated model contents").unwrap();
        let full = crate::storage::simulated::FullDisk::at(&failed, std::process::id().to_string().len() as u64 + 1);
        assert!(!crate::scene3d::unpack_model_artwork(
            archive.to_string_lossy().into_owned(),
            failed.to_string_lossy().into_owned()
        ));
        assert!(full.refused() > 0);
        drop(full);
        assert_eq!(fs::read(failed.join("sentinel")).unwrap(), b"unrelated model contents");
        assert!(!failed.join(ARTWORK_FILE).exists());
        assert!(!failed.join("model.obj").exists());
        assert!(failed.join(MAKING).is_file());
        let valid = root.join("valid");
        assert!(crate::scene3d::unpack_model_artwork(
            archive.to_string_lossy().into_owned(),
            valid.to_string_lossy().into_owned()
        ));
        assert_eq!(fs::read(valid.join(ARTWORK_FILE)).unwrap(), document);
        assert_eq!(fs::read(valid.join("model.obj")).unwrap(), b"x");
        assert!(!valid.join(MAKING).exists());
    }

    #[test]
    fn an_artwork_file_unzips_only_an_artworks_files() {
        let dir = std::env::temp_dir().join(format!("procraft-artwork-file-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let file = |name: &str, entries: &[(&str, &str)]| {
            let mut w = menrva_engine::zip::ZipWriter::new();
            for (n, b) in entries {
                w.add(n, b.as_bytes());
            }
            let path = dir.join(name);
            fs::write(&path, w.finish()).unwrap();
            path.to_string_lossy().into_owned()
        };
        let old = file(
            "old.zip",
            &[
                ("artwork.json", "{}"),
                ("layers/1.png", "one"),
                ("layers/2.png", "two"),
                ("thumbnail.png", "thumb"),
                ("timelapse/0001.jpg", "frame"),
                ("../escaped.png", "no"),
                ("layers/../../up.png", "no"),
                ("notes.txt", "no"),
            ],
        );
        let into = dir.join("artwork");
        fs::create_dir_all(&into).unwrap();
        assert!(unpack_artwork_file(old, into.to_string_lossy().into_owned()));
        let mut kept: Vec<String> = Vec::new();
        for sub in ["", "layers", "timelapse"] {
            for e in fs::read_dir(into.join(sub)).unwrap().flatten() {
                if e.path().is_file() {
                    kept.push(format!("{sub}/{}", e.file_name().to_string_lossy()));
                }
            }
        }
        kept.sort();
        assert_eq!(kept, ["/artwork.json", "/thumbnail.png", "layers/1.png", "layers/2.png", "timelapse/0001.jpg"]);
        assert_eq!(fs::read(into.join("layers/2.png")).unwrap(), b"two");
        assert!(!dir.join("escaped.png").exists() && !dir.join("up.png").exists());
        // a package, or any other zip, isn't one: nothing written
        let package = file("package.zip", &[("Document.archive", "x"), ("1A2B/Chunk.lz4", "x")]);
        let empty = dir.join("empty");
        fs::create_dir_all(&empty).unwrap();
        assert!(!unpack_artwork_file(package, empty.to_string_lossy().into_owned()));
        assert_eq!(fs::read_dir(&empty).unwrap().count(), 0);
        assert!(!unpack_artwork_file(
            dir.join("missing.zip").to_string_lossy().into_owned(),
            empty.to_string_lossy().into_owned()
        ));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_zip_file_is_told_by_its_names() {
        let dir = std::env::temp_dir().join(format!("procraft-zip-kind-{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let zip = |file: &str, entries: &[&str]| {
            let mut w = menrva_engine::zip::ZipWriter::new();
            for e in entries {
                w.add(e, b"x");
            }
            let path = dir.join(file);
            fs::write(&path, w.finish()).unwrap();
            zip_file_kind(path.to_string_lossy().into_owned())
        };
        let kinds = [
            zip("set.zip", &["brushset.plist", "a/Brush.archive"]),
            zip("one.zip", &["b/Brush.archive", "b/Shape.png"]),
            zip("colours.zip", &["Swatches.json"]),
            zip("model.zip", &["__MACOSX/._chair.obj", "chair/chair.obj", "chair/chair.mtl"]),
            zip("art.zip", &["Document.archive", "chair.obj", "QuickLook/Thumbnail.png"]),
            zip("other.zip", &["notes.txt"]),
            zip("pack.zip", &["Read me.txt", "Inks/", "Inks/Dry.BRUSHSET", "Inks/Wet.abr"]),
            zip("marks.zip", &["__MACOSX/Inks/._Dry.brushset", "Inks/.hidden.brush", "Dry.brushset.txt"]),
            zip("art-with-brushes.zip", &["Document.archive", "Dry.brushset"]),
        ];
        fs::write(dir.join("plain.zip"), b"PK not really").unwrap();
        let plain = zip_file_kind(dir.join("plain.zip").to_string_lossy().into_owned());
        let _ = fs::remove_dir_all(&dir);
        assert_eq!(
            kinds,
            [
                ZipKind::Brushes,
                ZipKind::Brushes,
                ZipKind::Swatches,
                ZipKind::Model { name: "chair/chair.obj".to_owned() },
                ZipKind::Other,
                ZipKind::Other,
                ZipKind::Brushes,
                ZipKind::Other,
                ZipKind::Other,
            ]
        );
        assert_eq!(plain, ZipKind::NotZip);
    }

    fn names(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| (*s).to_owned()).collect()
    }

    fn present(v: &[(&str, i64)]) -> Vec<(String, i64)> {
        v.iter().map(|(n, t)| ((*n).to_owned(), *t)).collect()
    }

    #[test]
    fn with_no_order_yet_the_newest_come_first() {
        assert_eq!(arrange(&present(&[("a", 10), ("b", 30), ("c", 20)]), &[]), names(&["b", "c", "a"]));
    }

    #[test]
    fn a_changed_artwork_keeps_its_place_and_a_new_one_goes_first() {
        // "a" was changed last, but it was placed already; "d" is new
        let now = present(&[("a", 99), ("b", 30), ("c", 20), ("d", 50)]);
        assert_eq!(arrange(&now, &names(&["c", "a", "b"])), names(&["d", "c", "a", "b"]));
    }

    #[test]
    fn gone_folders_and_repeats_leave_the_order() {
        let now = present(&[("a", 1), ("b", 2)]);
        assert_eq!(arrange(&now, &names(&["b", "x", "a", "b"])), names(&["b", "a"]));
    }

    #[test]
    fn indexed_gallery_order_matches_the_previous_algorithm_including_ties_and_repeats() {
        fn old(present: &[(String, i64)], saved: &[String]) -> Vec<String> {
            let mut placed = Vec::new();
            for name in saved {
                if present.iter().any(|(p, _)| p == name) && !placed.contains(name) {
                    placed.push(name.clone());
                }
            }
            let mut new: Vec<_> = present.iter().filter(|(p, _)| !placed.contains(p)).collect();
            new.sort_by_key(|p| std::cmp::Reverse(p.1));
            new.into_iter().map(|(p, _)| p.clone()).chain(placed).collect()
        }
        let mut rng = 19u64;
        let mut next = || {
            rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1);
            (rng >> 32) as usize
        };
        for n in 0..250 {
            let many = next() % 150;
            let present: Vec<_> = (0..many).map(|_| (format!("n{}", next() % 110), (next() % 11) as i64 - 5)).collect();
            let saved: Vec<_> = (0..n).map(|_| format!("n{}", next() % 150)).collect();
            assert_eq!(arrange(&present, &saved), old(&present, &saved), "case {n}");
        }
        // Large already-arranged galleries perform membership indexing,
        // not N full walks. New unseen documents first by descending
        // time, then precisely the existing order, including repeats and
        // absent (never shown) names; no timing-dependent assertion.
        let present: Vec<_> = (0..25_000).map(|i| (format!("artwork-{i}"), i as i64)).collect();
        let mut saved: Vec<_> = (0..24_000).rev().map(|i| format!("artwork-{i}")).collect();
        saved.extend(["missing".to_owned(), "artwork-0".to_owned(), "artwork-1".to_owned()]);
        assert_eq!(arrange(&present, &saved), (0..25_000).rev().map(|i| format!("artwork-{i}")).collect::<Vec<_>>());
    }

    #[test]
    fn lazy_order_keys_preserve_first_occurrences_and_only_evaluate_new_names() {
        let items =
            present(&[("saved", 99), ("duplicate", 7), ("new", 7), ("saved", 3), ("duplicate", 7), ("another", 12)]);
        let saved = names(&["gone", "saved", "saved"]);
        let mut calls = Vec::new();
        let actual = arrange_by(&items, &saved, |time| {
            calls.push(*time);
            *time
        });
        assert_eq!(actual, names(&["another", "duplicate", "new", "duplicate", "saved"]));
        assert_eq!(calls, [7, 7, 7, 12]);
        assert_eq!(actual, arrange(&items, &saved));
        let all_saved = names(&["new", "duplicate", "another", "saved"]);
        assert_eq!(arrange_by(&items, &all_saved, |_| panic!("a saved name has no time key")), all_saved);
    }

    #[cfg(any(unix, windows))]
    #[test]
    fn gallery_order_only_reads_new_member_times_without_weakening_native_admission() {
        // The eager preimage path, using actual current source projections
        // and the same timestamp rules but doing work even for saved names.
        fn old_order(dirs: &[PathBuf], read: &[GalleryEntry], saved: &[String]) -> Vec<String> {
            let index = order_path_index(read);
            let present: Vec<_> = dirs
                .iter()
                .map(|dir| (name_of(dir), order_timestamp(dir, index.get(dir.as_path()).copied())))
                .collect();
            arrange(&present, saved)
        }
        let parent = std::env::temp_dir().join(format!("menrva-gallery-order-work-{}", fresh_name()));
        fs::create_dir(&parent).unwrap();
        struct Clean(PathBuf);
        impl Drop for Clean {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let _clean = Clean(parent.clone());
        let root = parent.join("artworks");
        fs::create_dir(&root).unwrap();
        let good = br#"{"name":"Artwork","document":{"width":16,"height":8}}"#;
        let art = |dir: &Path| {
            fs::create_dir_all(dir).unwrap();
            fs::write(dir.join(ARTWORK_FILE), good).unwrap();
        };
        let stack = |dir: &Path, children: usize| {
            fs::create_dir_all(dir).unwrap();
            fs::write(dir.join(STACK_FILE), r#"{"name":"Study stack"}"#).unwrap();
            for i in 0..children {
                art(&dir.join(format!("child-{i:03}")));
            }
        };
        const ART: usize = 64;
        const STACKS: usize = 32;
        const HIDDEN: usize = 32;
        let mut saved = Vec::new();
        for i in 0..ART {
            let name = format!("art-{i:03}");
            art(&root.join(&name));
            saved.push(name);
        }
        for i in 0..STACKS {
            let name = format!("stack-{i:03}");
            stack(&root.join(&name), 3);
            saved.push(name);
        }
        for i in 0..HIDDEN {
            let name = format!("hidden-{i:03}");
            fs::create_dir(root.join(&name)).unwrap();
            saved.push(name);
        }
        stack(&root.join("saved-empty"), 0);
        saved.push("saved-empty".to_owned());
        saved.reverse(); // user order deliberately unlike enumeration
        let placed = saved.clone();
        saved.extend(["missing".to_owned(), placed[0].clone()]);
        art(&root.join("new-art-a"));
        art(&root.join("new-art-b"));
        stack(&root.join("new-stack"), 2);
        stack(&root.join("new-empty"), 0);
        fs::create_dir(root.join("new-hidden")).unwrap();
        // Three actual visible new entries have equal modification times.
        let tied = UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        for path in [
            "new-art-a/artwork.json",
            "new-art-b/artwork.json",
            "new-stack/child-000/artwork.json",
            "new-stack/child-001/artwork.json",
        ] {
            fs::File::options().write(true).open(root.join(path)).unwrap().set_modified(tied).unwrap();
        }
        let encode = |order: &[String]| order.iter().map(|n| format!("{n}\n")).collect::<String>();
        let original_order = encode(&saved);
        fs::write(root.join(ORDER_FILE), &original_order).unwrap();
        fs::create_dir(root.join("art-000/previous")).unwrap();
        fs::write(root.join("art-000/previous/artwork.json"), b"retained original").unwrap();
        fs::write(root.join("art-000/thumbnail.png"), b"public preview untouched").unwrap();
        let store = ArtworkStore::open_keeping_empty_stacks(root.to_string_lossy().into_owned());
        let mut dirs = listing_folders(&root).dirs;
        dirs.sort(); // fixed enumeration for the tie/first-match comparison
        let mut read = store.entries(&root, false).0;
        let new_art_dir = root.join("new-art-a");
        let mut duplicate = read.iter().find(|e| Path::new(e.dir()) == new_art_dir.as_path()).cloned().unwrap();
        if let GalleryEntry::Artwork { artwork } = &mut duplicate {
            artwork.modified_ms = i64::MAX;
        }
        read.push(duplicate); // the first actual path match must still win

        let reset = || ORDER_WORK.with(|c| c.set(OrderWork::default()));
        let counts = || ORDER_WORK.with(|c| c.get());
        reset();
        let expected = old_order(&dirs, &read, &saved);
        assert_eq!(
            counts(),
            OrderWork {
                timestamps: ART + STACKS + HIDDEN + 6,
                folder_times: HIDDEN + 3,
                stack_children: STACKS * 3 + 2,
                path_indexes: 1,
                header_probes: 0,
            }
        );
        reset();
        let actual = ArtworkStore::order_with(&dirs, &read, &saved);
        assert_eq!(actual, expected);
        assert_eq!(&actual[5..], placed.as_slice());
        let ties: Vec<_> = actual
            .iter()
            .filter(|n| matches!(n.as_str(), "new-art-a" | "new-art-b" | "new-stack"))
            .map(String::as_str)
            .collect();
        assert_eq!(ties, ["new-art-a", "new-art-b", "new-stack"]);
        assert_eq!(
            counts(),
            OrderWork { timestamps: 5, folder_times: 2, stack_children: 2, path_indexes: 1, header_probes: 0 }
        );
        reset();
        assert_eq!(ArtworkStore::order_with(&dirs, &read, &expected), expected);
        assert_eq!(counts(), OrderWork::default()); // no timestamp or path index on fully saved order

        // Actual mutation snapshot's old header-reading route covered every
        // artwork, even while the corresponding time was ignored.
        reset();
        let previously_read: Vec<_> = dirs.iter().filter_map(|d| order_artwork(d)).collect();
        let previous_mutation_order = old_order(&dirs, &previously_read, &saved);
        assert_eq!(
            counts(),
            OrderWork {
                timestamps: ART + STACKS + HIDDEN + 6,
                folder_times: STACKS + HIDDEN + 4,
                stack_children: 0,
                path_indexes: 1,
                header_probes: ART + 2,
            }
        );
        reset();
        let snapshot = store.order(&root).expect("actual complete order admission");
        // Independent read_dir calls need not return equal-time entries in
        // the same order. Their persisted suffix and new name set must match.
        assert_eq!(&snapshot.names[5..], placed.as_slice());
        let mut old_new = previous_mutation_order[..5].to_vec();
        old_new.sort();
        let mut actual_new = snapshot.names[..5].to_vec();
        actual_new.sort();
        assert_eq!(actual_new, old_new);
        assert_eq!(
            counts(),
            OrderWork { timestamps: 5, folder_times: 3, stack_children: 0, path_indexes: 0, header_probes: 2 }
        );
        assert_eq!(fs::read_to_string(root.join(ORDER_FILE)).unwrap(), original_order);
        let final_order = snapshot.names.clone();
        assert!(snapshot.commit(&final_order, None));
        drop(snapshot);
        assert_eq!(fs::read_to_string(root.join(ORDER_FILE)).unwrap(), encode(&final_order));
        reset();
        let all_saved = store.order(&root).unwrap();
        assert_eq!(all_saved.names, final_order);
        assert_eq!(counts(), OrderWork::default());
        drop(all_saved);

        // Neither skipped time queries nor omitted header projections admit
        // incomplete inventory or overwrite a later manual order.
        listing_hook::with_missing(&root, std::ffi::OsStr::new("art-000"), || {
            assert!(store.order(&root).is_none());
        });
        assert_eq!(fs::read_to_string(root.join(ORDER_FILE)).unwrap(), encode(&final_order));
        let mut later = final_order.clone();
        later.reverse();
        let later_text = encode(&later);
        let change_path = root.join(ORDER_FILE);
        let change_bytes = later_text.clone();
        listing_hook::after_inventory(
            &root,
            move || fs::write(change_path, change_bytes).unwrap(),
            || {
                assert!(store.order(&root).is_none());
            },
        );
        assert_eq!(fs::read_to_string(root.join(ORDER_FILE)).unwrap(), later_text);

        // On Unix, a saved name can be reused by a different actual member.
        // The admitted inode inventory must still reject it, not treat its
        // saved name as sufficient authority. Keep both real projects.
        #[cfg(unix)]
        {
            let member = root.join("art-000");
            let retired = parent.join("retired-art");
            let path = member.clone();
            let old = retired.clone();
            listing_hook::after_inventory(
                &root,
                move || {
                    fs::rename(&path, &old).unwrap();
                    fs::create_dir(&path).unwrap();
                    fs::write(path.join(ARTWORK_FILE), br#"{"name":"Replacement","document":{"width":1,"height":1}}"#)
                        .unwrap();
                },
                || {
                    assert!(store.order(&root).is_none());
                },
            );
            assert_eq!(fs::read(retired.join(ARTWORK_FILE)).unwrap().as_slice(), good);
            assert_eq!(fs::read(retired.join("previous/artwork.json")).unwrap().as_slice(), b"retained original");
            assert_eq!(fs::read(retired.join("thumbnail.png")).unwrap().as_slice(), b"public preview untouched");
            assert_ne!(fs::read(member.join(ARTWORK_FILE)).unwrap().as_slice(), good);
            assert_eq!(fs::read_to_string(root.join(ORDER_FILE)).unwrap(), later_text);
        }
        #[cfg(windows)]
        {
            assert_eq!(fs::read(root.join("art-000/artwork.json")).unwrap().as_slice(), good);
            assert_eq!(fs::read(root.join("art-000/previous/artwork.json")).unwrap().as_slice(), b"retained original");
            assert_eq!(fs::read(root.join("art-000/thumbnail.png")).unwrap().as_slice(), b"public preview untouched");
        }
    }

    #[test]
    fn indexed_gallery_projects_first_matching_entry_even_if_a_name_repeats() {
        let row = |dir: &str, name: &str| GalleryArtwork {
            dir: dir.to_owned(),
            name: name.to_owned(),
            generated_untitled: false,
            width: 9,
            height: 12,
            modified_ms: 7,
            turns: 0,
        };
        let artwork = |dir: &str, name: &str| GalleryEntry::Artwork { artwork: row(dir, name) };
        let read = vec![
            artwork("/one/a", "first"),
            GalleryEntry::Stack {
                dir: "/one/stack".into(),
                name: "Stack".into(),
                artworks: vec![row("/one/stack/p", "Inside")],
            },
            artwork("/two/a", "second"),
            artwork("/one/b", "third"),
        ];
        let order = names(&["stack", "a", "gone", "b", "a"]);
        let old: Vec<_> =
            order.iter().filter_map(|n| read.iter().find(|e| name_of(Path::new(e.dir())) == *n).cloned()).collect();
        assert_eq!(ordered_entries(read, &order), old);
    }

    #[test]
    fn a_move_takes_the_entry_out_and_puts_it_back_at_its_new_place() {
        let order = names(&["a", "b", "c", "d"]);
        assert_eq!(moved(&order, "a", 2), names(&["b", "c", "a", "d"]));
        assert_eq!(moved(&order, "d", 0), names(&["d", "a", "b", "c"]));
        // past either end it goes to that end
        assert_eq!(moved(&order, "a", 99), names(&["b", "c", "d", "a"]));
        assert_eq!(moved(&order, "c", -1), names(&["c", "a", "b", "d"]));
        // a name not there yet is put in
        assert_eq!(moved(&order, "e", 1), names(&["a", "e", "b", "c", "d"]));
    }

    #[test]
    fn gallery_header_streams_large_document_without_changing_old_projection() {
        let root = std::env::temp_dir().join(format!("procraft-header-projection-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let store = ArtworkStore::open(root.to_string_lossy().into_owned());
        let dir = PathBuf::from(store.new_folder(None));
        let path = dir.join(ARTWORK_FILE);
        // Compare to the previous actual projection, including malformed
        // number types/nonobject documents and repeated dimensions.
        #[derive(serde::Deserialize)]
        struct Old {
            document: serde_json::Value,
            #[serde(default)]
            name: serde_json::Value,
            #[serde(default)]
            turns: serde_json::Value,
        }
        let cases = [
            r#"{"name":"Art","turns":7,"document":{"width":44,"height":99,"layers":[{"foreign":[1,2,{"x":null}]}]}}"#
                .to_owned(),
            r#"{"document":{"width":12,"width":23,"height":-4},"name":null}"#.to_owned(),
            r#"{"document":[1,true,{"x":"\u0041"}],"name":false,"turns":1.0}"#.to_owned(),
            r#"{"document":{"width":1.5,"height":4294967300},"turns":8}"#.to_owned(),
            r#"{"document":false,"name":"épreuve"}"#.to_owned(),
            r#"{"document":{"width":3,"layer":{"broken":1e99999}}}"#.to_owned(),
            r#"{"document":{"width":3,"layer":[1,2,]}}"#.to_owned(),
            r#"{"name":"missing document"}"#.to_owned(),
        ];
        let check = |json: &str| {
            fs::write(&path, json).unwrap();
            let old = serde_json::from_str::<Old>(json).ok().map(|h| {
                (
                    h.name.as_str().unwrap_or(crate::tr(UNTITLED)).to_owned(),
                    h.document.get("width").and_then(serde_json::Value::as_u64).unwrap_or(0) as u32,
                    h.document.get("height").and_then(serde_json::Value::as_u64).unwrap_or(0) as u32,
                    h.turns.as_u64().map_or(0, |t| (t % 4) as u32),
                )
            });
            let actual = read_artwork(&dir).map(|a| (a.name, a.width, a.height, a.turns));
            assert_eq!(actual, old, "header projection: {:.100}", json);
        };
        for json in cases {
            check(&json);
        }
        let large = format!(
            r#"{{"name":"Big gallery header","turns":6,"document":{{"width":800,"height":600,"layers":[{}0],"icc":{{"private":"{}"}}}}}}"#,
            "{\"ignored\":[1,2,3],\"value\":\"test\"},".repeat(30000),
            "x".repeat(500000)
        );
        check(&large);
        let list = store.list(None);
        assert!(
            matches!(list.as_slice(),[GalleryEntry::Artwork{artwork}] if artwork.name=="Big gallery header"&&(artwork.width,artwork.height,artwork.turns)==(800,600,2))
        );
        drop(store);
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(any(unix, windows))]
    #[test]
    fn published_gallery_receipt_refuses_same_directory_replaced_document_marker() {
        let base = std::env::temp_dir().join(format!("menrva-published-receipt-{}", fresh_name()));
        let root = base.join("gallery");
        let dir = root.join("artwork");
        fs::create_dir_all(&dir).unwrap();
        let bytes = br#"{"name":"Identical","document":{"width":32,"height":32}}"#;
        let marker = dir.join(ARTWORK_FILE);
        fs::write(&marker, bytes).unwrap();
        let store = ArtworkStore::open(root.to_string_lossy().into_owned());
        let path = dir.to_string_lossy();
        let receipt = store.capture_published_artwork_receipt(&path).unwrap();
        assert!(receipt.artwork(&store).is_some());
        let retained = base.join("old-marker");
        fs::rename(&marker, &retained).unwrap();
        fs::write(&marker, bytes).unwrap();
        assert!(store.published_artwork_at(&path).is_some());
        assert!(!receipt.still_current(&store));
        assert!(receipt.artwork(&store).is_none());
        drop(receipt);
        assert_eq!(fs::read(&marker).unwrap(), bytes);
        assert_eq!(fs::read(&retained).unwrap(), bytes);
        drop(store);
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn earlier_copy_source_is_only_normal_local_artwork_or_direct_stack_child() {
        let outside = std::env::temp_dir().join(format!("procraft-earlier-path-{}", fresh_name()));
        let root = outside.join("gallery");
        fs::create_dir_all(&root).unwrap();
        let header = r#"{"name":"Known","document":{"width":32,"height":32}}"#;
        fs::write(outside.join(ARTWORK_FILE), header).unwrap();
        fs::write(outside.join(STACK_FILE), r#"{"name":"Not local"}"#).unwrap();
        for p in [outside.join("foreign"), root.join("own"), root.join("stack").join("inside")] {
            fs::create_dir_all(&p).unwrap();
            fs::write(p.join(ARTWORK_FILE), header).unwrap();
        }
        fs::write(root.join("stack").join(STACK_FILE), r#"{"name":"Local"}"#).unwrap();
        let store = ArtworkStore::open(root.to_string_lossy().into_owned());
        assert!(store.earlier_source(&root.join("own")));
        assert!(store.earlier_source(&root.join("stack/inside")));
        assert!(!store.earlier_source(&root.join("..")));
        assert!(!store.earlier_source(&root.join("../foreign")));
        assert!(!store.earlier_source(&outside.join("foreign")));
        fs::remove_dir_all(outside).unwrap();
    }

    #[cfg(any(target_os = "linux", target_os = "android", target_os = "macos", target_os = "ios", windows))]
    #[test]
    fn earlier_copy_stage_owned_cleanup_exclusive_move_and_reused_name() {
        let base = std::env::temp_dir().join(format!("menrva-earlier-stage-{}", fresh_name()));
        let gallery = base.join("gallery");
        fs::create_dir_all(&gallery).unwrap();
        let into = OrderDirectory::capture(&gallery).unwrap();
        // Ordinary failure cleanup still removes a genuinely owned stage.
        let abandoned = EarlierCopyStage::begin(&base).unwrap();
        let abandoned_path = abandoned.path().to_path_buf();
        fs::write(abandoned_path.join("owned"), b"not published").unwrap();
        drop(abandoned);
        assert!(!abandoned_path.exists());

        let mut stage = EarlierCopyStage::begin(&base).unwrap();
        let original_name = stage.path().to_path_buf();
        fs::write(original_name.join("artwork.json"), b"verified stage bytes").unwrap();
        // Another operation has reserved a new empty project path just before
        // writing its first marker. Ordinary Unix rename can replace it.
        let reserved = gallery.join("foreign-empty");
        fs::create_dir(&reserved).unwrap();
        let reservation = DuplicateDir::capture(&reserved).unwrap();
        assert!(stage.publish(&into, std::ffi::OsStr::new("foreign-empty")).is_err());
        reservation.verify().unwrap();
        assert!(fs::read_dir(&reserved).unwrap().next().is_none());
        stage.verify().unwrap();
        assert_eq!(fs::read(original_name.join("artwork.json")).unwrap(), b"verified stage bytes");
        let dest = stage.publish(&into, std::ffi::OsStr::new("new-project")).unwrap();
        assert_eq!(dest, gallery.join("new-project"));
        assert_eq!(fs::read(dest.join("artwork.json")).unwrap(), b"verified stage bytes");
        assert!(!original_name.exists());
        // A successful move relinquishes the staging pathname. Dropping the
        // old object must not remove a subsequent occupant of that name.
        fs::create_dir(&original_name).unwrap();
        fs::write(original_name.join("foreign"), b"new unrelated staging occupant").unwrap();
        drop(stage);
        assert_eq!(fs::read(original_name.join("foreign")).unwrap(), b"new unrelated staging occupant");
        assert_eq!(fs::read(dest.join("artwork.json")).unwrap(), b"verified stage bytes");
        reservation.verify().unwrap();
        drop(reservation);
        drop(into);
        fs::remove_dir_all(base).unwrap();
    }

    #[cfg(any(target_os = "linux", target_os = "android", target_os = "macos", target_os = "ios"))]
    #[test]
    fn earlier_copy_stage_refuses_replaced_destination_parent_without_publishing() {
        let base = std::env::temp_dir().join(format!("menrva-earlier-parent-{}", fresh_name()));
        let gallery = base.join("gallery");
        let retained = base.join("retained-gallery");
        fs::create_dir_all(&gallery).unwrap();
        let into = OrderDirectory::capture(&gallery).unwrap();
        let mut stage = EarlierCopyStage::begin(&base).unwrap();
        let path = stage.path().to_path_buf();
        fs::write(path.join("owned"), b"earlier copy").unwrap();
        fs::rename(&gallery, &retained).unwrap();
        fs::create_dir(&gallery).unwrap();
        fs::write(gallery.join("foreign"), b"new gallery").unwrap();
        assert!(stage.publish(&into, std::ffi::OsStr::new("new-project")).is_err());
        assert!(!retained.join("new-project").exists());
        assert!(!gallery.join("new-project").exists());
        assert_eq!(fs::read(gallery.join("foreign")).unwrap(), b"new gallery");
        assert_eq!(fs::read(path.join("owned")).unwrap(), b"earlier copy");
        drop(stage);
        drop(into);
        assert!(!path.exists());
        fs::remove_dir_all(base).unwrap();
    }

    #[cfg(any(unix, windows))]
    #[test]
    fn actual_restore_offer_refuses_a_new_previous_version_and_a_live_opening() {
        use crate::history_size_tests::{gpu, new_canvas, opened, text};
        let gpu = gpu().expect("actual native restore renderer required");
        let root = std::env::temp_dir().join(format!("menrva-restore-offer-{}", fresh_name()));
        let store = ArtworkStore::open(text(&root));
        let dir = PathBuf::from(store.new_folder(None));
        {
            let canvas = new_canvas(&gpu, 12, 10);
            // i18n: literal — synthetic artwork title.
            assert!(canvas.set_name("Version one".into()));
            canvas.save(text(&dir)).unwrap();
        }
        let first = fs::read(dir.join(ARTWORK_FILE)).unwrap();
        {
            let canvas = opened(&dir, &gpu);
            // i18n: literal — synthetic artwork title.
            assert!(canvas.set_name("Version two".into()));
            canvas.save(text(&dir)).unwrap();
        }
        let second = fs::read(dir.join(ARTWORK_FILE)).unwrap();
        assert_ne!(first, second);
        let previous = dir.join(crate::previous::FOLDER);
        assert_eq!(fs::read(previous.join(ARTWORK_FILE)).unwrap(), first);
        let stale = store.previous_restore_offer(&text(&dir)).unwrap();
        assert_eq!(stale.info().cause, crate::PreviousVersionCause::Opened);
        assert!(stale.info().kept_ms.is_some());
        assert_eq!(stale.artwork(&store).unwrap().name, "Version two"); // i18n: literal — synthetic artwork title.
        // Another legitimate session saves while the confirmation is waiting. The original name
        // and retained version have both changed at their existing paths.
        {
            let canvas = opened(&dir, &gpu);
            // i18n: literal — synthetic artwork title.
            assert!(canvas.set_name("Version three".into()));
            canvas.save(text(&dir)).unwrap();
        }
        let third = fs::read(dir.join(ARTWORK_FILE)).unwrap();
        let note = fs::read(previous.join("kept.txt")).unwrap();
        assert_ne!(third, second);
        assert_eq!(fs::read(previous.join(ARTWORK_FILE)).unwrap(), second);
        assert_eq!(store.restore_previous_version_checked(stale), GalleryRestoreOutcome::Refused);
        assert_eq!(fs::read(dir.join(ARTWORK_FILE)).unwrap(), third);
        assert_eq!(fs::read(previous.join(ARTWORK_FILE)).unwrap(), second);
        assert_eq!(fs::read(previous.join("kept.txt")).unwrap(), note);

        // Even the now-current receipt may not start an in-place swap while a real session
        // is opening or holds the source. The legacy public wrapper obeys the same lease.
        let offer = store.previous_restore_offer(&text(&dir)).unwrap();
        let opening = crate::folders::Opening::begin(&dir);
        assert_eq!(store.restore_previous_version_checked(offer), GalleryRestoreOutcome::Refused);
        assert!(!store.restore_previous_version(text(&dir)));
        drop(opening);
        let offer = store.previous_restore_offer(&text(&dir)).unwrap();
        let live = opened(&dir, &gpu);
        assert_eq!(store.restore_previous_version_checked(offer), GalleryRestoreOutcome::Refused);
        assert!(!store.restore_previous_version(text(&dir)));
        assert_eq!(fs::read(dir.join(ARTWORK_FILE)).unwrap(), third);
        assert_eq!(fs::read(previous.join(ARTWORK_FILE)).unwrap(), second);
        assert_eq!(fs::read(previous.join("kept.txt")).unwrap(), note);
        drop(live);

        let exact = store.previous_restore_offer(&text(&dir)).unwrap();
        assert_eq!(store.restore_previous_version_checked(exact), GalleryRestoreOutcome::Restored);
        assert_eq!(fs::read(dir.join(ARTWORK_FILE)).unwrap(), second);
        assert_eq!(fs::read(previous.join(ARTWORK_FILE)).unwrap(), third);
        assert!(store.restore_previous_version(text(&dir)));
        assert_eq!(fs::read(dir.join(ARTWORK_FILE)).unwrap(), third);
        assert_eq!(store.list(None).len(), 1);

        // The native keeper can replace the retained version before a later save writes into the
        // current artwork. A still-identical current document alone is not a sufficient offer.
        let prior_only = store.previous_restore_offer(&text(&dir)).unwrap();
        assert!(crate::previous::keep(&dir, crate::previous::Why::Opened).unwrap());
        let newer_note = fs::read(previous.join("kept.txt")).unwrap();
        assert_eq!(fs::read(dir.join(ARTWORK_FILE)).unwrap(), third);
        assert_eq!(fs::read(previous.join(ARTWORK_FILE)).unwrap(), third);
        assert_eq!(store.restore_previous_version_checked(prior_only), GalleryRestoreOutcome::Refused);
        assert_eq!(fs::read(dir.join(ARTWORK_FILE)).unwrap(), third);
        assert_eq!(fs::read(previous.join(ARTWORK_FILE)).unwrap(), third);
        assert_eq!(fs::read(previous.join("kept.txt")).unwrap(), newer_note);
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(any(target_os = "linux", target_os = "android", target_os = "macos", target_os = "ios", windows))]
    #[test]
    fn reviewed_earlier_copy_keeps_original_kept_and_location_through_real_native_publication() {
        use crate::history_size_tests::{gpu, new_canvas, opened, text};
        use std::{cell::RefCell, rc::Rc};

        // Duplicate only the regular files of this isolated native fixture.
        // Equal historical bytes demonstrate why the existing path-bound
        // manifest alone cannot establish an originally offered directory.
        fn clone_tree(from: &Path, into: &Path) {
            fs::create_dir(into).unwrap();
            for entry in fs::read_dir(from).unwrap() {
                let entry = entry.unwrap();
                let target = into.join(entry.file_name());
                let kind = entry.file_type().unwrap();
                if kind.is_dir() {
                    clone_tree(&entry.path(), &target);
                } else {
                    assert!(kind.is_file());
                    fs::copy(entry.path(), target).unwrap();
                }
            }
        }

        let gpu = gpu().expect("actual native earlier-copy renderer required");
        let base = std::env::temp_dir().join(format!("menrva-reviewed-earlier-original-{}", fresh_name()));
        let root = base.join("gallery");
        fs::create_dir_all(&root).unwrap();
        let store = ArtworkStore::open(text(&root));
        let source = PathBuf::from(store.new_folder(None));
        let canvas = new_canvas(&gpu, 12, 10);
        canvas
            .insert_image(crate::ThumbnailImage { width: 12, height: 10, rgba: [39, 71, 155, 255].repeat(120) }, false)
            .unwrap();
        let exact = canvas.canvas_thumbnail(12).unwrap();
        assert!(canvas.save_if_idle(text(&source)).unwrap());
        drop(canvas);
        assert!(crate::previous::keep(&source, crate::previous::Why::Opened).unwrap());
        let previous = source.join(crate::previous::FOLDER);
        let earlier = fs::read(previous.join(ARTWORK_FILE)).unwrap();
        let note = fs::read(previous.join("kept.txt")).unwrap();
        assert_eq!(store.list(None).len(), 1);
        let order = fs::read(root.join(ORDER_FILE)).unwrap();
        let original = store.previous_restore_offer(&text(&source)).unwrap();
        let review = store.earlier_copy_review_from_restore(&original).unwrap();
        let offer = review.offer;
        let mobile = store.capture_mobile_earlier_copy(original.artwork(&store).unwrap()).unwrap();
        assert_eq!(mobile.offer(), offer);
        store.rename(text(&source), "Same current owner, new title".into()); // i18n: literal — native fixture
        assert!(original.artwork(&store).is_none(), "Restore still requires the old current marker");
        assert_eq!(original.earlier_copy_artwork(&store).unwrap().name, "Same current owner, new title");
        assert_eq!(store.earlier_copy_review_from_restore(&original).unwrap().offer, offer);
        assert!(!store.copy_mobile_earlier_version(mobile.clone()), "mobile question has the old current marker");
        assert!(!store.copy_mobile_earlier_version(mobile), "a refused confirmation does not revive");
        let mobile = store.capture_mobile_earlier_copy(store.published_artwork_at(&text(&source)).unwrap()).unwrap();
        let current = fs::read(source.join(ARTWORK_FILE)).unwrap();

        // Equal exact historical document bytes at the same earlier path
        // still aren't the originally reviewed marker.
        let marker = previous.join(ARTWORK_FILE);
        let retained_marker = base.join("original-kept-document.json");
        let modified = fs::metadata(&marker).unwrap().modified().unwrap();
        fs::rename(&marker, &retained_marker).unwrap();
        fs::write(&marker, &earlier).unwrap();
        fs::File::options().write(true).open(&marker).unwrap().set_modified(modified).unwrap();
        assert_eq!(store.earlier_copy_review(text(&source)).unwrap().offer, offer);
        assert!(original.earlier_copy_artwork(&store).is_none());
        assert!(store.earlier_copy_review_from_restore(&original).is_none());
        assert!(store.copy_earlier_version_from_restore(&original, offer.clone()).is_none());
        assert!(!store.copy_mobile_earlier_version(mobile), "equal kept bytes cannot replace the offered marker");
        assert_eq!(fs::read(&retained_marker).unwrap(), earlier);
        assert_eq!(fs::read(root.join(ORDER_FILE)).unwrap(), order);
        drop(original);

        // The same exact bytes are freshly reviewed. After real render/
        // history qualification but before exclusive publication, the
        // previously retained directory is replaced by an identical tree.
        let original = store.previous_restore_offer(&text(&source)).unwrap();
        let offer = store.earlier_copy_review_from_restore(&original).unwrap().offer;
        let stage_and_dest = Rc::new(RefCell::new(None));
        let observed = stage_and_dest.clone();
        let prior = previous.clone();
        let retained_previous = base.join("retained-previous");
        let aside = retained_previous.clone();
        let expected = earlier.clone();
        let refused = earlier_copy_hook::with_before_publish(
            Box::new(move |stage, dest| {
                assert_eq!(fs::read(stage.join(ARTWORK_FILE)).unwrap(), expected);
                fs::rename(&prior, &aside).unwrap();
                clone_tree(&aside, &prior);
                *observed.borrow_mut() = Some((stage.to_owned(), dest.to_owned()));
            }),
            || store.copy_earlier_version_from_restore(&original, offer.clone()),
        );
        assert!(refused.is_none());
        let (stage, dest) = stage_and_dest.borrow_mut().take().expect("actual publication boundary");
        assert!(!stage.exists() && !dest.exists());
        assert_eq!(fs::read(retained_previous.join(ARTWORK_FILE)).unwrap(), earlier);
        assert_eq!(fs::read(retained_previous.join("kept.txt")).unwrap(), note);
        assert_eq!(fs::read(previous.join(ARTWORK_FILE)).unwrap(), earlier);
        assert_eq!(fs::read(source.join(ARTWORK_FILE)).unwrap(), current);
        assert_eq!(fs::read(root.join(ORDER_FILE)).unwrap(), order);
        assert_eq!(store.earlier_copy_review(text(&source)).unwrap().offer, offer);
        drop(original);

        // A complete original artwork directory (not just its earlier
        // marker) may be replaced under the same path with identical
        // current and earlier bytes. A captured offer cannot copy it.
        let original = store.previous_restore_offer(&text(&source)).unwrap();
        let offer = store.earlier_copy_review_from_restore(&original).unwrap().offer;
        let mobile = store.capture_mobile_earlier_copy(original.artwork(&store).unwrap()).unwrap();
        let retained_source = base.join("retained-source");
        fs::rename(&source, &retained_source).unwrap();
        clone_tree(&retained_source, &source);
        assert_eq!(store.earlier_copy_review(text(&source)).unwrap().offer, offer);
        assert!(original.earlier_copy_artwork(&store).is_none());
        assert!(store.copy_earlier_version_from_restore(&original, offer).is_none());
        assert!(!store.copy_mobile_earlier_version(mobile), "equal current and kept tree cannot replace the original");
        assert_eq!(store.list(None).len(), 1);
        assert_eq!(fs::read(root.join(ORDER_FILE)).unwrap(), order);
        assert_eq!(fs::read(retained_source.join(ARTWORK_FILE)).unwrap(), current);
        drop(original);

        // Only a new explicit review of the actual current location may
        // copy the exact historical bytes, even after a legitimate rename.
        let fresh = store.previous_restore_offer(&text(&source)).unwrap();
        let offer = store.earlier_copy_review_from_restore(&fresh).unwrap().offer;
        store.rename(text(&source), "Explicit fresh title".into()); // i18n: literal — native fixture
        assert_eq!(fresh.earlier_copy_artwork(&store).unwrap().name, "Explicit fresh title");
        let current_after_rename = fs::read(source.join(ARTWORK_FILE)).unwrap();
        let publication = store.copy_earlier_version_from_restore(&fresh, offer).expect("exact reviewed earlier copy");
        let copy = PathBuf::from(publication.path());
        assert_eq!(copy.parent(), Some(root.as_path()));
        assert_eq!(fs::read(copy.join(ARTWORK_FILE)).unwrap(), earlier);
        let recovered = opened(&copy, &gpu);
        assert_eq!(recovered.canvas_thumbnail(12).unwrap(), exact);
        drop(recovered);
        assert_eq!(fs::read(source.join(ARTWORK_FILE)).unwrap(), current_after_rename);
        assert_eq!(fs::read(previous.join(ARTWORK_FILE)).unwrap(), earlier);
        assert_eq!(fs::read(previous.join("kept.txt")).unwrap(), note);
        assert_eq!(fs::read(retained_source.join(ARTWORK_FILE)).unwrap(), current);
        let mobile = store.capture_mobile_earlier_copy(store.published_artwork_at(&text(&source)).unwrap()).unwrap();
        let listed = store.list(None).len();
        let current_marker = source.join(ARTWORK_FILE);
        let aside_current = base.join("retained-mobile-current.json");
        let expected_current = current_after_rename.clone();
        let observed = Rc::new(RefCell::new(None));
        let observed_stage = observed.clone();
        let aside = aside_current.clone();
        let refused = earlier_copy_hook::with_before_publish(
            Box::new(move |stage, dest| {
                fs::rename(&current_marker, &aside).unwrap();
                fs::write(&current_marker, &expected_current).unwrap();
                *observed_stage.borrow_mut() = Some((stage.to_owned(), dest.to_owned()));
            }),
            || store.copy_mobile_earlier_version(mobile),
        );
        assert!(!refused);
        let (stage, dest) = observed.borrow_mut().take().expect("actual mobile publication boundary");
        assert!(!stage.exists() && !dest.exists());
        assert_eq!(store.list(None).len(), listed);
        assert_eq!(fs::read(aside_current).unwrap(), current_after_rename);
        let mobile = store.capture_mobile_earlier_copy(store.published_artwork_at(&text(&source)).unwrap()).unwrap();
        assert!(store.copy_mobile_earlier_version(mobile.clone()));
        assert_eq!(store.list(None).len(), listed + 1);
        assert!(!store.copy_mobile_earlier_version(mobile), "one confirmation makes at most one copy");
        assert_eq!(store.list(None).len(), listed + 1);
        assert_eq!(fs::read(source.join(ARTWORK_FILE)).unwrap(), current_after_rename);
        assert_eq!(fs::read(previous.join(ARTWORK_FILE)).unwrap(), earlier);
        assert_eq!(gpu.errors(), 0);
        drop((publication, fresh, store));
        fs::remove_dir_all(base).unwrap();
    }

    #[cfg(any(target_os = "linux", target_os = "android", target_os = "macos", target_os = "ios", windows))]
    #[test]
    fn actual_gallery_earlier_copy_refuses_empty_reserved_destination_and_retries() {
        use crate::history_size_tests::{gpu, new_canvas, opened, text};
        use std::{cell::RefCell, rc::Rc};
        let gpu = gpu().expect("actual native earlier-copy renderer required");
        let base = std::env::temp_dir().join(format!("menrva-earlier-collision-{}", fresh_name()));
        let root = base.join("gallery");
        fs::create_dir_all(&root).unwrap();
        let store = ArtworkStore::open(text(&root));
        let source = PathBuf::from(store.new_folder(None));
        let canvas = new_canvas(&gpu, 12, 10);
        canvas
            .insert_image(crate::ThumbnailImage { width: 12, height: 10, rgba: [20, 88, 154, 255].repeat(120) }, false)
            .unwrap();
        let exact = canvas.canvas_thumbnail(12).unwrap();
        assert!(canvas.save_if_idle(text(&source)).unwrap());
        drop(canvas);
        assert!(crate::previous::keep(&source, crate::previous::Why::Opened).unwrap());
        let kept = source.join(crate::previous::FOLDER);
        let original = fs::read(source.join(ARTWORK_FILE)).unwrap();
        let earlier = fs::read(kept.join(ARTWORK_FILE)).unwrap();
        let note = fs::read(kept.join("kept.txt")).unwrap();
        let review = store.earlier_copy_review(text(&source)).unwrap();
        assert_eq!(review.info.cause, crate::PreviousVersionCause::Opened);
        assert_eq!(review.info.kept_ms, Some(review.offer.kept_ms));
        let offer = review.offer;

        // A foreign leaf explicitly observed in a newly reserved stage is
        // not our copy. This is the actual core capture owner, not a fake
        // refusal. Both pre-write and post-copy evidence must remain.
        let pre = EarlierCopyStage::begin(&base).unwrap();
        let pre_path = pre.path().to_path_buf();
        fs::write(pre_path.join("foreign"), b"unadmitted before first write").unwrap();
        assert!(
            store
                .with_closed_earlier_source(&source, || crate::project::native_backup::capture_earlier_copy(
                    &source,
                    Some(&pre),
                    Some(&offer)
                ))
                .is_err()
        );
        drop(pre);
        assert_eq!(fs::read(pre_path.join("foreign")).unwrap(), b"unadmitted before first write");
        let copied = EarlierCopyStage::begin(&base).unwrap();
        let copied_path = copied.path().to_path_buf();
        let staged = store
            .with_closed_earlier_source(&source, || {
                crate::project::native_backup::capture_earlier_copy(&source, Some(&copied), Some(&offer))
            })
            .unwrap();
        fs::write(copied_path.join("foreign"), b"unadmitted after exact copy").unwrap();
        assert!(crate::project::native_backup::verify_earlier_copy(&copied, &staged).is_err());
        drop(copied);
        assert_eq!(fs::read(copied_path.join("foreign")).unwrap(), b"unadmitted after exact copy");
        assert_eq!(fs::read(copied_path.join(ARTWORK_FILE)).unwrap(), earlier);
        assert_eq!(store.list(None).len(), 1);

        let saw = Rc::new(RefCell::new(None));
        let slot = saw.clone();
        let expected = earlier.clone();
        let got = earlier_copy_hook::with_before_publish(
            Box::new(move |stage, dest| {
                // The real native renderer/history verification already ran.
                assert_eq!(fs::read(stage.join(ARTWORK_FILE)).unwrap(), expected);
                fs::create_dir(dest).unwrap();
                *slot.borrow_mut() =
                    Some((stage.to_path_buf(), dest.to_path_buf(), DuplicateDir::capture(dest).unwrap()));
            }),
            || store.copy_earlier_version(text(&source), offer.clone()),
        );
        assert!(got.is_none());
        let (stage, dest, foreign) = saw.borrow_mut().take().expect("actual publication boundary");
        assert!(!stage.exists(), "ordinary exact owned failed stage was cleaned");
        foreign.verify().unwrap();
        assert!(fs::read_dir(&dest).unwrap().next().is_none());
        drop(foreign);
        fs::remove_dir(&dest).unwrap();
        assert_eq!(store.list(None).len(), 1);
        assert_eq!(fs::read(source.join(ARTWORK_FILE)).unwrap(), original);
        assert_eq!(fs::read(kept.join(ARTWORK_FILE)).unwrap(), earlier);
        assert_eq!(fs::read(kept.join("kept.txt")).unwrap(), note);
        assert_eq!(store.earlier_copy_offer(text(&source)), Some(offer.clone()));
        let publication = store.copy_earlier_version_receipt(text(&source), offer).expect("exact native retry");
        let copy = PathBuf::from(publication.path());
        assert!(publication.artwork(&store).is_some(), "worker returned its actual pinned publication");
        assert_ne!(copy, source);
        assert_eq!(copy.parent(), Some(root.as_path()));
        assert_eq!(fs::read(copy.join(ARTWORK_FILE)).unwrap(), earlier);
        let recovered = opened(&copy, &gpu);
        assert_eq!(recovered.canvas_thumbnail(12).unwrap(), exact);
        drop(recovered);
        assert_eq!(store.list(None).len(), 2);
        assert_eq!(gpu.errors(), 0);
        // A valid replacement at the same pathname, even with precisely identical marker
        // bytes, is not the artwork this worker published.
        assert!(publication.still_current(&store));
        let retained = base.join("retained-published-copy");
        fs::rename(&copy, &retained).unwrap();
        fs::create_dir(&copy).unwrap();
        fs::write(copy.join(ARTWORK_FILE), &earlier).unwrap();
        assert!(store.published_artwork_at(publication.path()).is_some());
        assert!(publication.artwork(&store).is_none());
        assert!(!publication.still_current(&store));
        drop(publication);
        assert_eq!(fs::read(copy.join(ARTWORK_FILE)).unwrap(), earlier);
        assert_eq!(fs::read(retained.join(ARTWORK_FILE)).unwrap(), earlier);
        assert_eq!(fs::read(source.join(ARTWORK_FILE)).unwrap(), original);
        drop(store);
        fs::remove_dir_all(base).unwrap();
    }

    #[cfg(any(target_os = "linux", target_os = "android", target_os = "macos", target_os = "ios"))]
    #[test]
    fn actual_gallery_earlier_copy_refuses_substituted_stage_preserves_both_trees() {
        use crate::history_size_tests::{gpu, new_canvas, opened, text};
        use std::{cell::RefCell, rc::Rc};
        let gpu = gpu().expect("actual native earlier-copy renderer required");
        let base = std::env::temp_dir().join(format!("menrva-earlier-substitute-{}", fresh_name()));
        let root = base.join("gallery");
        let retained = base.join("retained-stage");
        fs::create_dir_all(&root).unwrap();
        let store = ArtworkStore::open(text(&root));
        let source = PathBuf::from(store.new_folder(None));
        let canvas = new_canvas(&gpu, 12, 10);
        canvas
            .insert_image(crate::ThumbnailImage { width: 12, height: 10, rgba: [111, 34, 60, 255].repeat(120) }, false)
            .unwrap();
        let exact = canvas.canvas_thumbnail(12).unwrap();
        assert!(canvas.save_if_idle(text(&source)).unwrap());
        drop(canvas);
        assert!(crate::previous::keep(&source, crate::previous::Why::Opened).unwrap());
        let kept = source.join(crate::previous::FOLDER);
        let original = fs::read(source.join(ARTWORK_FILE)).unwrap();
        let earlier = fs::read(kept.join(ARTWORK_FILE)).unwrap();
        let note = fs::read(kept.join("kept.txt")).unwrap();
        let offer = store.earlier_copy_offer(text(&source)).unwrap();

        let saw = Rc::new(RefCell::new(None));
        let slot = saw.clone();
        let kept_path = retained.clone();
        let expected = earlier.clone();
        let got = earlier_copy_hook::with_before_publish(
            Box::new(move |stage, dest| {
                assert_eq!(fs::read(stage.join(ARTWORK_FILE)).unwrap(), expected);
                let held = DuplicateDir::capture(stage).unwrap();
                fs::rename(stage, &kept_path).unwrap();
                held.verify_at(&kept_path).unwrap();
                fs::create_dir(stage).unwrap();
                fs::write(stage.join("foreign"), b"unrelated replacement after verification").unwrap();
                *slot.borrow_mut() =
                    Some((stage.to_path_buf(), dest.to_path_buf(), held, DuplicateDir::capture(stage).unwrap()));
            }),
            || store.copy_earlier_version(text(&source), offer.clone()),
        );
        assert!(got.is_none());
        let (replacement, dest, held, foreign) = saw.borrow_mut().take().expect("actual publication boundary");
        assert!(!dest.exists());
        held.verify_at(&retained).unwrap();
        foreign.verify().unwrap();
        assert_eq!(fs::read(retained.join(ARTWORK_FILE)).unwrap(), earlier);
        assert_eq!(fs::read(replacement.join("foreign")).unwrap(), b"unrelated replacement after verification");
        assert_eq!(store.list(None).len(), 1);
        assert_eq!(fs::read(source.join(ARTWORK_FILE)).unwrap(), original);
        assert_eq!(fs::read(kept.join(ARTWORK_FILE)).unwrap(), earlier);
        assert_eq!(fs::read(kept.join("kept.txt")).unwrap(), note);
        assert_eq!(store.earlier_copy_offer(text(&source)), Some(offer.clone()));
        let copy = PathBuf::from(store.copy_earlier_version(text(&source), offer).expect("exact retry"));
        assert_ne!(copy, source);
        assert_eq!(fs::read(copy.join(ARTWORK_FILE)).unwrap(), earlier);
        let recovered = opened(&copy, &gpu);
        assert_eq!(recovered.canvas_thumbnail(12).unwrap(), exact);
        drop(recovered);
        assert_eq!(store.list(None).len(), 2);
        assert_eq!(gpu.errors(), 0);
        // Successful retry cannot clean either uncertain tree.
        held.verify_at(&retained).unwrap();
        foreign.verify().unwrap();
        assert_eq!(fs::read(replacement.join("foreign")).unwrap(), b"unrelated replacement after verification");
        drop(held);
        drop(foreign);
        drop(store);
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn sorted_unreadable_membership_matches_old_contains_with_duplicates_and_unicode() {
        let cases: Vec<Vec<String>> = (0..81)
            .map(|mut code| {
                let mut case = Vec::new();
                for token in ["a", "a/b", "e\u{301}", "é"] {
                    for _ in 0..code % 3 {
                        case.push(token.to_owned());
                    }
                    code /= 3;
                }
                case.sort();
                case
            })
            .collect();
        for names in &cases {
            for told in &cases {
                UNREADABLE_MEMBERSHIP_COMPARISONS.with(|c| c.set(0));
                assert_eq!(has_untold_unreadable(names, told), !names.iter().all(|n| told.contains(n)));
                assert!(UNREADABLE_MEMBERSHIP_COMPARISONS.with(|c| c.get()) <= names.len() + told.len());
            }
        }
        // Large unchanged membership with obsolete interleaved receipts:
        // instrument the previous repeated search at the exact string
        // comparison boundary, not a fabricated elapsed-time estimate.
        const N: usize = 2048;
        let names: Vec<_> = (0..N).map(|i| format!("art-{i:05}")).collect();
        let told: Vec<_> = names.iter().flat_map(|n| [n.clone(), format!("{n}-removed")]).collect();
        let mut old_comparisons = 0;
        assert!(names.iter().all(|name| told.iter().any(|old| {
            old_comparisons += 1;
            old == name
        })));
        assert_eq!(old_comparisons, N * N);
        UNREADABLE_MEMBERSHIP_COMPARISONS.with(|c| c.set(0));
        assert!(!has_untold_unreadable(&names, &told));
        assert_eq!(UNREADABLE_MEMBERSHIP_COMPARISONS.with(|c| c.get()), 3 * N - 2);
        // A missing name between two known names must still report new.
        let mut changed = names.clone();
        changed.push("art-00002-missing".to_owned());
        changed.sort();
        assert!(has_untold_unreadable(&changed, &told));
    }

    #[test]
    fn unreadable_notice_equality_repair_new_damage_and_failed_receipt_preserve_semantics() {
        use crate::storage::{FullDisk, simulated};
        let _one = simulated::ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        simulated::fresh();
        let root = std::env::temp_dir().join(format!("menrva-unreadable-notices-{}", fresh_name()));
        fs::create_dir(&root).unwrap();
        struct Clean(PathBuf);
        impl Drop for Clean {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let _clean = Clean(root.clone());
        let good = br#"{"name":"Artwork","document":{"width":16,"height":8}}"#;
        let damaged = b"{\"name\":\"incomplete";
        let loose = root.join("loose");
        let stack = root.join("stack");
        let inside = stack.join("inside");
        fs::create_dir_all(&loose).unwrap();
        fs::create_dir_all(&inside).unwrap();
        fs::write(stack.join(STACK_FILE), r#"{"name":"Study"}"#).unwrap();
        for dir in [&loose, &inside] {
            fs::write(dir.join(ARTWORK_FILE), damaged).unwrap();
        }
        fs::create_dir(loose.join("previous")).unwrap();
        fs::write(loose.join("previous/artwork.json"), good).unwrap();
        fs::write(loose.join("thumbnail.png"), b"retained public preview").unwrap();
        let order = b"stack\nloose\n";
        fs::write(root.join(ORDER_FILE), order).unwrap();
        let store = ArtworkStore::reading(root.clone());
        let receipt = root.join(UNREADABLE_TOLD);

        // Trimmed/reordered old lines already cover the exact sorted current
        // names. Equality means no write, even on a full disk, and no
        // additional membership comparisons. Existing raw receipt untouched.
        let old_receipt = b" stack/inside \n\n loose \n";
        fs::write(&receipt, old_receipt).unwrap();
        let full = FullDisk::at(&root, 0);
        UNREADABLE_MEMBERSHIP_COMPARISONS.with(|c| c.set(0));
        assert_eq!(store.take_unreadable_said(), None);
        assert_eq!(UNREADABLE_MEMBERSHIP_COMPARISONS.with(|c| c.get()), 0);
        assert_eq!(full.refused(), 0);
        assert_eq!(fs::read(&receipt).unwrap().as_slice(), old_receipt);
        drop(full);

        // Duplicated/obsolete old receipts are normalized exactly as before
        // but contain both known names, so there is no new warning.
        fs::write(&receipt, b"stack/inside\nold\nloose\nstack/inside\n").unwrap();
        UNREADABLE_MEMBERSHIP_COMPARISONS.with(|c| c.set(0));
        assert_eq!(store.take_unreadable_said(), None);
        assert_eq!(UNREADABLE_MEMBERSHIP_COMPARISONS.with(|c| c.get()), 4);
        assert_eq!(fs::read(&receipt).unwrap().as_slice(), b"loose\nstack/inside\n");
        // Repairs remove rows from the saved notice without another warning;
        // even the empty receipt is written as before.
        fs::write(loose.join(ARTWORK_FILE), good).unwrap();
        assert_eq!(store.take_unreadable_said(), None);
        assert_eq!(fs::read(&receipt).unwrap().as_slice(), b"stack/inside\n");
        fs::write(inside.join(ARTWORK_FILE), good).unwrap();
        assert_eq!(store.take_unreadable_said(), None);
        assert!(fs::read(&receipt).unwrap().is_empty());
        fs::write(loose.join(ARTWORK_FILE), damaged).unwrap();
        assert_eq!(store.take_unreadable_said(), Some(unreadable_said(1, &loose)));
        assert_eq!(store.take_unreadable_said(), None);
        assert_eq!(fs::read(&receipt).unwrap().as_slice(), b"loose\n");

        // New damage still reports all damaged artworks, even if persisting
        // the updated receipt fails. Retained good receipt permits retry.
        let second = root.join("second");
        fs::create_dir(&second).unwrap();
        fs::write(second.join(ARTWORK_FILE), damaged).unwrap();
        let full = FullDisk::at(&root, 0);
        assert_eq!(store.take_unreadable_said(), Some(unreadable_said(2, &root)));
        assert!(full.refused() > 0);
        assert_eq!(fs::read(&receipt).unwrap().as_slice(), b"loose\n");
        full.make_room(1024);
        assert_eq!(store.take_unreadable_said(), Some(unreadable_said(2, &root)));
        assert_eq!(fs::read(&receipt).unwrap().as_slice(), b"loose\nsecond\n");
        assert_eq!(store.take_unreadable_said(), None);
        drop(full);
        simulated::fresh();
        assert_eq!(fs::read(loose.join(ARTWORK_FILE)).unwrap().as_slice(), damaged);
        assert_eq!(fs::read(loose.join("previous/artwork.json")).unwrap().as_slice(), good);
        assert_eq!(fs::read(loose.join("thumbnail.png")).unwrap().as_slice(), b"retained public preview");
        assert_eq!(fs::read(second.join(ARTWORK_FILE)).unwrap().as_slice(), damaged);
        assert_eq!(fs::read(inside.join(ARTWORK_FILE)).unwrap().as_slice(), good);
        assert_eq!(fs::read(root.join(ORDER_FILE)).unwrap().as_slice(), order);
    }

    #[test]
    fn failed_mobile_import_discards_only_the_exact_marker_only_reservation() {
        let root = std::env::temp_dir().join(format!("menrva-import-reservation-{}", fresh_name()));
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(root.clone());
        let store = ArtworkStore::open_keeping_empty_stacks(root.to_string_lossy().into_owned());
        let destination = store.capture_new_artwork_destination(None).unwrap();
        let reserve = || {
            let receipt = store.reserve_new_artwork_for_import(destination.clone()).unwrap();
            let path = PathBuf::from(store.reserved_new_artwork_path(receipt.clone()).unwrap());
            (receipt, path)
        };
        let (empty, empty_path) = reserve();
        assert!(store.discard_new_artwork_reservation(empty.clone()));
        assert!(!empty_path.exists());
        assert!(store.reserved_new_artwork_path(empty.clone()).is_none());
        assert!(!store.discard_new_artwork_reservation(empty));

        let (partial, partial_path) = reserve();
        fs::create_dir(partial_path.join("unknown")).unwrap();
        fs::write(partial_path.join("unknown/bytes"), b"recoverable partial or foreign").unwrap();
        assert!(!store.discard_new_artwork_reservation(partial));
        assert_eq!(fs::read(partial_path.join("unknown/bytes")).unwrap(), b"recoverable partial or foreign");
        assert_eq!(fs::read_to_string(partial_path.join(UNSAVED)).unwrap(), std::process::id().to_string());

        let (marker_changed, marker_path) = reserve();
        fs::rename(marker_path.join(UNSAVED), root.join("old-reservation-note")).unwrap();
        fs::write(marker_path.join(UNSAVED), std::process::id().to_string()).unwrap();
        assert!(store.reserved_new_artwork_path(marker_changed.clone()).is_none());
        assert!(!store.discard_new_artwork_reservation(marker_changed));
        assert_eq!(fs::read_to_string(marker_path.join(UNSAVED)).unwrap(), std::process::id().to_string());

        let (changed, path) = reserve();
        let moved = root.join("retired-import-reservation");
        fs::rename(&path, &moved).unwrap();
        let sentinel = PathBuf::from(artwork(&store, "Replacement sentinel", None));
        artwork_made(&sentinel);
        fs::write(sentinel.join("preserve.bin"), b"replacement artwork bytes").unwrap();
        let original_document = fs::read(sentinel.join(ARTWORK_FILE)).unwrap();
        fs::rename(&sentinel, &path).unwrap();
        assert!(store.reserved_new_artwork_path(changed.clone()).is_none());
        assert!(!store.discard_new_artwork_reservation(changed));
        assert_eq!(read_artwork(&path).unwrap().name, "Replacement sentinel");
        assert_eq!(fs::read(path.join(ARTWORK_FILE)).unwrap(), original_document);
        assert_eq!(fs::read(path.join("preserve.bin")).unwrap(), b"replacement artwork bytes");
        assert_eq!(fs::read_to_string(moved.join(UNSAVED)).unwrap(), std::process::id().to_string());
    }

    #[test]
    fn reviewed_legacy_archive_fallback_and_open_remain_on_original_reservation() {
        let root = std::env::temp_dir().join(format!("menrva-legacy-import-{}", fresh_name()));
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(root.clone());
        let store = ArtworkStore::open_keeping_empty_stacks(root.to_string_lossy().into_owned());
        let destination = store.capture_new_artwork_destination(None).unwrap();
        let reserve = || {
            let receipt = store.reserve_new_artwork_for_import(destination.clone()).unwrap();
            let path = PathBuf::from(store.reserved_new_artwork_path(receipt.clone()).unwrap());
            (receipt, path)
        };
        let path = root.join("package.zip");
        let mut zip = menrva_engine::zip::ZipWriter::new();
        zip.add("Document.archive", b"not a legacy artwork");
        fs::write(&path, zip.finish()).unwrap();
        let (other, other_path) = reserve();
        assert!(!store.unpack_reserved_legacy_artwork(other.clone(), path.to_string_lossy().into_owned()));
        assert_eq!(store.reserved_new_artwork_path(other.clone()).as_deref(), other_path.to_str());
        assert!(store.discard_new_artwork_reservation(other));

        let legacy = root.join("legacy.zip");
        let mut zip = menrva_engine::zip::ZipWriter::new();
        let document = br#"{"name":"Legacy retained","document":{"width":64,"height":32}}"#;
        zip.add(ARTWORK_FILE, document);
        zip.add("layers/1.png", b"x");
        fs::write(&legacy, zip.finish()).unwrap();
        let legacy = legacy.to_string_lossy().into_owned();
        let (partial, partial_path) = reserve();
        let full = crate::storage::simulated::FullDisk::at(&partial_path, 1);
        assert!(!store.unpack_reserved_legacy_artwork(partial.clone(), legacy.clone()));
        assert!(full.refused() > 0);
        drop(full);
        assert_eq!(fs::read(partial_path.join("layers/1.png")).unwrap(), b"x");
        assert!(!partial_path.join(ARTWORK_FILE).exists());
        assert!(store.reserved_new_artwork_path(partial.clone()).is_none());
        assert!(store.capture_reserved_import_open(partial.clone()).is_none());
        assert!(!store.discard_new_artwork_reservation(partial));
        assert_eq!(fs::read(partial_path.join("layers/1.png")).unwrap(), b"x");

        let (fresh, fresh_path) = reserve();
        assert!(store.unpack_reserved_legacy_artwork(fresh.clone(), legacy));
        let review = store.capture_reserved_import_open(fresh.clone()).unwrap();
        assert_eq!(review.artwork().name, "Legacy retained");
        assert!(store.mobile_open_current(review.clone()));
        let retired = root.join("saved-legacy-original");
        fs::rename(&fresh_path, &retired).unwrap();
        let replacement = PathBuf::from(artwork(&store, "Replacement", None));
        artwork_made(&replacement);
        fs::write(replacement.join("sentinel"), b"leave this").unwrap();
        fs::rename(&replacement, &fresh_path).unwrap();
        assert!(!store.mobile_open_current(review));
        assert!(store.capture_reserved_import_open(fresh.clone()).is_none());
        assert!(!store.discard_new_artwork_reservation(fresh));
        assert_eq!(fs::read(fresh_path.join("sentinel")).unwrap(), b"leave this");
        assert_eq!(fs::read(retired.join(ARTWORK_FILE)).unwrap(), document);
    }

    #[test]
    fn reserved_import_keeps_the_first_manifest_even_if_only_the_document_is_replaced() {
        let root = std::env::temp_dir().join(format!("menrva-import-manifest-owner-{}", fresh_name()));
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(root.clone());
        let store = ArtworkStore::open_keeping_empty_stacks(root.to_string_lossy().into_owned());
        let destination = store.capture_new_artwork_destination(None).unwrap();
        let reservation = store.reserve_new_artwork_for_import(destination).unwrap();
        let path = PathBuf::from(store.reserved_new_artwork_path(reservation.clone()).unwrap());
        // Before successful publication, a missing review is not a replacement
        // of an already admitted publication.
        assert!(store.capture_reserved_import_open(reservation.clone()).is_none());
        let archive = root.join("source.zip");
        let original = br#"{"name":"Original import","document":{"width":32,"height":16}}"#;
        let replacement = br#"{"name":"Replacement in same directory","document":{"width":32,"height":16}}"#;
        let mut zip = menrva_engine::zip::ZipWriter::new();
        zip.add(ARTWORK_FILE, original);
        zip.add("layers/1.png", b"retained source layer");
        fs::write(&archive, zip.finish()).unwrap();
        assert!(store.unpack_reserved_legacy_artwork(reservation.clone(), archive.to_string_lossy().into_owned()));
        let first = store.capture_reserved_import_open(reservation.clone()).unwrap();
        let again = store.capture_reserved_import_open(reservation.clone()).unwrap();
        assert!(Arc::ptr_eq(&first, &again));
        assert_eq!(first.artwork().name, "Original import");
        assert!(store.mobile_open_current(first.clone()));
        // Dropping the caller's returned handles does not retire the opening
        // identity owned by the import reservation.
        let retained = Arc::downgrade(&first);
        drop(again);
        drop(first);
        assert!(retained.upgrade().is_some());
        let retired = root.join("retained-original-document");
        fs::rename(path.join(ARTWORK_FILE), &retired).unwrap();
        fs::write(path.join(ARTWORK_FILE), replacement).unwrap();
        assert_eq!(fs::read(path.join("layers/1.png")).unwrap(), b"retained source layer");
        let first = retained.upgrade().unwrap();
        assert!(!store.mobile_open_current(first.clone()));
        assert!(store.open_mobile_reviewed(first).is_err());
        // This is a genuinely different, valid Gallery manifest, not an
        // unreadable file. A fresh ordinary Gallery admission may review it;
        // the already admitted import has no right to do so.
        let ordinary = store.capture_mobile_open_at(path.to_string_lossy().into_owned()).unwrap();
        assert_eq!(ordinary.artwork().name, "Replacement in same directory");
        assert!(store.mobile_open_current(ordinary));
        assert!(store.capture_reserved_import_open(reservation.clone()).is_none());
        assert!(!store.discard_new_artwork_reservation(reservation));
        assert_eq!(fs::read(retired).unwrap(), original);
        assert_eq!(fs::read(path.join(ARTWORK_FILE)).unwrap(), replacement);
    }

    #[test]
    fn reviewed_model_import_failure_retains_written_prefix_and_never_publishes_document() {
        let root = std::env::temp_dir().join(format!("menrva-reviewed-model-import-{}", fresh_name()));
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(root.clone());
        let store = ArtworkStore::open_keeping_empty_stacks(root.to_string_lossy().into_owned());
        let destination = store.capture_new_artwork_destination(None).unwrap();
        let reserve = || {
            let receipt = store.reserve_new_artwork_for_import(destination.clone()).unwrap();
            let path = PathBuf::from(store.reserved_new_artwork_path(receipt.clone()).unwrap());
            (receipt, path)
        };
        let archive = root.join("fixture.zip");
        let mut zip = menrva_engine::zip::ZipWriter::new();
        // Document intentionally first in source, but never published
        // before all other reviewed extraction members have succeeded.
        let document = br#"{"name":"Model fixture","document":{"width":64,"height":32}}"#;
        zip.add(ARTWORK_FILE, document);
        zip.add("model.obj", b"x");
        fs::write(&archive, zip.finish()).unwrap();
        let source = archive.to_string_lossy().into_owned();
        let (partial, partial_path) = reserve();
        let full = crate::storage::simulated::FullDisk::at(&partial_path, 1);
        assert!(!store.unpack_reserved_model_artwork(partial.clone(), source.clone()));
        assert!(full.refused() > 0);
        drop(full);
        assert_eq!(fs::read(partial_path.join("model.obj")).unwrap(), b"x");
        assert!(!partial_path.join(ARTWORK_FILE).exists());
        assert!(partial_path.join(UNSAVED).is_file());
        assert!(store.reserved_new_artwork_path(partial.clone()).is_none());
        assert!(!store.discard_new_artwork_reservation(partial));
        assert_eq!(fs::read(partial_path.join("model.obj")).unwrap(), b"x");
        let (fresh, fresh_path) = reserve();
        assert!(store.unpack_reserved_model_artwork(fresh.clone(), source));
        assert_eq!(fs::read(fresh_path.join(ARTWORK_FILE)).unwrap(), document);
        assert_eq!(fs::read(fresh_path.join("model.obj")).unwrap(), b"x");
        assert!(!fresh_path.join(UNSAVED).exists());
        assert!(!store.discard_new_artwork_reservation(fresh));
        assert_eq!(read_artwork(&fresh_path).unwrap().name, "Model fixture");
    }

    #[test]
    fn mobile_creation_destination_reserves_only_the_original_container() {
        let root = std::env::temp_dir().join(format!("menrva-mobile-destination-{}", fresh_name()));
        let store = ArtworkStore::open_keeping_empty_stacks(root.to_string_lossy().into_owned());
        let a = artwork(&store, "A", None);
        let b = artwork(&store, "B", None);
        let stack = store.stack(vec![a, b]);
        let first = store.capture_new_artwork_destination(Some(stack.clone())).unwrap();
        let root_choice = store.capture_new_artwork_destination(None).unwrap();
        let occupied = Path::new(&stack).join(fresh_name());
        fs::create_dir(&occupied).unwrap();
        fs::write(occupied.join("foreign"), b"untouched").unwrap();
        let name = fresh_name();
        let occupied_name = name_of(&occupied);
        let mut names = [occupied_name, name.clone()].into_iter();
        let reserved = store.reserve_creation_destination(&first, || names.next().unwrap()).unwrap();
        assert_eq!(reserved, Path::new(&stack).join(name));
        assert_eq!(fs::read_to_string(reserved.join(UNSAVED)).unwrap(), std::process::id().to_string());
        assert_eq!(fs::read(occupied.join("foreign")).unwrap(), b"untouched");
        assert!(!occupied.join(UNSAVED).exists());
        let root_new = store.reserve_new_artwork(root_choice.clone()).unwrap();
        assert_eq!(Path::new(&root_new).parent(), Some(root.as_path()));
        // A later batch member still belongs to A, not the route now shown.
        let another = store.reserve_new_artwork(first.clone()).unwrap();
        assert_eq!(Path::new(&another).parent(), Some(Path::new(&stack)));

        // Marker write failure must not offer an unreserved path or touch an occupied leaf.
        let failed_name = fresh_name();
        let full = crate::storage::simulated::FullDisk::at(Path::new(&stack), 0);
        assert!(store.reserve_creation_destination(&first, || failed_name.clone()).is_err());
        assert!(full.refused() > 0);
        drop(full);
        assert!(!Path::new(&stack).join(failed_name).join(ARTWORK_FILE).exists());
        assert_eq!(fs::read(occupied.join("foreign")).unwrap(), b"untouched");

        let retired = root.join("retired-stack");
        fs::rename(&stack, &retired).unwrap();
        assert!(store.reserve_new_artwork(first.clone()).is_err());
        fs::create_dir(&stack).unwrap();
        fs::write(Path::new(&stack).join(STACK_FILE), br#"{"name":"Stack"}"#).unwrap();
        assert!(store.reserve_new_artwork(first).is_err(), "same pathname is not the admitted container");
        assert_eq!(fs::read_dir(&stack).unwrap().count(), 1);
        assert_eq!(fs::read(retired.join(name_of(&occupied)).join("foreign")).unwrap(), b"untouched");
        let replacement = store.capture_new_artwork_destination(Some(stack.clone())).unwrap();
        assert!(store.reserve_new_artwork(replacement).unwrap().starts_with(&stack));
        assert!(
            store
                .capture_new_artwork_destination(Some(retired.join("not-a-stack").to_string_lossy().into_owned()))
                .is_none()
        );
        let read_only = ArtworkStore::for_reading(store.root());
        assert!(read_only.reserve_new_artwork(root_choice).is_err());
        drop(read_only);
        drop(store);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn fresh_names_differ() {
        let (a, b) = (fresh_name(), fresh_name());
        assert_ne!(a, b);
        assert_eq!(a.len(), 36);
    }

    fn artwork(store: &ArtworkStore, name: &str, folder: Option<String>) -> String {
        let dir = store.new_folder(folder);
        let json = serde_json::json!({ "name": name, "document": { "width": 64, "height": 32 } });
        fs::write(Path::new(&dir).join(ARTWORK_FILE), json.to_string()).unwrap();
        dir
    }

    fn shown(store: &ArtworkStore, folder: Option<String>) -> Vec<String> {
        store
            .list(folder)
            .into_iter()
            .map(|e| match e {
                GalleryEntry::Artwork { artwork } => artwork.name,
                GalleryEntry::Stack { name, artworks, .. } => {
                    format!("{name}[{}]", artworks.iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join(","))
                }
            })
            .collect()
    }

    /// [`shown`] with each stack's artworks in name order (two made in the same moment have no
    /// order of their own), the entries too.
    fn shown_sorted(store: &ArtworkStore) -> Vec<String> {
        let mut entries: Vec<String> = store
            .list(None)
            .into_iter()
            .map(|e| match e {
                GalleryEntry::Artwork { artwork } => artwork.name,
                GalleryEntry::Stack { name, artworks, .. } => {
                    let mut names: Vec<&str> = artworks.iter().map(|a| a.name.as_str()).collect();
                    names.sort_unstable();
                    format!("{name}[{}]", names.join(","))
                }
            })
            .collect();
        entries.sort();
        entries
    }

    #[test]
    fn mobile_gallery_list_status_distinguishes_verified_empty_missing_and_incomplete_stack() {
        let (root, store, dirs) = mixed_gallery();
        let two = &dirs["Two"];
        let at = Path::new(two);
        let populated = store.list_with_status(Some(two.clone()));
        assert!(populated.complete && !populated.empty_stack && !populated.missing_stack);
        assert_eq!(populated.entries.len(), 1);
        assert_eq!(populated.entries, store.list(Some(two.clone())));
        let art = PathBuf::from(populated.entries[0].dir());
        let saved_order = fs::read(at.join(ORDER_FILE)).unwrap();
        // The actual owned stack still has an artwork. A failed inventory with no returned
        // rows must never be represented as the stack having been emptied or removed.
        listing_hook::with_missing(at, art.file_name().unwrap(), || {
            let hidden = store.list_with_status(Some(two.clone()));
            assert!(hidden.entries.is_empty());
            assert!(!hidden.complete && !hidden.empty_stack && !hidden.missing_stack);
        });
        assert!(art.join(ARTWORK_FILE).is_file());
        assert_eq!(fs::read(at.join(ORDER_FILE)).unwrap(), saved_order);

        let saved_header = fs::read(art.join(ARTWORK_FILE)).unwrap();
        fs::write(art.join(ARTWORK_FILE), b"damaged header").unwrap();
        let damaged = store.list_with_status(Some(two.clone()));
        assert!(damaged.entries.is_empty() && !damaged.empty_stack && !damaged.missing_stack);
        fs::write(art.join(ARTWORK_FILE), saved_header).unwrap();

        let empty = store.stack(vec![]);
        let empty_status = store.list_with_status(Some(empty.clone()));
        assert!(
            empty_status.entries.is_empty()
                && empty_status.complete
                && empty_status.empty_stack
                && !empty_status.missing_stack
        );
        assert!(store.delete(empty.clone()));
        let absent = store.list_with_status(Some(empty));
        assert!(absent.entries.is_empty() && !absent.complete && !absent.empty_stack);
        #[cfg(any(unix, windows))]
        assert!(absent.missing_stack);

        // A real directory with an unavailable descriptor is still not a verified missing stack.
        let one = &dirs["One"];
        let marker = Path::new(one).join(STACK_FILE);
        fs::remove_file(&marker).unwrap();
        let incomplete = store.list_with_status(Some(one.clone()));
        assert!(!incomplete.complete && !incomplete.empty_stack && !incomplete.missing_stack);
        assert!(Path::new(one).is_dir());
        let foreign = root.with_extension("foreign");
        let unowned = store.list_with_status(Some(foreign.to_string_lossy().into_owned()));
        assert!(!unowned.complete && !unowned.empty_stack && !unowned.missing_stack);
        let nested = at.join("absent-child");
        let unowned = store.list_with_status(Some(nested.to_string_lossy().into_owned()));
        assert!(!unowned.complete && !unowned.empty_stack && !unowned.missing_stack);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn read_only_gallery_order_and_completeness_use_one_actual_late_observation() {
        let root = std::env::temp_dir().join(format!("menrva-reading-order-{}", fresh_name()));
        fs::create_dir(&root).unwrap();
        struct Clean(PathBuf);
        impl Drop for Clean {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let _clean = Clean(root.clone());
        let header = br#"{"name":"Saved artwork","document":{"width":64,"height":32}}"#;
        for name in ["first", "second"] {
            fs::create_dir(root.join(name)).unwrap();
            fs::write(root.join(name).join(ARTWORK_FILE), header).unwrap();
        }
        fs::write(root.join("first/thumbnail.png"), b"retained preview").unwrap();
        let order = root.join(ORDER_FILE);
        fs::write(&order, b"first\nsecond\n").unwrap();
        let read = ArtworkStore::reading(root.clone());
        let row_names =
            |entries: &[GalleryEntry]| entries.iter().map(|row| name_of(Path::new(row.dir()))).collect::<Vec<_>>();
        let reset = || LISTING_ORDER_OBSERVATIONS.with(|n| n.set(0));
        let observations = || LISTING_ORDER_OBSERVATIONS.with(|n| n.get());

        reset();
        let normal = read.list_with_status(None);
        assert!(normal.complete);
        assert_eq!(row_names(&normal.entries), ["first", "second"]);
        assert_eq!(observations(), 1);
        assert_eq!(fs::read(&order).unwrap(), b"first\nsecond\n");

        // The real row observer runs after a published header was read.
        // A late order refusal used to fall back to an unordered projection
        // while keeping the earlier order read's successful status.
        reset();
        let mut changed = false;
        let (rows, complete) = read.entries_observed(&root, false, &mut |_, _, entry| {
            if entry.is_some() && !changed {
                fs::write(&order, [0xff]).unwrap();
                changed = true;
            }
        });
        assert!(changed);
        assert!(!complete);
        assert_eq!(observations(), 1);
        let mut shown = row_names(&rows);
        shown.sort();
        assert_eq!(shown, ["first", "second"]);
        assert_eq!(fs::read(&order).unwrap(), [0xff]);

        // Conversely the actual readable order at projection time is
        // authoritative, even if no readable order existed at entry.
        reset();
        let mut changed = false;
        let (rows, complete) = read.entries_observed(&root, false, &mut |_, _, entry| {
            if entry.is_some() && !changed {
                fs::write(&order, b"second\nfirst\n").unwrap();
                changed = true;
            }
        });
        assert!(changed && complete);
        assert_eq!(observations(), 1);
        assert_eq!(row_names(&rows), ["second", "first"]);
        assert_eq!(fs::read(&order).unwrap(), b"second\nfirst\n");

        // An actually absent order is still the existing valid
        // first-listing case, with no file created by the reader.
        fs::remove_file(&order).unwrap();
        reset();
        let absent = read.list_with_status(None);
        assert!(absent.complete && !absent.empty_stack && !absent.missing_stack);
        let mut shown = row_names(&absent.entries);
        shown.sort();
        assert_eq!(shown, ["first", "second"]);
        assert_eq!(observations(), 1);
        assert!(!order.exists());
        for name in ["first", "second"] {
            assert_eq!(fs::read(root.join(name).join(ARTWORK_FILE)).unwrap(), header);
        }
        assert_eq!(fs::read(root.join("first/thumbnail.png")).unwrap(), b"retained preview");
    }

    #[test]
    fn read_only_gallery_child_order_refusal_propagates_without_treating_stack_as_empty() {
        let root = std::env::temp_dir().join(format!("menrva-reading-child-order-{}", fresh_name()));
        let stack = root.join("stack");
        fs::create_dir_all(&stack).unwrap();
        struct Clean(PathBuf);
        impl Drop for Clean {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let _clean = Clean(root.clone());
        let header = br#"{"name":"Saved artwork","document":{"width":64,"height":32}}"#;
        fs::write(stack.join(STACK_FILE), br#"{"name":"Saved stack"}"#).unwrap();
        for name in ["first", "second"] {
            fs::create_dir(stack.join(name)).unwrap();
            fs::write(stack.join(name).join(ARTWORK_FILE), header).unwrap();
        }
        let root_order = root.join(ORDER_FILE);
        let child_order = stack.join(ORDER_FILE);
        fs::write(&root_order, b"stack\n").unwrap();
        fs::write(&child_order, b"first\nsecond\n").unwrap();
        let read = ArtworkStore::reading(root.clone());
        LISTING_ORDER_OBSERVATIONS.with(|n| n.set(0));
        let mut changed = false;
        let (rows, complete) = read.entries_observed(&root, false, &mut |path, _, entry| {
            if path.parent() == Some(stack.as_path()) && entry.is_some() && !changed {
                fs::write(&child_order, [0xff]).unwrap();
                changed = true;
            }
        });
        assert!(changed && !complete);
        assert_eq!(LISTING_ORDER_OBSERVATIONS.with(|n| n.get()), 2, "one read per actual container");
        let [GalleryEntry::Stack { artworks, .. }] = rows.as_slice() else {
            panic!("the existing stack remains visible")
        };
        assert_eq!(artworks.len(), 2);
        assert_eq!(fs::read(&root_order).unwrap(), b"stack\n");
        assert_eq!(fs::read(&child_order).unwrap(), [0xff]);

        let requested = Some(stack.to_string_lossy().into_owned());
        LISTING_ORDER_OBSERVATIONS.with(|n| n.set(0));
        let status = read.list_with_status(requested.clone());
        assert!(!status.complete && !status.empty_stack && !status.missing_stack);
        assert_eq!(status.entries.len(), 2);
        assert_eq!(LISTING_ORDER_OBSERVATIONS.with(|n| n.get()), 1);
        fs::write(&child_order, b"second\nfirst\n").unwrap();
        let recovered = read.list_with_status(requested);
        assert!(recovered.complete && !recovered.empty_stack && !recovered.missing_stack);
        assert_eq!(
            recovered.entries.iter().map(|e| name_of(Path::new(e.dir()))).collect::<Vec<_>>(),
            ["second", "first"]
        );
        assert_eq!(fs::read(&child_order).unwrap(), b"second\nfirst\n");
        assert_eq!(fs::read(&root_order).unwrap(), b"stack\n");
        for name in ["first", "second"] {
            assert_eq!(fs::read(stack.join(name).join(ARTWORK_FILE)).unwrap(), header);
        }
    }

    #[test]
    fn a_phone_gallery_keeps_a_stack_emptied_and_takes_artworks_into_it_again() {
        let root = std::env::temp_dir().join(format!("procraft-keep-{}-{}", std::process::id(), fresh_name()));
        let store = ArtworkStore::open_keeping_empty_stacks(root.to_string_lossy().into_owned());
        let stack = store.stack(vec![artwork(&store, "A", None), artwork(&store, "B", None)]);
        artwork(&store, "C", None);
        for e in store.list(Some(stack.clone())) {
            store.delete(e.dir().to_owned());
        }
        // still there, showing none; its own list empty
        let mut names = shown(&store, None);
        names.sort();
        assert_eq!(names, ["C", "Stack[]"]);
        assert!(store.list(Some(stack.clone())).is_empty());
        assert!(Path::new(&stack).join(STACK_FILE).is_file());
        // a new artwork made in it goes in, and one moved in from the gallery
        artwork(&store, "D", Some(stack.clone()));
        let c =
            store.list(None).into_iter().find(|e| matches!(e, GalleryEntry::Artwork { .. })).unwrap().dir().to_owned();
        store.move_entry(c, 0, Some(stack.clone()));
        assert_eq!(shown(&store, None), ["Stack[C,D]"]);
        // deleted itself, it goes
        store.delete(stack);
        assert!(store.list(None).is_empty());
        // the tablet's gallery (open) takes an emptied stack away, as before
        let tablet = ArtworkStore::open(root.join("tablet").to_string_lossy().into_owned());
        let gone = tablet.stack(vec![artwork(&tablet, "E", None)]);
        let inside = tablet.list(Some(gone.clone()))[0].dir().to_owned();
        tablet.delete(inside);
        assert!(tablet.list(None).is_empty());
        assert!(!Path::new(&gone).exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn recovery_stacks_artworks_the_gallery_cannot_show() {
        let root = std::env::temp_dir().join(format!("procraft-recover-{}-{}", std::process::id(), fresh_name()));
        let store = ArtworkStore::open(root.to_string_lossy().into_owned());
        artwork(&store, "Shown", None);
        // nothing lost: nothing done
        assert_eq!(store.recover_lost_artworks(), 0);
        assert_eq!(shown(&store, None), ["Shown"]);
        // whole but hidden, they show again with no recovery: a stack that lost its name file, and
        // a first save cut short (no artwork file, a whole one beside it all it left)
        let stack = store.stack(vec![artwork(&store, "A", None), artwork(&store, "B", None)]);
        fs::remove_file(Path::new(&stack).join(STACK_FILE)).unwrap();
        let cut = store.new_folder(None);
        let json = serde_json::json!({ "name": "Cut", "document": { "width": 8, "height": 8 } });
        fs::write(Path::new(&cut).join("artwork.3.tmp"), json.to_string()).unwrap();
        // one kept inside a stack's artwork, too deep to be shown
        let kept = store.stack(vec![artwork(&store, "Outer", None)]);
        let outer = store.list(Some(kept.clone()))[0].dir().to_owned();
        // (made there by hand: the store makes new folders only in the gallery and its stacks)
        let deep = Path::new(&outer).join(fresh_name());
        fs::create_dir_all(&deep).unwrap();
        let json = serde_json::json!({ "name": "Deep", "document": { "width": 8, "height": 8 } });
        fs::write(deep.join(ARTWORK_FILE), json.to_string()).unwrap();
        // one whose artwork file can't be read, a whole one from a save cut short beside it
        let damaged = artwork(&store, "Damaged", None);
        let whole = fs::read(Path::new(&damaged).join(ARTWORK_FILE)).unwrap();
        fs::write(Path::new(&damaged).join("artwork.json.7.tmp"), whole).unwrap();
        fs::write(Path::new(&damaged).join(ARTWORK_FILE), "{\"name\": \"Dam").unwrap();
        // a save cut short mid-write leaves a part of one: nothing to mend
        let torn = store.new_folder(None);
        fs::write(Path::new(&torn).join("artwork.4.tmp"), "{\"name\": \"Tor").unwrap();
        assert_eq!(shown_sorted(&store), ["Cut", "Shown", "Stack[A,B]", "Stack[Outer]"]);
        assert_eq!(store.recover_lost_artworks(), 2);
        let after = shown(&store, None);
        assert_eq!(after.len(), 5);
        // the stack first, holding them
        assert!(after[0].starts_with("Recovered Artworks["), "{after:?}");
        let mut found: Vec<&str> =
            after[0].trim_start_matches("Recovered Artworks[").trim_end_matches(']').split(',').collect();
        found.sort_unstable();
        assert_eq!(found, ["Damaged", "Deep"]);
        // the unreadable file kept aside
        let recovered = store.list(None).into_iter().find_map(|e| match e {
            GalleryEntry::Stack { artworks, .. } => artworks.into_iter().find(|a| a.name == "Damaged"),
            GalleryEntry::Artwork { .. } => None,
        });
        assert!(Path::new(&recovered.unwrap().dir).join("artwork.json.damaged").is_file());
        assert!(Path::new(&torn).join("artwork.4.tmp").exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn missing_stack_marker_publication_never_replaces_concurrently_restored_descriptor() {
        let (root, store, dirs) = mixed_gallery();
        let dir = Path::new(&dirs["One"]);
        let marker = dir.join(STACK_FILE);
        let order = fs::read(dir.join(ORDER_FILE)).unwrap();
        let children: Vec<_> = listing_folders(dir)
            .dirs
            .into_iter()
            .map(|p| {
                let bytes = fs::read(p.join(ARTWORK_FILE)).unwrap();
                (p, bytes)
            })
            .collect();
        let restored = br#"{"name":"Externally restored","future":{"keep":true}}"#;
        let leave_no_stage = || {
            assert!(
                !fs::read_dir(dir)
                    .unwrap()
                    .flatten()
                    .any(|e| e.file_name().to_string_lossy().starts_with(".stack-name-"))
            );
            assert_eq!(fs::read(dir.join(ORDER_FILE)).unwrap(), order);
            for (child, bytes) in &children {
                assert_eq!(&fs::read(child.join(ARTWORK_FILE)).unwrap(), bytes);
            }
        };
        // Ordinary maintaining list and explicit Recovery both invoke the
        // exclusive publication, with a real restored title planted after
        // the final absence observation.
        for recovery in [false, true] {
            fs::remove_file(&marker).unwrap();
            let external = marker.clone();
            STACK_REPAIR_STAGED.with(|slot| slot.set(Some(Box::new(move || fs::write(external, restored).unwrap()))));
            if recovery {
                assert_eq!(store.recover_lost_artworks(), 0);
            } else {
                let _ = store.list(None);
            }
            assert!(STACK_REPAIR_STAGED.with(std::cell::Cell::take).is_none(), "repair reached publication hook");
            assert_eq!(fs::read(&marker).unwrap().as_slice(), restored);
            leave_no_stage();
            let current = store.list(None);
            assert!(current.iter().any(|e| matches!(e, GalleryEntry::Stack { dir, name, artworks }
                if dir == &dirs["One"] && name == "Externally restored" && artworks.len() == 2)));
        }
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn missing_stack_marker_requires_complete_owned_inventory_and_retries_full_disk() {
        use crate::storage::{FullDisk, simulated};
        let _one = simulated::ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        simulated::fresh();
        let (root, store, dirs) = mixed_gallery();
        let dir = Path::new(&dirs["One"]);
        let marker = dir.join(STACK_FILE);
        let order = fs::read(dir.join(ORDER_FILE)).unwrap();
        let missing = name_of(&listing_folders(dir).dirs[0]);
        let missing = std::ffi::OsStr::new(&missing);
        fs::remove_file(&marker).unwrap();
        listing_hook::with_missing(dir, missing, || {
            let _ = store.list(None);
        });
        assert!(duplicate_missing(&marker));
        let full = FullDisk::at(&root, 0);
        let _ = store.list(None);
        assert!(full.refused() > 0);
        assert!(duplicate_missing(&marker));
        drop(full);
        assert!(
            !fs::read_dir(dir).unwrap().flatten().any(|e| e.file_name().to_string_lossy().starts_with(".stack-name-"))
        );
        assert_eq!(fs::read(dir.join(ORDER_FILE)).unwrap(), order);

        let entries = store.list(None);
        assert!(entries.iter().any(|e| matches!(e, GalleryEntry::Stack { dir, name, artworks }
            if dir == &dirs["One"] && name == "Stack" && artworks.len() == 2)));
        assert_eq!(fs::read_to_string(&marker).unwrap(), serde_json::json!({"name":"Stack"}).to_string());
        assert_eq!(fs::read(dir.join(ORDER_FILE)).unwrap(), order);
        let _ = fs::remove_dir_all(root);
    }

    #[cfg(unix)]
    #[test]
    fn missing_stack_marker_does_not_name_replaced_directory_from_stale_inventory() {
        let (root, store, dirs) = mixed_gallery();
        let dir = PathBuf::from(&dirs["One"]);
        let marker = dir.join(STACK_FILE);
        fs::remove_file(&marker).unwrap();
        let retained = root.with_extension("original-unnamed-stack");
        let outside = retained.clone();
        let replacement = dir.clone();
        let child_name = "new-unreviewed-child";
        let child_bytes = br#"{"name":"Other","document":{"width":8,"height":8}}"#;
        listing_hook::after_inventory(
            &root,
            move || {
                fs::rename(&replacement, &outside).unwrap();
                fs::create_dir_all(replacement.join(child_name)).unwrap();
                fs::write(replacement.join(child_name).join(ARTWORK_FILE), child_bytes).unwrap();
            },
            || {
                let _ = store.list(None);
            },
        );
        assert!(duplicate_missing(&marker));
        assert!(duplicate_missing(&retained.join(STACK_FILE)));
        assert_eq!(fs::read(dir.join(child_name).join(ARTWORK_FILE)).unwrap().as_slice(), child_bytes);
        assert_eq!(listing_folders(&retained).dirs.len(), 2);
        let _ = fs::remove_dir_all(root);
        let _ = fs::remove_dir_all(retained);
    }

    #[test]
    fn gallery_work_at_random_loses_no_artwork_and_never_nests_a_stack() {
        for seed in 0u64..20 {
            let root =
                std::env::temp_dir().join(format!("procraft-gallery-fuzz-{}-{}", std::process::id(), fresh_name()));
            let store = ArtworkStore::open(root.to_string_lossy().into_owned());
            let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
            let mut next = |n: usize| {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                (state % n.max(1) as u64) as usize
            };
            // every artwork's name, as many times as there are artworks of it
            let mut names: Vec<String> = Vec::new();
            let mut made = 0;
            let mut done: Vec<usize> = Vec::new();
            for _ in 0..40 {
                let gallery = store.list(None);
                let stacks: Vec<(String, Vec<GalleryArtwork>)> = gallery
                    .iter()
                    .filter_map(|e| match e {
                        GalleryEntry::Stack { dir, artworks, .. } => Some((dir.clone(), artworks.clone())),
                        GalleryEntry::Artwork { .. } => None,
                    })
                    .collect();
                let loose: Vec<String> = gallery
                    .iter()
                    .filter_map(|e| match e {
                        GalleryEntry::Artwork { artwork } => Some(artwork.dir.clone()),
                        GalleryEntry::Stack { .. } => None,
                    })
                    .collect();
                let stacked: Vec<String> = stacks.iter().flat_map(|(_, a)| a.iter().map(|x| x.dir.clone())).collect();
                let all: Vec<String> = loose.iter().chain(&stacked).cloned().collect();
                let op = next(10);
                done.push(op);
                match op {
                    // a new artwork, in the gallery or in a stack
                    0 | 1 => {
                        made += 1;
                        let name = format!("a{made}");
                        let folder =
                            if next(3) == 0 { stacks.get(next(stacks.len())).map(|s| s.0.clone()) } else { None };
                        artwork(&store, &name, folder);
                        names.push(name);
                    }
                    2 if !all.is_empty() => {
                        let dir = &all[next(all.len())];
                        let name = name_in(dir);
                        store.duplicate(dir.clone());
                        names.push(name);
                    }
                    3 if !all.is_empty() => {
                        let dir = &all[next(all.len())];
                        let name = name_in(dir);
                        store.delete(dir.clone());
                        let at = names.iter().position(|n| *n == name).unwrap();
                        names.remove(at);
                    }
                    // moved within the gallery or within its stack
                    4 if !gallery.is_empty() => {
                        let dir = gallery[next(gallery.len())].dir().to_owned();
                        store.move_entry(dir, next(gallery.len() + 1) as i64, None);
                    }
                    5 if !stacked.is_empty() => {
                        let dir = stacked[next(stacked.len())].clone();
                        let to = if next(2) == 0 { Some(store.root()) } else { None };
                        store.move_entry(dir, next(gallery.len() + 2) as i64, to);
                    }
                    // an artwork of the gallery dropped onto another of its entries
                    6 if !loose.is_empty() && gallery.len() > 1 => {
                        let dir = loose[next(loose.len())].clone();
                        let onto = gallery[next(gallery.len())].dir().to_owned();
                        if onto != dir {
                            store.put_onto(dir, onto);
                        }
                    }
                    7 if loose.len() > 1 => {
                        let picked: Vec<String> = loose.iter().filter(|_| next(2) == 0).cloned().collect();
                        if !picked.is_empty() {
                            store.stack(picked);
                        }
                    }
                    8 if !all.is_empty() => {
                        let dir = &all[next(all.len())];
                        let old = name_in(dir);
                        made += 1;
                        let name = format!("a{made}");
                        store.rename(dir.clone(), name.clone());
                        let at = names.iter().position(|n| *n == old).unwrap();
                        names[at] = name;
                    }
                    9 if !stacks.is_empty() => store.rename_stack(stacks[next(stacks.len())].0.clone(), "S".into()),
                    _ => {}
                }
                // what is listed is every artwork there is, each once, and no stack empty
                let mut listed: Vec<String> = Vec::new();
                let mut dirs: Vec<String> = Vec::new();
                for e in store.list(None) {
                    match e {
                        GalleryEntry::Artwork { artwork } => {
                            listed.push(artwork.name);
                            dirs.push(artwork.dir);
                        }
                        GalleryEntry::Stack { artworks, .. } => {
                            assert!(!artworks.is_empty(), "seed {seed}: an empty stack after {done:?}");
                            for a in artworks {
                                listed.push(a.name);
                                dirs.push(a.dir);
                            }
                        }
                    }
                }
                let mut want = names.clone();
                want.sort();
                listed.sort();
                assert_eq!(listed, want, "seed {seed}: after {done:?}");
                // on disk: each artwork's folder listed once, no stack within a stack
                let mut on_disk: Vec<String> = Vec::new();
                for entry in fs::read_dir(&root).unwrap().flatten() {
                    let path = entry.path();
                    if path.join(ARTWORK_FILE).is_file() {
                        on_disk.push(path.to_string_lossy().into_owned());
                    } else if path.join(STACK_FILE).is_file() {
                        for inner in fs::read_dir(&path).unwrap().flatten() {
                            let inner = inner.path();
                            assert!(
                                !inner.join(STACK_FILE).is_file(),
                                "seed {seed}: a stack in a stack after {done:?}"
                            );
                            if inner.join(ARTWORK_FILE).is_file() {
                                on_disk.push(inner.to_string_lossy().into_owned());
                            }
                        }
                    }
                }
                on_disk.sort();
                dirs.sort();
                let canon = |v: &[String]| {
                    v.iter().map(|d| PathBuf::from(d).components().collect::<PathBuf>()).collect::<Vec<_>>()
                };
                assert_eq!(canon(&dirs), canon(&on_disk), "seed {seed}: after {done:?}");
            }
            let _ = fs::remove_dir_all(&root);
        }
    }

    /// A gallery holding, in this order: A, "One"[B, C], D, "Two"[E]; and their folders by name.
    fn mixed_gallery() -> (PathBuf, Arc<ArtworkStore>, HashMap<&'static str, String>) {
        let root = std::env::temp_dir().join(format!("procraft-pick-{}-{}", std::process::id(), fresh_name()));
        let store = ArtworkStore::open(root.to_string_lossy().into_owned());
        let mut dirs = HashMap::new();
        for name in ["A", "B", "C", "D", "E"] {
            dirs.insert(name, artwork(&store, name, None));
        }
        let one = store.stack(vec![dirs["B"].clone(), dirs["C"].clone()]);
        store.rename_stack(one.clone(), "One".into());
        let two = store.stack(vec![dirs["E"].clone()]);
        store.rename_stack(two.clone(), "Two".into());
        for (i, d) in [&dirs["A"], &one, &dirs["D"], &two].into_iter().enumerate() {
            store.move_entry(d.clone(), i as i64, None);
        }
        // B and C in that order in their stack
        let inside: Vec<String> = store.list(Some(one.clone())).iter().map(|e| e.dir().to_owned()).collect();
        let b = inside.iter().find(|d| name_in(d) == "B").unwrap().clone();
        store.move_entry(b, 0, None);
        dirs.insert("One", one);
        dirs.insert("Two", two);
        assert_eq!(shown(&store, None), names(&["A", "One[B,C]", "D", "Two[E]"]));
        (root, store, dirs)
    }

    use std::collections::HashMap;

    #[test]
    fn lazy_drag_snapshot_keeps_distinct_same_name_sources_and_refuses_replacement_before_capture() {
        let base = std::env::temp_dir().join(format!("menrva-mobile-drag-{}", fresh_name()));
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(base.clone());
        let root = base.join("gallery");
        let cache = base.join("cache");
        fs::create_dir_all(&cache).unwrap();
        let cache = cache.canonicalize().unwrap();
        let store = ArtworkStore::open_keeping_empty_stacks(root.to_string_lossy().into_owned());
        let red = root.join("a-b");
        let blue = root.join("a_b");
        let doc = br#"{"name":"Same title","document":{"width":16,"height":8}}"#;
        let time = std::time::SystemTime::now();
        for (dir, bytes) in [(&red, b"red!".as_slice()), (&blue, b"blue".as_slice())] {
            fs::create_dir_all(dir.join("layers")).unwrap();
            fs::write(dir.join(ARTWORK_FILE), doc).unwrap();
            fs::File::options().write(true).open(dir.join(ARTWORK_FILE)).unwrap().set_modified(time).unwrap();
            fs::write(dir.join("layers/pixels"), bytes).unwrap();
            fs::write(dir.join("model.obj"), b"model member").unwrap();
            fs::create_dir(dir.join("previous")).unwrap();
            fs::write(dir.join("previous/artwork.json"), doc).unwrap();
            fs::write(dir.join("previous/keep"), bytes).unwrap();
        }
        let red_review = store.capture_mobile_open_at(red.to_string_lossy().into_owned()).unwrap();
        let blue_review = store.capture_mobile_open_at(blue.to_string_lossy().into_owned()).unwrap();
        let red_stage = cache.join("red");
        let blue_stage = cache.join("blue");
        let red_copy =
            store.stage_mobile_drag_export(red_review.clone(), red_stage.to_string_lossy().into_owned(), true).unwrap();
        let blue_copy =
            store.stage_mobile_drag_export(blue_review, blue_stage.to_string_lossy().into_owned(), false).unwrap();
        let red_saved = PathBuf::from(red_copy.path().unwrap());
        let blue_saved = PathBuf::from(blue_copy.path().unwrap());
        assert_eq!(fs::read(red_saved.join("layers/pixels")).unwrap(), b"red!");
        assert_eq!(fs::read(blue_saved.join("layers/pixels")).unwrap(), b"blue");
        assert_eq!(fs::read(red_saved.join("previous/keep")).unwrap(), b"red!");
        assert!(!blue_saved.join("previous").exists());
        assert!(!red_saved.join(MAKING).exists());
        fs::rename(red.join(ARTWORK_FILE), base.join("old-red-document")).unwrap();
        fs::write(red.join(ARTWORK_FILE), doc).unwrap();
        fs::write(red.join("layers/pixels"), b"new!").unwrap();
        let refused = cache.join("refused");
        assert!(store.stage_mobile_drag_export(red_review, refused.to_string_lossy().into_owned(), true).is_none());
        assert!(!refused.exists());
        assert_eq!(fs::read(red_saved.join("layers/pixels")).unwrap(), b"red!");
        assert_eq!(fs::read(red.join("layers/pixels")).unwrap(), b"new!");
        // Retiring one exact offer cannot remove the other source's copy.
        drop(red_copy);
        assert!(!red_stage.exists());
        assert_eq!(fs::read(blue_saved.join("layers/pixels")).unwrap(), b"blue");
        drop(blue_copy);
        assert!(!blue_stage.exists());
    }

    #[test]
    fn mobile_reviewed_open_reads_the_held_document_and_refuses_replacement_before_and_after_header() {
        let base = std::env::temp_dir().join(format!("menrva-mobile-open-{}", fresh_name()));
        let root = base.join("gallery");
        fs::create_dir_all(&root).unwrap();
        let store = ArtworkStore::open(root.to_string_lossy().into_owned());
        let dir = PathBuf::from(store.new_folder(None));
        let file = dir.join(ARTWORK_FILE);
        let original = serde_json::json!({
            "format": "procraft-artwork", // i18n: literal — native saved format
            "version": 1,
            "name": "Original", // i18n: literal — native fixture title
            "document": menrva_engine::document::Document::new(16, 12),
            "changes": 1,
        });
        let bytes = serde_json::to_vec(&original).unwrap();
        fs::write(&file, &bytes).unwrap();
        artwork_made(&dir);
        let shown = store.mobile_artwork_at(dir.to_string_lossy().into_owned()).unwrap();
        let review = store.capture_mobile_open(shown).unwrap();

        // Equal bytes in a newly named document file are not the held
        // original. Refuse before even the native header reader is entered.
        let retained = base.join("first-current.json");
        fs::rename(&file, &retained).unwrap();
        fs::write(&file, &bytes).unwrap();
        assert!(store.open_mobile_reviewed(review.clone()).is_err());
        assert!(store.open_mobile_reviewed(review).is_err());
        assert_eq!(fs::read(&retained).unwrap(), bytes);
        assert_eq!(fs::read(&file).unwrap(), bytes);

        // The native reader actually consumed its pinned header. Replace the
        // entire current directory at that boundary with equal bytes, without
        // the Gallery's cooperative opening lease (external mutation).
        let review = store.capture_mobile_open_at(dir.to_string_lossy().into_owned()).unwrap();
        let moved = base.join("retained-source");
        let aside = moved.clone();
        let exact = bytes.clone();
        let result = mobile_open_hook::with_after_header(
            Box::new(move |path| {
                fs::rename(path, &aside).unwrap();
                fs::create_dir(path).unwrap();
                fs::write(path.join(ARTWORK_FILE), &exact).unwrap();
            }),
            || store.open_mobile_reviewed(review),
        );
        assert!(result.is_err());
        assert_eq!(fs::read(moved.join(ARTWORK_FILE)).unwrap(), bytes);
        assert_eq!(fs::read(&file).unwrap(), bytes);

        // A newly explicit recent selection can open that actual member,
        // with the normal document parser and no fabricated GPU/session.
        let fresh = store.capture_mobile_recent_open().unwrap();
        let opened = store.open_mobile_reviewed(fresh.clone()).unwrap();
        assert_eq!(opened.name(), "Original");
        assert!(store.mobile_open_current(fresh.clone()));
        assert!(store.open_mobile_reviewed(fresh).is_err());
        drop(opened);
        drop(store);
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn mobile_artwork_handoff_lookup_is_exact_local_and_observational() {
        let root = std::env::temp_dir().join(format!("menrva-mobile-handoff-{}", fresh_name()));
        let store = ArtworkStore::open(root.to_string_lossy().into_owned());
        let a = artwork(&store, "A", None); // i18n: literal — native fixture
        let b = artwork(&store, "B", None); // i18n: literal — native fixture
        let stack = store.stack(vec![b]);
        let child = store.list(Some(stack.clone())).into_iter().next().unwrap().dir().to_owned();
        store.list(None);
        let empty = root.join(fresh_name());
        fs::create_dir(&empty).unwrap();
        assert!(write_stack_name(&empty, "Retained empty")); // i18n: literal — native fixture
        let order = fs::read(root.join(ORDER_FILE)).unwrap();
        let child_order = fs::read(Path::new(&stack).join(ORDER_FILE)).unwrap();
        let outside = root.with_extension("foreign");
        fs::create_dir(&outside).unwrap();
        let bytes = fs::read(Path::new(&a).join(ARTWORK_FILE)).unwrap();
        fs::write(outside.join(ARTWORK_FILE), &bytes).unwrap();
        let previous = Path::new(&a).join(crate::previous::FOLDER);
        fs::create_dir(&previous).unwrap();
        fs::write(previous.join(ARTWORK_FILE), &bytes).unwrap();

        assert_eq!(store.mobile_artwork_at(a.clone()).unwrap().dir, a);
        assert_eq!(store.mobile_artwork_at(child.clone()).unwrap().dir, child);
        assert!(store.mobile_artwork_at(stack).is_none());
        assert!(store.mobile_artwork_at(outside.to_string_lossy().into_owned()).is_none());
        assert!(store.mobile_artwork_at(previous.to_string_lossy().into_owned()).is_none());
        assert!(store.mobile_artwork_at(root.join("missing").to_string_lossy().into_owned()).is_none());
        #[cfg(unix)]
        {
            let alias = root.join(fresh_name());
            std::os::unix::fs::symlink(&outside, &alias).unwrap();
            assert!(store.mobile_artwork_at(alias.to_string_lossy().into_owned()).is_none());
        }
        assert!(empty.join(STACK_FILE).is_file(), "single exact lookup cannot prune another empty stack");
        assert_eq!(fs::read(root.join(ORDER_FILE)).unwrap(), order);
        assert_eq!(fs::read(Path::new(&child).parent().unwrap().join(ORDER_FILE)).unwrap(), child_order);
        assert_eq!(fs::read(outside.join(ARTWORK_FILE)).unwrap(), bytes);
        assert_eq!(fs::read(previous.join(ARTWORK_FILE)).unwrap(), bytes);
        drop(store);
        fs::remove_dir_all(root).unwrap();
        fs::remove_dir_all(outside).unwrap();
    }

    #[test]
    fn published_artwork_title_observes_current_exact_row_without_reordering() {
        let (root, store, dirs) = mixed_gallery();
        let source = &dirs["A"];
        let stack = &dirs["One"];
        let order = |p: &Path| {
            (fs::read(p.join(ORDER_FILE)).unwrap(), fs::metadata(p.join(ORDER_FILE)).unwrap().modified().unwrap())
        };
        let title = "Renamed: 原画 {0} étude";
        store.rename(source.to_owned(), title.into());
        let before = order(&root);
        let a = store.published_artwork_at(source).expect("exact local published row");
        assert_eq!(&a.dir, source);
        assert_eq!(a.name, title);
        assert_eq!(a.display_name(), title);
        assert!(!a.generated_untitled);
        assert_eq!(order(&root), before, "one title observation never writes the order");
        store.move_entry(source.to_owned(), 1, Some(stack.to_owned()));
        let moved = Path::new(stack).join(name_of(Path::new(source)));
        let root_order = order(&root);
        let stack_order = order(Path::new(stack));
        assert!(store.published_artwork_at(source).is_none(), "old location is not an alias");
        let b = store.published_artwork_at(&moved.to_string_lossy()).unwrap();
        assert_eq!(b.display_name(), title);
        assert_eq!(b.dir, moved.to_string_lossy().as_ref());
        assert_eq!(order(&root), root_order);
        assert_eq!(order(Path::new(stack)), stack_order);
        drop(store);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn select_takes_stacks_and_artworks_together() {
        let (root, store, dirs) = mixed_gallery();
        let entries = store.list(None);
        let pick = |p: &[&str], in_stack: bool| {
            gallery_pick(entries.clone(), p.iter().map(|n| dirs[n].clone()).collect(), in_stack)
        };
        let artwork_names = |p: &GalleryPick| p.artworks.iter().map(|a| a.name.clone()).collect::<Vec<_>>();
        // picked in any order, they act in the order shown, a stack's artworks all of them
        let both = pick(&["Two", "A", "One"], false);
        assert_eq!(both.dirs, [dirs["A"].clone(), dirs["One"].clone(), dirs["Two"].clone()]);
        assert_eq!(artwork_names(&both), names(&["A", "B", "C", "E"]));
        assert_eq!(both.stacks, 2);
        assert!(both.can_stack);
        assert_eq!(both.delete_title, "Delete 3 items?");
        assert_eq!(both.delete_message, "The stacks' artworks go with them, 4 artworks in all. This can't be undone.");
        // a stack and an artwork can be stacked; one alone can't, nor anything inside a stack
        assert!(pick(&["One", "D"], false).can_stack);
        assert!(!pick(&["One"], false).can_stack);
        assert!(!pick(&["A", "D"], true).can_stack);
        // what Delete asks
        let one = pick(&["One"], false);
        assert_eq!(
            (one.delete_title.as_str(), one.delete_message.as_str()),
            ("Delete \u{201c}One\u{201d}?", "Its 2 artworks go with it. This can't be undone.")
        );
        let two = pick(&["Two"], false);
        assert_eq!(two.delete_message, "Its 1 artwork goes with it. This can't be undone.");
        let stacks = pick(&["One", "Two"], false);
        assert_eq!(
            (stacks.delete_title.as_str(), stacks.delete_message.as_str()),
            ("Delete 2 stacks?", "Their 3 artworks go with them. This can't be undone.")
        );
        assert_eq!(pick(&["D"], false).delete_title, "Delete 1 artwork?");
        assert_eq!(pick(&["A", "D"], false).delete_title, "Delete 2 artworks?");
        // the desktop's deletes go to the system's trash: its question ends saying so
        let trashed = gallery_pick_ending(entries.clone(), vec![dirs["One"].clone()], false, "Gone to the bin.");
        assert_eq!(trashed.delete_title, "Delete \u{201c}One\u{201d}?");
        assert_eq!(trashed.delete_message, "Its 2 artworks go with it. Gone to the bin.");
        let trashed = gallery_pick_ending(entries.clone(), vec![dirs["D"].clone()], false, "Gone to the bin.");
        assert_eq!(trashed.delete_message, "Gone to the bin.");
        // a folder no longer shown is left out
        let mut gone = vec![dirs["A"].clone(), root.join("not-there").to_string_lossy().into_owned()];
        gone.push(dirs["D"].clone());
        assert_eq!(gallery_pick(entries.clone(), gone, false).dirs.len(), 2);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn gallery_selection_eligibility_and_borrowed_action_keep_exact_current_rows_without_deep_copies() {
        let art = |dir: String, name: &str| GalleryArtwork {
            dir,
            name: name.to_owned(),
            generated_untitled: false,
            width: 12,
            height: 9,
            modified_ms: 1,
            turns: 0,
        };
        const LOOSE: usize = 4096;
        const CHILDREN: usize = 512;
        const STALE: usize = 1024;
        let mut entries: Vec<_> = (0..LOOSE)
            .map(|i| GalleryEntry::Artwork { artwork: art(format!("/gallery/art-{i:04}"), "Same displayed name") })
            .collect();
        let last = format!("/gallery/art-{:04}", LOOSE - 1);
        let stack = "/gallery/stack".to_owned();
        let children: Vec<_> = (0..CHILDREN).map(|i| art(format!("{stack}/child-{i:04}"), "Child")).collect();
        let child_id = children[0].dir.clone();
        entries.push(GalleryEntry::Stack {
            dir: stack.clone(),
            name: "Same displayed name".into(),
            artworks: children,
        });
        // Malformed duplicate rows must still match the old row-by-row
        // membership semantics, including order and both row records.
        entries.push(GalleryEntry::Artwork { artwork: art(last.clone(), "Duplicate exact path") });
        let mut picked: Vec<_> = (0..STALE).map(|i| format!("/missing-{i}")).collect();
        picked.extend([stack.clone(), last.clone(), last.clone(), child_id.clone()]);
        let mut old_probes = 0;
        let old_chosen: Vec<_> = entries
            .iter()
            .filter(|e| {
                picked.iter().any(|p| {
                    old_probes += 1;
                    p == e.dir()
                })
            })
            .collect();
        assert_eq!(old_probes, (LOOSE - 1) * picked.len() + (STALE + 2) * 2 + STALE + 1);
        let old_artworks: Vec<_> = old_chosen
            .iter()
            .flat_map(|e| match e {
                GalleryEntry::Artwork { artwork } => vec![artwork.clone()],
                GalleryEntry::Stack { artworks, .. } => artworks.clone(),
            })
            .collect();
        let old_dirs: Vec<_> = old_chosen.iter().map(|e| e.dir().to_owned()).collect();
        let reset = || PICK_WORK.with(|w| w.set((0, 0)));
        let counts = || PICK_WORK.with(|w| w.get());
        reset();
        assert_eq!(
            gallery_pick_availability(&entries, &picked, false),
            GalleryPickAvailability { any: true, can_stack: true }
        );
        assert_eq!(counts(), (LOOSE + 1, 0));
        reset();
        assert_eq!(
            gallery_pick_availability(&entries, &picked, true),
            GalleryPickAvailability { any: true, can_stack: false }
        );
        assert_eq!(counts(), (LOOSE, 0));
        reset();
        let action = gallery_pick_ending_ref(&entries, &picked, false, "Gone to the bin.");
        assert_eq!(counts(), (entries.len(), CHILDREN + 2));
        assert_eq!(action.dirs, old_dirs);
        assert_eq!(action.artworks, old_artworks);
        assert_eq!(action.stacks, 1);
        assert!(action.can_stack);
        assert_eq!(action.delete_title, "Delete 3 items?");
        assert_eq!(
            action.delete_message,
            format!("The stacks' artworks go with them, {} artworks in all. Gone to the bin.", CHILDREN + 2)
        );
        assert_eq!(gallery_pick_ending(entries.clone(), picked.clone(), false, "Gone to the bin."), action);

        reset();
        let only_child_and_stale = vec![child_id, "/missing".into()];
        assert_eq!(
            gallery_pick_availability(&entries, &only_child_and_stale, false),
            GalleryPickAvailability::default()
        );
        assert_eq!(counts(), (entries.len(), 0));
        assert!(gallery_pick_ending_ref(&entries, &only_child_and_stale, false, "Gone to the bin.").dirs.is_empty());
        reset();
        assert_eq!(gallery_pick_availability(&entries, &[], false), GalleryPickAvailability::default());
        assert!(gallery_pick_ending_ref(&entries, &[], false, "Gone to the bin.").artworks.is_empty());
        assert_eq!(counts(), (0, 0));
        // A duplicate picked ID is not two rows by itself.
        let one = vec![stack.clone(), stack];
        assert_eq!(
            gallery_pick_availability(&entries, &one, false),
            GalleryPickAvailability { any: true, can_stack: false }
        );
    }

    #[test]
    fn stack_with_stacks_picked_merges_into_the_first_stack_where_the_first_was() {
        let (root, store, dirs) = mixed_gallery();
        let picked = vec![dirs["Two"].clone(), dirs["D"].clone(), dirs["One"].clone(), dirs["A"].clone()];
        let into = store.stack_picked(picked);
        // the first stack picked takes in the rest in the order shown, keeping its name, where A
        // (the first picked) was; the emptied stack is gone
        assert_eq!(Path::new(&into), Path::new(&dirs["One"]));
        assert_eq!(shown(&store, None), names(&["One[A,B,C,D,E]"]));
        assert!(!Path::new(&dirs["Two"]).exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn stack_with_picks_around_others_keeps_the_others_in_their_places() {
        let (root, store, dirs) = mixed_gallery();
        // D and Two: Two takes D in, where D was
        store.stack_picked(vec![dirs["D"].clone(), dirs["Two"].clone()]);
        assert_eq!(shown(&store, None), names(&["A", "One[B,C]", "Two[D,E]"]));
        // two stacks: the first takes the other's artworks after its own
        store.stack_picked(vec![dirs["Two"].clone(), dirs["One"].clone()]);
        assert_eq!(shown(&store, None), names(&["A", "One[B,C,D,E]"]));
        // only artworks: a new stack, as before
        let e = store.list(None);
        let lone = artwork(&store, "F", None);
        store.move_entry(lone.clone(), 2, None);
        let made = store.stack_picked(vec![lone, e[0].dir().to_owned()]);
        assert_ne!(Path::new(&made), Path::new(&dirs["One"]));
        assert_eq!(shown(&store, None), names(&["Stack[A,F]", "One[B,C,D,E]"]));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn reviewed_stack_rename_rejects_competing_title_and_same_name_owner_replacement() {
        let (root, store, dirs) = mixed_gallery();
        let dir = &dirs["One"];
        let file = Path::new(dir).join(STACK_FILE);
        let original = fs::read(&file).unwrap();
        let offer = store.capture_stack_rename(dir, "One").expect("exact visible title");
        assert!(store.rename_stack_reviewed(&offer, " One "));
        assert_eq!(fs::read(&file).unwrap(), original, "unchanged normalized text does not write");

        // Another current-name client changes the stack while our field is
        // still open. Neither replaying the old name nor our edit is allowed.
        store.rename_stack(dir.clone(), "Another window".into());
        let other = fs::read(&file).unwrap();
        assert_ne!(other, original);
        assert!(store.capture_stack_rename(dir, "One").is_none());
        assert!(!store.rename_stack_reviewed(&offer, "My old field"));
        assert_eq!(fs::read(&file).unwrap(), other);
        let newer = store.capture_stack_rename(dir, "Another window").unwrap();
        assert!(store.stack_rename_owner_current(&newer));

        // A new exact file with equal visible title/JSON bytes does not
        // inherit the old reviewed file owner.
        let saved_file = Path::new(dir).join("retained-stack-name");
        fs::rename(&file, &saved_file).unwrap();
        fs::write(&file, &other).unwrap();
        assert!(!store.rename_stack_reviewed(&newer, "Unreviewed replacement"));
        assert_eq!(fs::read(&file).unwrap(), other);
        assert_eq!(fs::read(&saved_file).unwrap(), other);
        let retry = store.capture_stack_rename(dir, "Another window").unwrap();
        assert!(store.rename_stack_reviewed(&retry, " Reviewed title "));
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&fs::read(&file).unwrap()).unwrap()["name"],
            "Reviewed title"
        );

        // A replacement directory at the same path, same displayed label,
        // is not the stack originally selected either.
        let before_swap = store.capture_stack_rename(dir, "Reviewed title").unwrap();
        let title_bytes = fs::read(&file).unwrap();
        let retained_stack = root.with_extension("reviewed-title-retained-stack");
        let _ = fs::remove_dir_all(&retained_stack);
        fs::rename(Path::new(dir), &retained_stack).unwrap();
        fs::create_dir(Path::new(dir)).unwrap();
        fs::write(&file, &title_bytes).unwrap();
        assert!(!store.stack_rename_owner_current(&before_swap));
        assert!(!store.rename_stack_reviewed(&before_swap, "Wrong stack"));
        assert_eq!(fs::read(&file).unwrap(), title_bytes);
        assert_eq!(fs::read(retained_stack.join(STACK_FILE)).unwrap(), title_bytes);
        drop((offer, newer, retry, before_swap));
        let _ = fs::remove_dir_all(retained_stack);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn reviewed_stack_title_preserves_unknown_descriptor_fields_and_their_literal_bytes() {
        let (root, store, dirs) = mixed_gallery();
        let dir = &dirs["One"];
        let at = Path::new(dir);
        let marker = at.join(STACK_FILE);
        let order = fs::read(at.join(ORDER_FILE)).unwrap();
        // Exact escape spelling, fields, order, nested name, and a decimal
        // which cannot round-trip through f64 must all survive the title edit.
        let original = br#"{
  "extension" : { "name":"nested", "precise":0.123456789012345678901, "strings":["}:", "\\\""] },
  "\u006eame" : "One",
  "future" : [false, {"brace":"{"}, null]
}"#;
        fs::write(&marker, original).unwrap();
        let offer = store.capture_stack_rename(dir, "One").unwrap();
        assert!(store.rename_stack_reviewed(&offer, " One "));
        assert_eq!(fs::read(&marker).unwrap(), original);
        let replacement = "Gallery \"study\" \\ revised";
        assert!(store.rename_stack_reviewed(&offer, replacement));
        let expected =
            std::str::from_utf8(original).unwrap().replace("\"One\"", &serde_json::to_string(replacement).unwrap());
        assert_eq!(fs::read(&marker).unwrap(), expected.as_bytes());
        let current = store.list(None).into_iter().find(|e| e.dir() == dir).unwrap();
        assert!(
            matches!(&current, GalleryEntry::Stack { name, artworks, .. } if name == replacement && artworks.len() == 2)
        );
        assert_eq!(fs::read(at.join(ORDER_FILE)).unwrap(), order);
        drop(offer);

        // Full's existing empty-stack policy treats any additional fields
        // as unknown retained data, even after a reviewed title edit.
        let empty = store.stack(vec![]);
        let at = Path::new(&empty);
        let marker = at.join(STACK_FILE);
        fs::write(&marker, br#"{"name":"Stack","future":{"keep":true}}"#).unwrap();
        let offer = store.capture_stack_rename(&empty, "Stack").unwrap();
        assert!(store.rename_stack_reviewed(&offer, "Retained"));
        let saved = fs::read(&marker).unwrap();
        drop(offer);
        assert!(!store.prune_empty_stack(at));
        assert_eq!(fs::read(&marker).unwrap(), saved);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn reviewed_stack_title_refuses_malformed_missing_and_ambiguous_descriptors() {
        let (root, store, dirs) = mixed_gallery();
        let dir = &dirs["One"];
        let marker = Path::new(dir).join(STACK_FILE);
        let original = fs::read(&marker).unwrap();
        let order = fs::read(Path::new(dir).join(ORDER_FILE)).unwrap();
        let offer = store.capture_stack_rename(dir, "One").unwrap();
        for (damaged, visible) in [
            (br#"{"name":"One","future":"#.as_slice(), "Stack"),
            (br#"{"future":{"keep":true}}"#.as_slice(), "Stack"),
            (br#"{"name":null,"future":3}"#.as_slice(), "Stack"),
            (br#"["One", {"future":3}]"#.as_slice(), "Stack"),
            (br#"{"name":"One","\u006eame":"Second","future":4}"#.as_slice(), "Second"),
        ] {
            fs::write(&marker, damaged).unwrap();
            assert!(store.capture_stack_rename(dir, visible).is_none());
            assert!(!store.rename_stack_reviewed(&offer, "Do not repair"));
            store.rename_stack(dir.clone(), "Do not repair".into());
            assert_eq!(fs::read(&marker).unwrap(), damaged);
            assert_eq!(fs::read(Path::new(dir).join(ORDER_FILE)).unwrap(), order);
        }
        drop(offer);
        // An actual restored valid marker can be intentionally edited.
        fs::write(&marker, original).unwrap();
        let offer = store.capture_stack_rename(dir, "One").unwrap();
        assert!(store.rename_stack_reviewed(&offer, "Restored"));
        drop(offer);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn reviewed_stack_rename_rechecks_after_staging_and_preserves_name_on_full_disk() {
        use crate::storage::{FullDisk, simulated};
        let _one = simulated::ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        simulated::fresh();
        let (root, store, dirs) = mixed_gallery();
        let dir = &dirs["One"];
        let at = Path::new(dir);
        let file = at.join(STACK_FILE);
        let order = fs::read(at.join(ORDER_FILE)).unwrap();
        let original = fs::read(&file).unwrap();
        let offer = store.capture_stack_rename(dir, "One").unwrap();
        let full = FullDisk::at(&root, 0);
        assert!(!store.rename_stack_reviewed(&offer, "Cannot write on full disk"));
        assert!(full.refused() > 0);
        assert_eq!(fs::read(&file).unwrap(), original);
        drop(full);
        let no_stage = || {
            !fs::read_dir(at).unwrap().flatten().any(|e| e.file_name().to_string_lossy().starts_with(".stack-rename-"))
        };
        assert!(no_stage());

        // Another non-cooperating writer changes the name after our new
        // bytes were staged but before publication. Keep its exact bytes;
        // cleanup may take only our own temporary file.
        let competing = br#"{"name":"Late external title","other":42}"#;
        let external_file = file.clone();
        STACK_RENAME_STAGED.with(|slot| slot.set(Some(Box::new(move || fs::write(external_file, competing).unwrap()))));
        assert!(!store.rename_stack_reviewed(&offer, "Staged stale edit"));
        assert_eq!(fs::read(&file).unwrap().as_slice(), competing);
        assert_eq!(fs::read(at.join(ORDER_FILE)).unwrap(), order);
        assert!(no_stage());
        let retry = store.capture_stack_rename(dir, "Late external title").unwrap();
        assert!(store.rename_stack_reviewed(&retry, "Explicit renewed edit"));
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&fs::read(&file).unwrap()).unwrap()["name"],
            "Explicit renewed edit"
        );
        assert_eq!(fs::read(at.join(ORDER_FILE)).unwrap(), order);
        assert!(no_stage());
        drop((offer, retry));
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn reviewed_gallery_gap_and_back_recheck_host_admission_at_actual_native_order_plan() {
        let root = std::env::temp_dir().join(format!("menrva-native-reviewed-gap-{}", fresh_name()));
        let store = ArtworkStore::open(root.to_string_lossy().into_owned());
        let a = artwork(&store, "Source", None); // i18n: literal — native fixture
        let b = artwork(&store, "Anchor", None); // i18n: literal — native fixture
        let c = artwork(&store, "Other", None); // i18n: literal — native fixture
        let stack = store.stack(vec![a.clone(), b.clone()]);
        let saved = store.list(Some(stack.clone()));
        let child = saved
            .iter()
            .find(|entry| match entry {
                GalleryEntry::Artwork { artwork } => artwork.name == "Source",
                _ => false,
            })
            .unwrap();
        let path = Path::new(child.dir());
        let bytes = fs::read(path.join(ARTWORK_FILE)).unwrap();
        let dest = root.join(name_of(path));
        let source = store.capture_gallery_drag(child).unwrap();
        let at = store.list(None);
        let anchor = at.iter().find(|entry| entry.dir() == c).unwrap();
        let gap = store.capture_gallery_drop_gap(&store.root(), None, Some(anchor)).unwrap();
        let root_order = fs::read(root.join(ORDER_FILE)).unwrap();
        let inside_order = fs::read(Path::new(&stack).join(ORDER_FILE)).unwrap();
        for placement in [Some(&gap), None] {
            let checks = std::cell::Cell::new(0);
            assert!(!store.move_gallery_drag_checked(&source, placement, || {
                let n = checks.get();
                checks.set(n + 1);
                n == 0
            }));
            assert_eq!(checks.get(), 2);
            assert_eq!(fs::read(path.join(ARTWORK_FILE)).unwrap(), bytes);
            assert!(!dest.exists());
            assert_eq!(fs::read(root.join(ORDER_FILE)).unwrap(), root_order);
            assert_eq!(fs::read(Path::new(&stack).join(ORDER_FILE)).unwrap(), inside_order);
        }
        assert!(store.move_gallery_drag_checked(&source, Some(&gap), || true));
        assert_eq!(fs::read(dest.join(ARTWORK_FILE)).unwrap(), bytes);
        assert!(!path.exists());
        drop(source);
        drop(gap);
        drop(store);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn reviewed_onto_native_artwork_target_refuses_reused_path_and_fresh_pair_moves_exactly() {
        let root = std::env::temp_dir().join(format!("menrva-native-onto-target-{}", fresh_name()));
        let outside = root.with_extension("retained-onto-target");
        let store = ArtworkStore::open(root.to_string_lossy().into_owned());
        let a = artwork(&store, "Held source", None); // i18n: literal — native fixture
        let b = artwork(&store, "Same target", None); // i18n: literal — native fixture
        store.move_entry(a.clone(), 0, None);
        store.move_entry(b.clone(), 1, None);
        let ap = Path::new(&a);
        let bp = Path::new(&b);
        let a_doc = fs::read(ap.join(ARTWORK_FILE)).unwrap();
        let b_doc = fs::read(bp.join(ARTWORK_FILE)).unwrap();
        fs::write(bp.join("visible-pixels"), b"original target").unwrap();
        let before = store.list(None);
        let source = store.capture_gallery_drag(before.iter().find(|entry| entry.dir() == a).unwrap()).unwrap();
        let target = store.capture_gallery_drag(before.iter().find(|entry| entry.dir() == b).unwrap()).unwrap();
        let order = fs::read(root.join(ORDER_FILE)).unwrap();
        let modified = fs::metadata(bp.join(ARTWORK_FILE)).unwrap().modified().unwrap();
        fs::rename(bp, &outside).unwrap();
        fs::create_dir(bp).unwrap();
        fs::write(bp.join(ARTWORK_FILE), &b_doc).unwrap();
        fs::File::options().write(true).open(bp.join(ARTWORK_FILE)).unwrap().set_modified(modified).unwrap();
        fs::write(bp.join("visible-pixels"), b"replacement target").unwrap();
        let current = ArtworkStore::for_reading(store.root()).list(None);
        assert_eq!(current, before);
        // Even a permissive host callback cannot authorize the reused
        // actual native target directory pinned by the old card receipt.
        assert!(!store.put_onto_from_drag(&source, &target, || true, |_| true));
        assert_eq!(fs::read(root.join(ORDER_FILE)).unwrap(), order);
        assert_eq!(fs::read(ap.join(ARTWORK_FILE)).unwrap(), a_doc);
        assert_eq!(fs::read(bp.join(ARTWORK_FILE)).unwrap(), b_doc);
        assert_eq!(fs::read(outside.join("visible-pixels")).unwrap(), b"original target");

        // Fresh review must also pass actual make-stack admission before
        // creating a named stack for the two pinned artworks.
        let new_target = store.capture_gallery_drag(current.iter().find(|entry| entry.dir() == b).unwrap()).unwrap();
        let checks = std::cell::Cell::new(0);
        assert!(!store.put_onto_from_drag(
            &source,
            &new_target,
            || {
                let n = checks.get();
                checks.set(n + 1);
                n < 2
            },
            |_| true
        ));
        assert_eq!(checks.get(), 3);
        assert_eq!(fs::read(root.join(ORDER_FILE)).unwrap(), order);
        assert_eq!(store.list(None), before);
        assert!(store.put_onto_from_drag(&source, &new_target, || true, |_| true));
        let visible = store.list(None);
        assert_eq!(visible.len(), 1);
        let GalleryEntry::Stack { dir, artworks, .. } = &visible[0] else { panic!("expected new stack") };
        assert_eq!(artworks.len(), 2);
        let made = Path::new(dir);
        assert_eq!(fs::read(made.join(name_of(ap)).join(ARTWORK_FILE)).unwrap(), a_doc);
        assert_eq!(fs::read(made.join(name_of(bp)).join(ARTWORK_FILE)).unwrap(), b_doc);
        assert_eq!(fs::read(made.join(name_of(bp)).join("visible-pixels")).unwrap(), b"replacement target");
        assert!(!ap.exists() && !bp.exists());
        drop(source);
        drop(target);
        drop(new_target);
        fs::remove_dir_all(root).unwrap();
        fs::remove_dir_all(outside).unwrap();
    }

    #[test]
    fn reviewed_stack_sources_recheck_actual_native_move_plan_before_new_stack_creation() {
        let root = std::env::temp_dir().join(format!("menrva-reviewed-new-stack-{}", fresh_name()));
        let store = ArtworkStore::open(root.to_string_lossy().into_owned());
        let a = artwork(&store, "Original A", None); // i18n: literal — native fixture
        let b = artwork(&store, "Original B", None); // i18n: literal — native fixture
        store.move_entry(a.clone(), 0, None);
        store.move_entry(b.clone(), 1, None);
        let doc_a = Path::new(&a).join(ARTWORK_FILE);
        let doc_b = Path::new(&b).join(ARTWORK_FILE);
        let a_bytes = fs::read(&doc_a).unwrap();
        let b_bytes = fs::read(&doc_b).unwrap();
        let order = fs::read(root.join(ORDER_FILE)).unwrap();
        let visible = store.list(None);
        let checks = std::cell::Cell::new(0);
        // Revoke at the real make-stack preflight after native move sources
        // are captured, not before entering the method.
        let refused = store.stack_picked_reviewed_sources(
            vec![a.clone(), b.clone()],
            &[],
            || {
                let n = checks.get();
                checks.set(n + 1);
                n == 0
            },
            |_| true,
            |_| true,
        );
        assert!(refused.is_none());
        assert_eq!(checks.get(), 2);
        assert_eq!(store.list(None), visible);
        assert_eq!(fs::read(root.join(ORDER_FILE)).unwrap(), order);
        assert_eq!(fs::read(&doc_a).unwrap(), a_bytes);
        assert_eq!(fs::read(&doc_b).unwrap(), b_bytes);
        // A fresh exact review enters the existing physical new-stack route.
        let made =
            store.stack_picked_reviewed_sources(vec![a.clone(), b.clone()], &[], || true, |_| true, |_| true).unwrap();
        let into = Path::new(&made);
        assert_eq!(store.list(Some(made.clone())).len(), 2);
        assert_eq!(fs::read(into.join(name_of(Path::new(&a))).join(ARTWORK_FILE)).unwrap(), a_bytes);
        assert_eq!(fs::read(into.join(name_of(Path::new(&b))).join(ARTWORK_FILE)).unwrap(), b_bytes);
        assert!(!Path::new(&a).exists() && !Path::new(&b).exists());

        // Existing destination: revoke its title receipt after the actual
        // native stack/order admission, before even the first physical move.
        let c = artwork(&store, "Original loose C", None); // i18n: literal — native fixture
        store.move_entry(c.clone(), 1, None);
        let visible = store.list(None);
        let target = store.capture_stack_pick(visible.iter().find(|entry| entry.dir() == made).unwrap()).unwrap();
        let root_order = fs::read(root.join(ORDER_FILE)).unwrap();
        let stack_order = fs::read(into.join(ORDER_FILE)).unwrap();
        let c_doc = Path::new(&c).join(ARTWORK_FILE);
        let c_bytes = fs::read(&c_doc).unwrap();
        let refused = store.stack_picked_reviewed_sources(
            vec![made.clone(), c.clone()],
            &[&target],
            || true,
            |_| true,
            |_| false,
        );
        assert!(refused.is_none());
        assert_eq!(store.list(None), visible);
        assert_eq!(fs::read(root.join(ORDER_FILE)).unwrap(), root_order);
        assert_eq!(fs::read(into.join(ORDER_FILE)).unwrap(), stack_order);
        assert_eq!(fs::read(&c_doc).unwrap(), c_bytes);
        let fresh = store
            .stack_picked_reviewed_sources(vec![made.clone(), c.clone()], &[&target], || true, |_| true, |_| true)
            .unwrap();
        assert_eq!(fresh, made);
        assert_eq!(store.list(Some(made.clone())).len(), 3);
        assert_eq!(fs::read(into.join(name_of(Path::new(&c))).join(ARTWORK_FILE)).unwrap(), c_bytes);
        drop(target);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn mobile_reviewed_gallery_picks_refuse_new_stack_members_and_reused_artwork_paths() {
        let (root, store, dirs) = mixed_gallery();
        let one = dirs["One"].clone();
        let two = dirs["Two"].clone();
        let capture = |dir: &str| {
            let entry = store.list(None).into_iter().find(|entry| entry.dir() == dir).unwrap();
            store.capture_mobile_gallery_pick(entry).expect("current exact mobile pick")
        };
        let picked_one = capture(&one);
        let picked_two = capture(&two);
        let extra = artwork(&store, "Fresh undisplayed child", Some(two.clone()));
        let root_order = fs::read(root.join(ORDER_FILE)).unwrap();
        let extra_bytes = fs::read(Path::new(&extra).join(ARTWORK_FILE)).unwrap();
        let visible = store.list(None);
        let root_order = fs::read(root.join(ORDER_FILE)).unwrap_or(root_order);
        assert!(!store.mobile_gallery_pick_current(picked_two.clone()));
        assert!(!store.duplicate_mobile_gallery_pick(picked_two.clone()));
        assert!(!store.delete_mobile_gallery_pick(picked_two.clone()));
        assert!(!store.stack_mobile_gallery_picks(vec![picked_one.clone(), picked_two]));
        assert_eq!(fs::read(root.join(ORDER_FILE)).unwrap(), root_order);
        assert_eq!(store.list(None), visible);
        assert_eq!(fs::read(Path::new(&extra).join(ARTWORK_FILE)).unwrap(), extra_bytes);
        let fresh_two = capture(&two);
        assert!(store.stack_mobile_gallery_picks(vec![picked_one, fresh_two]));
        assert!(
            Path::new(&one).join(name_of(Path::new(&extra))).join(ARTWORK_FILE).is_file()
                || Path::new(&two).join(name_of(Path::new(&extra))).join(ARTWORK_FILE).is_file()
        );

        let loose = artwork(&store, "Loose original", None);
        let old = capture(&loose);
        let relocated = root.join("retired-loose");
        fs::rename(&loose, &relocated).unwrap();
        fs::create_dir(&loose).unwrap();
        let new_bytes = fs::read(relocated.join(ARTWORK_FILE)).unwrap();
        fs::write(Path::new(&loose).join(ARTWORK_FILE), &new_bytes).unwrap();
        assert!(!store.mobile_gallery_pick_artwork_current(old.clone(), loose.clone()));
        assert!(!store.delete_mobile_gallery_pick(old.clone()));
        assert!(!store.duplicate_mobile_gallery_pick(old));
        assert_eq!(fs::read(Path::new(&loose).join(ARTWORK_FILE)).unwrap(), new_bytes);
        assert_eq!(fs::read(relocated.join(ARTWORK_FILE)).unwrap(), new_bytes);
        let fresh = capture(&loose);
        assert!(store.delete_mobile_gallery_pick(fresh));
        assert!(!Path::new(&loose).exists() && relocated.exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn reviewed_stack_merge_refuses_new_members_and_replaced_member_owners_before_moves() {
        let (root, store, dirs) = mixed_gallery();
        let one = dirs["One"].clone();
        let two = dirs["Two"].clone();
        let capture = |dir: &str| {
            let entry = store.list(None).into_iter().find(|entry| entry.dir() == dir).unwrap();
            store.capture_stack_pick(&entry).expect("current visible complete stack")
        };
        let current_one = capture(&one);
        let current_two = capture(&two);
        let extra = artwork(&store, "A freshly published child", Some(two.clone()));
        let before_root = fs::read(root.join(ORDER_FILE)).unwrap();
        let before_one = fs::read(Path::new(&one).join(ORDER_FILE)).unwrap();
        let before_two = fs::read(Path::new(&two).join(ORDER_FILE)).unwrap();
        let bytes = fs::read(Path::new(&extra).join(ARTWORK_FILE)).unwrap();
        let stale = store.stack_picked_reviewed(vec![one.clone(), two.clone()], &[&current_one, &current_two]);
        assert!(stale.is_none(), "unreviewed physical member must not join a selected stack merge");
        assert_eq!(fs::read(root.join(ORDER_FILE)).unwrap(), before_root);
        assert_eq!(fs::read(Path::new(&one).join(ORDER_FILE)).unwrap(), before_one);
        assert_eq!(fs::read(Path::new(&two).join(ORDER_FILE)).unwrap(), before_two);
        assert_eq!(fs::read(Path::new(&extra).join(ARTWORK_FILE)).unwrap(), bytes);
        assert!(Path::new(&two).exists());

        // A fresh selection is valid until a different directory reuses one
        // of the same reviewed names. Equal names and bytes aren't identity.
        let now_one = capture(&one);
        let now_two = capture(&two);
        let extra_path = Path::new(&extra);
        let kept = root.with_extension("reviewed-stack-retained-member");
        let _ = fs::remove_dir_all(&kept);
        fs::rename(extra_path, &kept).unwrap();
        fs::create_dir(extra_path).unwrap();
        fs::write(extra_path.join(ARTWORK_FILE), &bytes).unwrap();
        let before_root = fs::read(root.join(ORDER_FILE)).unwrap();
        let before_two = fs::read(Path::new(&two).join(ORDER_FILE)).unwrap();
        assert!(store.stack_picked_reviewed(vec![one.clone(), two.clone()], &[&now_one, &now_two]).is_none());
        assert_eq!(fs::read(root.join(ORDER_FILE)).unwrap(), before_root);
        assert_eq!(fs::read(Path::new(&two).join(ORDER_FILE)).unwrap(), before_two);
        assert_eq!(fs::read(kept.join(ARTWORK_FILE)).unwrap(), bytes);
        assert_eq!(fs::read(extra_path.join(ARTWORK_FILE)).unwrap(), bytes);
        assert!(Path::new(&two).exists());

        // Only an explicit renewed inventory authorizes the present members.
        let latest_one = capture(&one);
        let latest_two = capture(&two);
        assert_eq!(
            store.stack_picked_reviewed(vec![one.clone(), two.clone()], &[&latest_one, &latest_two]),
            Some(one.clone())
        );
        assert!(!Path::new(&two).exists());
        let moved = Path::new(&one).join(extra_path.file_name().unwrap());
        assert_eq!(fs::read(moved.join(ARTWORK_FILE)).unwrap(), bytes);
        assert_eq!(fs::read(kept.join(ARTWORK_FILE)).unwrap(), bytes);
        drop((current_one, current_two, now_one, now_two, latest_one, latest_two));
        let _ = fs::remove_dir_all(kept);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn mobile_reviewed_drag_uses_visible_neighbors_and_only_the_exact_sprung_stack() {
        let root = std::env::temp_dir().join(format!("menrva-mobile-drag-{}", fresh_name()));
        let store = ArtworkStore::open_keeping_empty_stacks(root.to_string_lossy().into_owned());
        let h = store.new_folder(None);
        let damaged = b"{not a readable artwork";
        fs::write(Path::new(&h).join(ARTWORK_FILE), damaged).unwrap();
        let (a, b, c) = (artwork(&store, "A", None), artwork(&store, "B", None), artwork(&store, "C", None));
        let names = |dirs: &[&String]| dirs.iter().map(|dir| name_of(Path::new(dir))).collect::<Vec<_>>();
        fs::write(root.join(ORDER_FILE), names(&[&h, &a, &b, &c]).join("\n") + "\n").unwrap();
        let row = |dir: &str| store.list(None).into_iter().find(|entry| entry.dir() == dir).unwrap();
        let held = store.capture_mobile_gallery_drag_row(row(&c)).unwrap();
        let before = row(&a);
        let after = row(&b);
        assert!(store.move_mobile_gallery_drag(held.clone(), Some(before.clone()), Some(after.clone()), None));
        assert_eq!(
            fs::read_to_string(root.join(ORDER_FILE)).unwrap().lines().map(str::to_owned).collect::<Vec<_>>(),
            names(&[&h, &a, &c, &b]),
        );
        let order = fs::read(root.join(ORDER_FILE)).unwrap();
        assert!(!store.move_mobile_gallery_drag(held.clone(), Some(after), Some(before), None));
        assert_eq!(fs::read(root.join(ORDER_FILE)).unwrap(), order);
        assert_eq!(fs::read(Path::new(&h).join(ARTWORK_FILE)).unwrap().as_slice(), damaged);

        // An incomplete/hidden stack is not a truly empty zero-anchor target.
        let stack = root.join(fresh_name());
        fs::create_dir(&stack).unwrap();
        assert!(write_stack_name(&stack, "Spring"));
        let stack_text = stack.to_string_lossy().into_owned();
        let target = store.capture_mobile_gallery_drag_row(row(&stack_text)).unwrap();
        let hidden = store.new_folder(Some(stack_text.clone()));
        fs::write(Path::new(&hidden).join(ARTWORK_FILE), damaged).unwrap();
        assert!(!store.move_mobile_gallery_drag(held.clone(), None, None, Some(target.clone())));
        assert!(Path::new(&c).is_dir());
        assert_eq!(fs::read(Path::new(&hidden).join(ARTWORK_FILE)).unwrap().as_slice(), damaged);
        // Explicit spring receipt is retained across navigation; same path
        // with a newly made stack cannot accept the old root-held artwork.
        let retained = root.join("retired-spring");
        fs::rename(&stack, &retained).unwrap();
        fs::create_dir(&stack).unwrap();
        assert!(write_stack_name(&stack, "Spring"));
        assert!(!store.mobile_gallery_drag_row_current(target.clone()));
        assert!(!store.move_mobile_gallery_drag(held.clone(), None, None, Some(target.clone())));
        assert!(!store.put_mobile_gallery_drag_onto(held.clone(), target));
        assert!(Path::new(&c).is_dir());
        assert_eq!(
            fs::read(retained.join(name_of(Path::new(&hidden))).join(ARTWORK_FILE)).unwrap().as_slice(),
            damaged
        );

        // A genuinely empty, freshly and explicitly aimed stack accepts the
        // transfer even before its cell geometry arrives.
        let current = store.capture_mobile_gallery_drag_row(row(&stack_text)).unwrap();
        assert!(store.move_mobile_gallery_drag(held, None, None, Some(current)));
        assert!(stack.join(name_of(Path::new(&c))).join(ARTWORK_FILE).is_file());
        assert!(!Path::new(&c).exists());

        // A named stack with an unreadable child can still accept insertion
        // at an actual visible anchor; no unseen physical index is guessed.
        let anchor = artwork(&store, "Visible anchor", None);
        let partial = store.stack(vec![anchor]);
        let hidden = store.new_folder(Some(partial.clone()));
        fs::write(Path::new(&hidden).join(ARTWORK_FILE), damaged).unwrap();
        let partial_target = store.capture_mobile_gallery_drag_row(row(&partial)).unwrap();
        let visible = store.list(Some(partial.clone())).into_iter().next().unwrap();
        let transfer = artwork(&store, "Transfer", None);
        let transfer_source = store.capture_mobile_gallery_drag_row(row(&transfer)).unwrap();
        assert!(store.move_mobile_gallery_drag(transfer_source, Some(visible), None, Some(partial_target)));
        assert!(Path::new(&partial).join(name_of(Path::new(&transfer))).join(ARTWORK_FILE).is_file());
        assert_eq!(fs::read(Path::new(&hidden).join(ARTWORK_FILE)).unwrap().as_slice(), damaged);

        let onto_source = artwork(&store, "Onto source", None);
        let onto_target = artwork(&store, "Onto target", None);
        let source = store.capture_mobile_gallery_drag_row(row(&onto_source)).unwrap();
        let target = store.capture_mobile_gallery_drag_row(row(&onto_target)).unwrap();
        assert!(store.put_mobile_gallery_drag_onto(source, target));
        assert!(store.list(None).iter().any(|entry| match entry {
            GalleryEntry::Stack { artworks, .. } =>
                artworks.iter().any(|artwork| artwork.name == "Onto source")
                    && artworks.iter().any(|artwork| artwork.name == "Onto target"),
            _ => false,
        }));
        drop(store);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn reviewed_gallery_gap_preserves_hidden_order_and_refuses_reversed_or_replaced_anchors() {
        let root = std::env::temp_dir().join(format!("menrva-gap-{}", fresh_name()));
        let store = ArtworkStore::open(root.to_string_lossy().into_owned());
        let h = store.new_folder(None);
        let damaged = b"{not a readable artwork";
        fs::write(Path::new(&h).join(ARTWORK_FILE), damaged).unwrap();
        let (a, b, c) = (artwork(&store, "A", None), artwork(&store, "B", None), artwork(&store, "C", None));
        let names = |dirs: &[&String]| dirs.iter().map(|d| name_of(Path::new(d))).collect::<Vec<_>>();
        let order =
            || fs::read_to_string(root.join(ORDER_FILE)).unwrap().lines().map(str::to_owned).collect::<Vec<_>>();
        fs::write(root.join(ORDER_FILE), names(&[&h, &a, &b, &c]).join("\n") + "\n").unwrap();
        let visible = store.list(None);
        assert_eq!(visible.iter().map(GalleryEntry::dir).collect::<Vec<_>>(), [a.as_str(), b.as_str(), c.as_str()]);
        let source = store.capture_gallery_drag(&visible[2]).unwrap();
        let gap = store.capture_gallery_drop_gap(&store.root(), Some(&visible[0]), Some(&visible[1])).unwrap();
        assert!(store.move_gallery_drag(&source, Some(&gap)));
        assert_eq!(order(), names(&[&h, &a, &c, &b]));
        assert_eq!(fs::read(Path::new(&h).join(ARTWORK_FILE)).unwrap().as_slice(), damaged);

        // Stable anchors retain their meaning when an independent insertion
        // changes the full order between the displayed neighboring rows.
        store.move_entry(c.clone(), 3, None);
        let x = artwork(&store, "Inserted", None);
        store.move_entry(x.clone(), 2, None);
        assert!(store.move_gallery_drag(&source, Some(&gap)));
        assert_eq!(order(), names(&[&h, &a, &x, &c, &b]));

        // Both anchors exist but their ordering has reversed. The user
        // never authorized this physical gap, so even order.txt is unchanged.
        store.move_entry(b.clone(), 1, None);
        let reversed = fs::read(root.join(ORDER_FILE)).unwrap();
        assert!(!store.move_gallery_drag(&source, Some(&gap)));
        assert_eq!(fs::read(root.join(ORDER_FILE)).unwrap(), reversed);

        // Capture that newly displayed B/A gap deliberately, then replace
        // A by equal bytes at the identical pathname. The retained owner,
        // not its name/size, determines whether it is still an anchor.
        let visible = store.list(None);
        let first = visible.iter().find(|e| e.dir() == b).unwrap();
        let second = visible.iter().find(|e| e.dir() == a).unwrap();
        let fresh = store.capture_gallery_drop_gap(&store.root(), Some(first), Some(second)).unwrap();
        let at = Path::new(&a);
        let retained = root.with_extension("gap-retained-anchor");
        let _ = fs::remove_dir_all(&retained);
        let bytes = fs::read(at.join(ARTWORK_FILE)).unwrap();
        fs::rename(at, &retained).unwrap();
        fs::create_dir(at).unwrap();
        fs::write(at.join(ARTWORK_FILE), &bytes).unwrap();
        let before = fs::read(root.join(ORDER_FILE)).unwrap();
        assert!(!store.move_gallery_drag(&source, Some(&fresh)));
        assert_eq!(fs::read(root.join(ORDER_FILE)).unwrap(), before);
        assert_eq!(fs::read(retained.join(ARTWORK_FILE)).unwrap(), bytes);
        assert_eq!(fs::read(at.join(ARTWORK_FILE)).unwrap(), bytes);
        drop((source, gap, fresh));
        let _ = fs::remove_dir_all(retained);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn reviewed_gallery_gap_transfers_into_stack_with_hidden_members_and_back_to_root_front() {
        let root = std::env::temp_dir().join(format!("menrva-gap-stack-{}", fresh_name()));
        let store = ArtworkStore::open(root.to_string_lossy().into_owned());
        let (a, b, c) = (artwork(&store, "A", None), artwork(&store, "B", None), artwork(&store, "C", None));
        let stack = store.stack(vec![a, b]);
        let original = fs::read(Path::new(&c).join(ARTWORK_FILE)).unwrap();
        let children = store.list(Some(stack.clone()));
        let h = store.new_folder(Some(stack.clone()));
        let damaged = b"{not a readable stack child";
        fs::write(Path::new(&h).join(ARTWORK_FILE), damaged).unwrap();
        let first = name_of(Path::new(children[0].dir()));
        let second = name_of(Path::new(children[1].dir()));
        let hidden = name_of(Path::new(&h));
        let name = name_of(Path::new(&c));
        let order_file = Path::new(&stack).join(ORDER_FILE);
        fs::write(&order_file, format!("{hidden}\n{first}\n{second}\n")).unwrap();
        let children = store.list(Some(stack.clone()));
        let visible = store.list(None);
        let source = store.capture_gallery_drag(visible.iter().find(|e| e.dir() == c).unwrap()).unwrap();
        let gap = store.capture_gallery_drop_gap(&stack, Some(&children[0]), Some(&children[1])).unwrap();
        assert!(store.move_gallery_drag(&source, Some(&gap)));
        assert_eq!(fs::read_to_string(&order_file).unwrap(), format!("{hidden}\n{first}\n{name}\n{second}\n"));
        assert!(!Path::new(&c).exists());
        let new_path = Path::new(&stack).join(&name);
        assert_eq!(fs::read(new_path.join(ARTWORK_FILE)).unwrap(), original);
        assert_eq!(fs::read(Path::new(&h).join(ARTWORK_FILE)).unwrap().as_slice(), damaged);

        // The deliberate Way Back action is still the physical root front,
        // rather than a synthetic visible gap in an unseen container.
        let shown = store.list(Some(stack.clone()));
        let child = shown.iter().find(|e| Path::new(e.dir()) == new_path).unwrap();
        let returning = store.capture_gallery_drag(child).unwrap();
        assert!(store.move_gallery_drag(&returning, None));
        assert_eq!(fs::read_to_string(root.join(ORDER_FILE)).unwrap().lines().next(), Some(name.as_str()));
        assert_eq!(fs::read(Path::new(&c).join(ARTWORK_FILE)).unwrap(), original);
        assert_eq!(fs::read(Path::new(&h).join(ARTWORK_FILE)).unwrap().as_slice(), damaged);
        drop((source, gap, returning));
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn direct_gallery_move_never_clobbers_empty_child_reservation_or_nests_stack() {
        let (root, store, dirs) = mixed_gallery();
        let a = PathBuf::from(&dirs["A"]);
        let target = PathBuf::from(&dirs["One"]);
        let clash = target.join(a.file_name().unwrap());
        // Represents the exact gap between another new artwork's exclusive
        // directory reservation and writing its first marker/document. Unix
        // ordinary rename would silently replace even this empty directory.
        fs::create_dir(&clash).unwrap();
        let empty_identity = DuplicateDir::capture(&clash).unwrap();
        let a_before = fs::read(a.join(ARTWORK_FILE)).unwrap();
        store.move_entry(dirs["A"].clone(), 0, Some(dirs["One"].clone()));
        assert_eq!(fs::read(a.join(ARTWORK_FILE)).unwrap(), a_before);
        empty_identity.verify().unwrap();
        assert!(fs::read_dir(&clash).unwrap().next().is_none());
        store.put_onto(dirs["A"].clone(), dirs["One"].clone());
        assert_eq!(fs::read(a.join(ARTWORK_FILE)).unwrap(), a_before);
        empty_identity.verify().unwrap();
        assert!(fs::read_dir(&clash).unwrap().next().is_none());
        drop(empty_identity);
        fs::remove_dir(&clash).unwrap();
        // A legitimate direct drop after removing the collision is still
        // ordered first; the cover's first artwork becomes the moved one.
        store.put_onto(dirs["A"].clone(), dirs["One"].clone());
        assert!(!a.exists());
        assert_eq!(fs::read(clash.join(ARTWORK_FILE)).unwrap(), a_before);
        assert_eq!(shown(&store, Some(dirs["One"].clone()))[0], "A");
        let nested = target.join(name_of(Path::new(&dirs["Two"])));
        store.move_entry(dirs["Two"].clone(), 0, Some(dirs["One"].clone()));
        store.put_onto(dirs["Two"].clone(), dirs["One"].clone());
        assert!(Path::new(&dirs["Two"]).join(STACK_FILE).is_file());
        assert!(!nested.exists());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn gallery_moves_refuse_foreign_and_stale_member_paths_without_touching_either_tree() {
        let (root, store, dirs) = mixed_gallery();
        let other = std::env::temp_dir().join(format!("menrva-foreign-move-{}", fresh_name()));
        let external = ArtworkStore::open(other.to_string_lossy().into_owned());
        let foreign = artwork(&external, "Foreign", None);
        let path = PathBuf::from(&foreign);
        let before = fs::read(path.join(ARTWORK_FILE)).unwrap();
        let local = PathBuf::from(&dirs["A"]);
        let local_before = fs::read(local.join(ARTWORK_FILE)).unwrap();
        store.move_entry(foreign.clone(), 0, Some(dirs["One"].clone()));
        store.put_onto(dirs["A"].clone(), foreign.clone());
        assert!(store.stack(vec![foreign.clone()]).is_empty());
        assert_eq!(fs::read(path.join(ARTWORK_FILE)).unwrap(), before);
        assert_eq!(fs::read(local.join(ARTWORK_FILE)).unwrap(), local_before);
        assert!(!Path::new(&dirs["One"]).join(name_of(&path)).exists());
        let stale = root.join("absent");
        store.move_entry(stale.to_string_lossy().into_owned(), 0, None);
        assert!(!stale.exists());
        let _ = fs::remove_dir_all(root);
        let _ = fs::remove_dir_all(other);
    }

    #[test]
    fn stack_never_overwrites_an_artwork_already_in_the_stack() {
        let (root, store, dirs) = mixed_gallery();
        // a folder in "One" of the same name as A's (no two should share one, but if they did)
        let clash = Path::new(&dirs["One"]).join(name_of(Path::new(&dirs["A"])));
        fs::create_dir_all(&clash).unwrap();
        let json = serde_json::json!({ "name": "Clash", "document": { "width": 8, "height": 8 } });
        fs::write(clash.join(ARTWORK_FILE), json.to_string()).unwrap();
        store.stack_picked(vec![dirs["A"].clone(), dirs["One"].clone()]);
        // A stays where it was, whole; the one in the stack is untouched
        assert_eq!(name_in(&dirs["A"]), "A");
        assert_eq!(name_in(&clash.to_string_lossy()), "Clash");
        let mut all: Vec<String> = shown(&store, None);
        all.sort();
        assert_eq!(all, names(&["A", "D", "One[Clash,B,C]", "Two[E]"]));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_drag_resting_on_the_way_back_or_a_stack_opens_it_once() {
        let mut rest = DragRest::default();
        // on the way back: nothing until it has rested there long enough, then once
        assert!(!rest.over(Some(""), 1000));
        assert_eq!(rest.resting_on(), Some(""));
        assert_eq!(rest.waiting(1100), Some(GALLERY_SPRING_MS - 100));
        assert!(!rest.over(Some(""), 1000 + GALLERY_SPRING_MS - 1));
        assert!(rest.over(Some(""), 1000 + GALLERY_SPRING_MS));
        assert!(!rest.over(Some(""), 1000 + GALLERY_SPRING_MS * 3));
        assert_eq!(rest.resting_on(), None);
        // moved onto a stack it waits again; off everything, it forgets
        assert!(!rest.over(Some("stack"), 5000));
        assert!(!rest.over(None, 5300));
        assert!(!rest.over(Some("stack"), 5400));
        assert!(!rest.over(Some("stack"), 5400 + GALLERY_SPRING_MS - 1));
        assert!(rest.over(Some("stack"), 5400 + GALLERY_SPRING_MS));
        // from one to another, the time starts again
        assert!(!rest.over(Some("a"), 0));
        assert!(!rest.over(Some("b"), GALLERY_SPRING_MS));
        assert!(rest.over(Some("b"), GALLERY_SPRING_MS * 2));
    }

    #[test]
    fn an_artwork_taken_out_of_its_stack_goes_where_it_is_let_go() {
        let (root, store, dirs) = mixed_gallery();
        let in_stack = |name: &str| -> String {
            store
                .list(Some(dirs["One"].clone()))
                .iter()
                .map(|e| e.dir().to_owned())
                .find(|d| name_in(d) == name)
                .unwrap()
        };
        // let go between D and Two in the gallery: out of its stack, there, whole
        let b = in_stack("B");
        store.move_entry(b.clone(), 3, Some(store.root()));
        assert_eq!(shown(&store, None), names(&["A", "One[C]", "D", "B", "Two[E]"]));
        let now = root.join(name_of(Path::new(&b)));
        assert_eq!(name_in(&now.to_string_lossy()), "B");
        assert!(!Path::new(&b).exists());
        // let go on the way back: to the gallery's front; the emptied stack goes
        store.move_entry(in_stack("C"), 0, Some(store.root()));
        assert_eq!(shown(&store, None), names(&["C", "A", "D", "B", "Two[E]"]));
        assert!(!Path::new(&dirs["One"]).exists());
        let _ = fs::remove_dir_all(&root);
    }

    fn actions(fit: &GalleryHeaderFit) -> Vec<GalleryAction> {
        fit.buttons.iter().map(|b| b.action).collect()
    }

    /// "ProCraft" at its own size, about as wide as it is drawn.
    const TITLE: f32 = 150.0;

    #[test]
    fn a_tablet_title_row_is_laid_out_as_it_always_was() {
        use GalleryAction::*;
        // tablets upright and on their side: Select, Import and Photo, the title at its size; the
        // capsule 12 left of + (44, 20 in)
        for (width, landscape) in [(640.0, false), (744.0, false), (800.0, false), (1024.0, true), (1280.0, true)] {
            let fit = gallery_header_fit(width, 32.0, TITLE, false, landscape, false);
            assert_eq!(actions(&fit), [Select, Import, Photo], "{width}");
            assert!(fit.more.is_empty());
            assert_eq!(fit.capsule_width, 69.0 + 71.0 + 66.0);
            assert_eq!(fit.capsule_left, width - 20.0 - 44.0 - 12.0 - fit.capsule_width);
            assert_eq!(fit.title_scale, 1.0, "{width}");
            // selecting: on its side Stack, Preview, Share, Duplicate and Delete; upright Share,
            // Delete and More (Preview, Stack, Duplicate); the round button 13 right of them
            let picking = gallery_header_fit(width, 32.0, TITLE, true, landscape, false);
            if landscape {
                assert_eq!(actions(&picking), [Stack, Preview, Share, Duplicate, Delete], "{width}");
                assert!(picking.more.is_empty());
            } else {
                assert_eq!(actions(&picking), [Share, Delete, More], "{width}");
                assert_eq!(picking.more, [Preview, Stack, Duplicate]);
            }
            assert_eq!(picking.capsule_left, width - 20.0 - 44.0 - 13.0 - picking.capsule_width);
            assert_eq!(picking.title_scale, 1.0, "{width}");
        }
        // in a stack, selecting: no Stack, in the row or under More
        let fit = gallery_header_fit(1024.0, 60.0, TITLE, true, true, true);
        assert_eq!(actions(&fit), [Preview, Share, Duplicate, Delete]);
        let fit = gallery_header_fit(744.0, 60.0, TITLE, true, false, true);
        assert_eq!(fit.more, [Preview, Duplicate]);
    }

    #[test]
    fn a_narrow_window_keeps_the_title_on_one_line_beside_fewer_buttons() {
        use GalleryAction::*;
        // a phone upright (411 wide): More alone holds them all; the title fits at its size
        let fit = gallery_header_fit(411.0, 32.0, TITLE, false, false, false);
        assert_eq!(actions(&fit), [More]);
        assert_eq!(fit.more, [Select, Import, Photo]);
        assert_eq!(fit.capsule_width, GALLERY_MORE_ALONE);
        assert_eq!(fit.title_scale, 1.0);
        assert!(32.0 + TITLE + 12.0 <= fit.capsule_left);
        let picking = gallery_header_fit(411.0, 32.0, TITLE, true, false, false);
        assert_eq!(actions(&picking), [More]);
        assert_eq!(picking.more, [Stack, Preview, Share, Duplicate, Delete]);
        // a window too narrow to give the room 300: Select and More (Import, Photo)
        let fit = gallery_header_fit(500.0, 32.0, TITLE, false, false, false);
        assert_eq!(actions(&fit), [Select, More]);
        assert_eq!(fit.more, [Import, Photo]);
        assert!(fit.title_room >= TITLE);
        // on its side but not 560 of room: Share, Delete and More
        let picking = gallery_header_fit(700.0, 32.0, TITLE, true, true, false);
        assert_eq!(actions(&picking), [Share, Delete, More]);
        // a long stack name shrinks to fit beside the buttons, no smaller than 0.3, and the room
        // it gets never runs under the capsule
        for width in [300.0, 360.0, 411.0, 500.0, 640.0, 900.0] {
            for selecting in [false, true] {
                let fit = gallery_header_fit(width, 60.0, 900.0, selecting, width > 600.0, true);
                assert!(fit.title_scale >= 0.3 && fit.title_scale <= 1.0);
                assert!(60.0 + fit.title_room + 12.0 <= fit.capsule_left + 0.01 || fit.title_room == 0.0);
                if fit.title_scale > 0.3 && fit.title_scale < 1.0 {
                    assert!((900.0 * fit.title_scale - fit.title_room).abs() < 0.01, "{width} {fit:?}");
                }
                assert!(fit.capsule_left + fit.capsule_width + 44.0 + 20.0 <= width + 13.01);
            }
        }
    }

    #[test]
    fn a_tablet_gallery_keeps_its_columns_and_a_narrow_window_gets_bigger_cells() {
        // tablets as always: three across upright, four on their side
        for (width, landscape, columns) in [
            (640.0, false, 3),
            (744.0, false, 3),
            (800.0, false, 3),
            (1024.0, true, 4),
            (1133.0, true, 4),
            (1280.0, true, 4),
        ] {
            assert_eq!(gallery_columns(width, landscape), columns, "{width}");
        }
        // a phone upright (and a window as narrow): two across, each cell's picture box (the
        // pitch less 40 across, less 82 down) a usable size, where three left it tiny
        for width in [320.0, 360.0, 393.0, 411.0, 480.0] {
            let columns = gallery_columns(width, false);
            assert_eq!(columns, 2, "{width}");
            let pitch = width / columns as f32;
            assert!(pitch - 40.0 >= 120.0 && pitch - 82.0 >= 78.0, "{width}");
        }
        // half a tablet: three; very narrow: one; a phone on its side: four
        assert_eq!(gallery_columns(560.0, false), 3);
        assert_eq!(gallery_columns(240.0, false), 1);
        assert_eq!(gallery_columns(851.0, true), 4);
        // never fewer columns for a wider window, upright
        let mut last = 0;
        for w in (200..1400).step_by(10) {
            let n = gallery_columns(w as f32, false);
            assert!(n >= last, "{w}");
            last = n;
        }
    }

    /// The name kept in the artwork's file in `dir`.
    fn name_in(dir: &str) -> String {
        let text = fs::read_to_string(Path::new(dir).join(ARTWORK_FILE)).unwrap();
        serde_json::from_str::<serde_json::Value>(&text).unwrap()["name"].as_str().unwrap().to_owned()
    }

    #[cfg(any(unix, windows))]
    #[test]
    fn actual_artwork_title_edit_rejects_a_later_save_and_a_live_session() {
        use crate::history_size_tests::{gpu, new_canvas, opened, text};
        let gpu = gpu().expect("actual native renderer required");
        let root = std::env::temp_dir().join(format!("menrva-artwork-title-revision-{}", fresh_name()));
        let store = ArtworkStore::open(text(&root));
        let dir = PathBuf::from(store.new_folder(None));
        {
            let canvas = new_canvas(&gpu, 12, 10);
            assert!(canvas.set_name("Original drawing".into())); // i18n: literal — fixture title
            canvas.save(text(&dir)).unwrap();
        }
        let file = dir.join(ARTWORK_FILE);
        let row = store.published_artwork_at(&text(&dir)).unwrap();
        let stale = store.capture_artwork_rename(&row).unwrap();
        let original = fs::read(&file).unwrap();
        {
            let canvas = opened(&dir, &gpu);
            assert!(canvas.set_name("Other editor".into())); // i18n: literal — fixture title
            canvas.save(text(&dir)).unwrap();
        }
        let current = fs::read(&file).unwrap();
        assert_ne!(original, current);
        let previous = dir.join(crate::previous::FOLDER).join(ARTWORK_FILE);
        let kept = fs::read(&previous).unwrap();
        assert_eq!(kept, original);
        assert!(store.capture_artwork_rename(&row).is_none());
        assert!(!store.rename_artwork_reviewed(&stale, "Stale field")); // i18n: literal — fixture title
        assert_eq!(fs::read(&file).unwrap(), current);
        assert_eq!(fs::read(&previous).unwrap(), kept);
        assert_eq!(store.artwork_after_rename(&stale).unwrap().name, "Other editor"); // i18n: literal — fixture title

        let exact = store.capture_published_artwork_receipt(&text(&dir)).unwrap();
        let opening = crate::folders::Opening::begin(&dir);
        assert!(!store.rename_artwork_reviewed(&exact, "Opening edit")); // i18n: literal — fixture title
        drop(opening);
        let live = opened(&dir, &gpu);
        assert!(!store.rename_artwork_reviewed(&exact, "Live edit")); // i18n: literal — fixture title
        store.rename(text(&dir), "Legacy live edit".into()); // i18n: literal — fixture title
        assert_eq!(fs::read(&file).unwrap(), current);
        assert_eq!(fs::read(&previous).unwrap(), kept);
        drop(live);
        // Opening may keep the current previous version. Title editing must not change any version
        // the actual opener left behind, even if the opening itself advanced the keeper.
        let prior_to_rename = fs::read(&previous).unwrap();
        let changes = crate::project::changes_in(&dir).unwrap();
        let exact = store.capture_published_artwork_receipt(&text(&dir)).unwrap();
        assert!(store.rename_artwork_reviewed(&exact, " Reviewed title ")); // i18n: literal — fixture title
        assert_eq!(store.artwork_after_rename(&exact).unwrap().name, "Reviewed title"); // i18n: literal — fixture title
        assert_eq!(crate::project::changes_in(&dir), Some(changes + 1));
        assert_eq!(fs::read(&previous).unwrap(), prior_to_rename);
        let renamed = fs::read(&file).unwrap();
        store.rename(text(&dir), "Reviewed title".into()); // i18n: literal — fixture title
        assert_eq!(fs::read(&file).unwrap(), renamed);
        assert_eq!(crate::project::changes_in(&dir), Some(changes + 1));
        drop(exact);
        drop(stale);
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(any(unix, windows))]
    #[test]
    fn reviewed_artwork_title_keeps_actual_saved_bytes_on_staging_failure_and_competing_edit() {
        use crate::storage::{FullDisk, simulated};
        let _one = simulated::ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        simulated::fresh();
        let root = std::env::temp_dir().join(format!("menrva-artwork-title-stage-{}", fresh_name()));
        let store = ArtworkStore::open(root.to_string_lossy().into_owned());
        let dir = artwork(&store, "Original", None); // i18n: literal — fixture title
        let path = Path::new(&dir);
        let file = path.join(ARTWORK_FILE);
        let original = fs::read(&file).unwrap();
        let receipt = store.capture_published_artwork_receipt(&dir).unwrap();
        let full = FullDisk::at(&root, 0);
        assert!(!store.rename_artwork_reviewed(&receipt, "Disk refused")); // i18n: literal — fixture title
        assert!(full.refused() > 0);
        drop(full);
        assert_eq!(fs::read(&file).unwrap(), original);
        let no_stage = || {
            !fs::read_dir(path)
                .unwrap()
                .flatten()
                .any(|e| e.file_name().to_string_lossy().starts_with(".artwork-rename-"))
        };
        assert!(no_stage());

        // A valid competing metadata edit after our new file was staged must survive unchanged.
        let mut other: serde_json::Value = serde_json::from_slice(&original).unwrap();
        other["name"] = "Other saved title".into(); // i18n: literal — fixture title
        other["changes"] = 7.into();
        let other = serde_json::to_vec(&other).unwrap();
        let (external_file, external) = (file.clone(), other.clone());
        ARTWORK_RENAME_STAGED
            .with(|slot| slot.set(Some(Box::new(move || fs::write(external_file, external).unwrap()))));
        assert!(!store.rename_artwork_reviewed(&receipt, "Staged stale edit")); // i18n: literal — fixture title
        assert_eq!(fs::read(&file).unwrap(), other);
        assert!(no_stage());
        let renewed = store.capture_published_artwork_receipt(&dir).unwrap();
        assert!(store.rename_artwork_reviewed(&renewed, "Renewed title")); // i18n: literal — fixture title
        assert_eq!(name_in(&dir), "Renewed title"); // i18n: literal — fixture title
        assert_eq!(crate::project::changes_in(path), Some(8));
        assert!(no_stage());
        drop(renewed);
        drop(receipt);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn artworks_are_listed_stacked_moved_duplicated_and_renamed() {
        let root = std::env::temp_dir().join(format!("procraft-gallery-{}-{}", std::process::id(), fresh_name()));
        let store = ArtworkStore::open(root.to_string_lossy().into_owned());
        let a = artwork(&store, "A", None);
        let b = artwork(&store, "B", None);
        let c = artwork(&store, "C", None);
        // placed newest first (they may share a time: put them in a known order)
        store.move_entry(a.clone(), 0, None);
        store.move_entry(b.clone(), 1, None);
        store.move_entry(c.clone(), 2, None);
        assert_eq!(shown(&store, None), names(&["A", "B", "C"]));
        let list = store.list(None);
        assert!(
            matches!(&list[0], GalleryEntry::Artwork { artwork } if artwork.width == 64 && artwork.height == 32),
            "{list:?}"
        );
        // a duplicate goes right after its original, with all its files
        fs::create_dir_all(Path::new(&a).join("layers")).unwrap();
        fs::write(Path::new(&a).join("layers").join("1.bin"), [7u8; 3]).unwrap();
        let copy = store.duplicate(a.clone());
        assert_eq!(shown(&store, None), names(&["A", "A", "B", "C"]));
        assert_eq!(fs::read(Path::new(&copy).join("layers").join("1.bin")).unwrap(), [7u8; 3]);
        assert!(Path::new(&copy).join(ARTWORK_FILE).is_file());
        // C dropped onto B makes a stack where B was, C first
        store.put_onto(c.clone(), b.clone());
        let stack = match &store.list(None)[2] {
            GalleryEntry::Stack { dir, .. } => dir.clone(),
            other => panic!("{other:?}"),
        };
        assert_eq!(shown(&store, None), names(&["A", "A", "Stack[C,B]"]));
        store.rename_stack(stack.clone(), "Mine".into());
        store.rename(a.clone(), "  First ".into());
        assert_eq!(shown(&store, None), names(&["First", "A", "Mine[C,B]"]));
        // out of the stack to the front of the gallery
        let c_now = Path::new(&stack).join(name_of(Path::new(&c))).to_string_lossy().into_owned();
        store.move_entry(c_now, 0, Some(store.root()));
        assert_eq!(shown(&store, None), names(&["C", "First", "A", "Mine[B]"]));
        // the last one out, the stack goes
        let b_now = Path::new(&stack).join(name_of(Path::new(&b))).to_string_lossy().into_owned();
        store.move_entry(b_now, 4, Some(store.root()));
        assert_eq!(shown(&store, None), names(&["C", "First", "A", "B"]));
        assert!(!Path::new(&stack).exists());
        // two picked make a stack where the first of them was, in the gallery's order
        let list = store.list(None);
        let dir = |i: usize| list[i].dir().to_owned();
        store.stack(vec![dir(3), dir(1)]);
        assert_eq!(shown(&store, None), names(&["C", "Stack[First,B]", "A"]));
        assert!(store.most_recent().is_some());
        // a stack duplicated: right after it, a copy of each of its artworks in its order, each
        // in a folder of its own
        let stack = store.list(None)[1].dir().to_owned();
        store.rename_stack(stack.clone(), "Pair".into());
        let copy = store.duplicate(stack.clone());
        assert_eq!(shown(&store, None), names(&["C", "Pair[First,B]", "Pair[First,B]", "A"]));
        let inside = |dir: &str| -> Vec<String> {
            store.list(Some(dir.to_owned())).iter().map(|e| name_of(Path::new(e.dir()))).collect()
        };
        let (was, now) = (inside(&stack), inside(&copy));
        assert_eq!(now.len(), 2);
        assert!(now.iter().all(|n| !was.contains(n)), "{was:?} {now:?}");
        // deleted, its artworks go with it
        store.delete(copy.clone());
        assert_eq!(shown(&store, None), names(&["C", "Pair[First,B]", "A"]));
        let _ = fs::remove_dir_all(&root);
    }
}
