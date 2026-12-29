//! The palettes, the same in every app: kept in a JSON file the app names, each change written at
//! once; with the default one shown under the colour pickers. Colours are 0xRRGGBB.

use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

use menrva_engine::palette::{
    self, MunsellStudy, MunsellStudyIdentity, MunsellStudyPath, MunsellStudySample, MunsellStudySource, Palette,
};

use crate::storage::{self, Unread};
use crate::two_runs::merged_lists;
use crate::{message, tr, trf};

/// A palette as the panels show it: its name and its thirty swatches (empty slots none).
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct PaletteInfo {
    pub name: String,
    pub colors: Vec<Option<u32>>,
}

/// One coherent native list/default publication. The row epoch belongs only to this live store
/// owner: it is retained for a default-only choice, and changes whenever row continuity is lost.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct MobilePaletteSnapshot {
    pub rows: Vec<PaletteInfo>,
    pub active: u32,
    pub rows_epoch: u64,
}

type PaletteMessages = std::collections::HashMap<&'static str, &'static str>;

#[cfg(test)]
thread_local! {
    // Names projected, color Vec copies, and exact color slots copied.
    static PALETTE_PROJECTION_WORK: std::cell::Cell<[usize; 3]> = const { std::cell::Cell::new([0; 3]) };
}

fn study_sample(c: &crate::munsell::MunsellChip) -> MunsellStudySample {
    MunsellStudySample { hue: c.hue, value_tenths: c.value_tenths, chroma: c.chroma, rgb: c.rgb, in_gamut: c.in_gamut }
}

fn study_notation(sample: &MunsellStudySample) -> String {
    crate::munsell::notation(&crate::munsell::MunsellChip {
        hue: sample.hue,
        value_tenths: sample.value_tenths,
        chroma: sample.chroma,
        rgb: sample.rgb,
        in_gamut: sample.in_gamut,
    })
}

fn study_value(value_tenths: u8) -> String {
    if value_tenths.is_multiple_of(10) {
        (value_tenths / 10).to_string()
    } else {
        format!("{}.{}", value_tenths / 10, value_tenths % 10)
    }
}

/// Title recipe is a read-only projection of one catalog snapshot. Neither
/// translated labels nor user-authored names/notes participate in identity.
fn study_title(identity: &MunsellStudyIdentity, messages: &PaletteMessages) -> String {
    use MunsellStudySource::*;
    let label = |key: &'static str| messages.get(key).copied().unwrap_or(key);
    let pattern = |key: &'static str, fields: &[&str]| {
        crate::i18n::format_message(label(key), |index, out| {
            let Some(value) = index.parse::<usize>().ok().and_then(|i| fields.get(i)) else {
                return false;
            };
            out.push_str(value);
            true
        })
    };
    let (axis, key) = match &identity.source {
        Chroma { hue, value_tenths } => {
            (format!("{} V{}", crate::munsell::hue_label(*hue), study_value(*value_tenths)), message!("Chroma"))
        }
        Value { hue, chroma } => {
            (format!("{} C{chroma}", hue.map_or("N", crate::munsell::hue_label)), message!("Value"))
        }
        Hue { value_tenths, chroma } => (format!("V{}/C{chroma}", study_value(*value_tenths)), message!("Hue")),
        PreviousHue { anchor } => (study_notation(anchor), message!("Previous hue")),
        NextHue { anchor } => (study_notation(anchor), message!("Next hue")),
        OppositeHue { anchor } => (study_notation(anchor), message!("Opposite hue")),
        NeutralAtValue { anchor } => (study_notation(anchor), message!("Neutral at value")),
        Path { path, .. } => (
            String::new(),
            match path {
                MunsellStudyPath::Flat => message!("Flat spiral"),
                MunsellStudyPath::Cylindrical => message!("Cylindrical spiral"),
                MunsellStudyPath::Conical => message!("Conical spiral"),
                MunsellStudyPath::Circuit => message!("Inclined circuit"),
            },
        ),
        WorkingKey { .. } => (String::new(), message!("Munsell working key")),
    };
    let base = match &identity.source {
        WorkingKey { .. } => label(key).to_owned(),
        Path { .. } => pattern(message!("Munsell {0}"), &[label(key)]),
        _ => pattern(message!("Munsell {0} · {1}"), &[&axis, label(key)]),
    };
    if identity.pages > 1 {
        pattern(message!("{0} {1}/{2}"), &[&base, &identity.page.to_string(), &identity.pages.to_string()])
    } else {
        base
    }
}

fn shown_palette_name(p: &Palette, messages: &PaletteMessages) -> String {
    #[cfg(test)]
    PALETTE_PROJECTION_WORK.with(|work| {
        let mut counts = work.get();
        counts[0] += 1;
        work.set(counts);
    });
    match p.munsell_study.as_ref().filter(|s| s.generated_title) {
        // A generated fallback is explicitly stored by the producer. If
        // an older writer/editor kept provenance but changed the literal
        // name, preserve that literal rather than masking it.
        Some(study) if p.name == study_title(&study.identity, &PaletteMessages::new()) => {
            study_title(&study.identity, messages)
        }
        _ => p.name.clone(),
    }
}

fn palette_info(p: &Palette, messages: &PaletteMessages) -> PaletteInfo {
    #[cfg(test)]
    PALETTE_PROJECTION_WORK.with(|work| {
        let mut counts = work.get();
        counts[1] += 1;
        counts[2] += p.colors.len();
        work.set(counts);
    });
    PaletteInfo { name: shown_palette_name(p, messages), colors: p.colors.clone() }
}

impl From<&Palette> for PaletteInfo {
    fn from(p: &Palette) -> PaletteInfo {
        crate::i18n::with_messages(|messages| palette_info(p, messages))
    }
}

/// Existing stored v1 paths may have included a hidden endpoint. Compare
/// only the active source controls and complete ordered sample/page identity,
/// without migrating, renaming, or rewriting any existing palette.
fn same_study_identity(a: &MunsellStudyIdentity, b: &MunsellStudyIdentity) -> bool {
    if a == b {
        return true;
    }
    use MunsellStudySource::Path;
    let (
        Path { path: ap, anchor: aa, steps: as_, hue_travel: ah, value: av, chroma: ac, displayable: ad },
        Path { path: bp, anchor: ba, steps: bs, hue_travel: bh, value: bv, chroma: bc, displayable: bd },
    ) = (&a.source, &b.source)
    else {
        return false;
    };
    a.version == b.version
        && a.samples == b.samples
        && a.page == b.page
        && a.pages == b.pages
        && ap == bp
        && aa == ba
        && as_ == bs
        && ah == bh
        && (ap == &MunsellStudyPath::Flat || av == bv)
        && (ap == &MunsellStudyPath::Cylindrical || ac == bc)
        && ad == bd
}

fn same_study_page(a: &Palette, b: &Palette) -> bool {
    a.colors == b.colors
        && a.munsell_study
            .as_ref()
            .zip(b.munsell_study.as_ref())
            .is_some_and(|(a, b)| same_study_identity(&a.identity, &b.identity))
}

/// The palettes kept in `file` and which is the default, or why they can't be had.
fn read_file(file: &std::path::Path) -> Result<(Vec<Palette>, usize), Unread> {
    palette::read_store(&storage::read_text(file)?).ok_or(Unread::Damaged)
}

/// A user choice that must survive an unsuccessful write and a later retry.
/// The ordinary inferred default policy remains for edits that did not choose one.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum DefaultPreference {
    #[default]
    Inferred,
    Chosen,
    Front,
}

#[derive(Clone, Copy)]
enum DefaultChange {
    Retain,
    Choose(usize),
    InsertFirst,
    Delete(usize),
}

/// The actual snapshot to write and retain: with what another run changed there since this one
/// `held` it. Not while the file can't be read, or if conflicting last-row deletions leave no
/// valid palette store. Neither failure authorizes replacing the existing file.
fn with_other_runs(
    file: &Path,
    held: &(Vec<Palette>, usize),
    ours: &(Vec<Palette>, usize),
    preference: DefaultPreference,
) -> io::Result<((Vec<Palette>, usize), bool)> {
    let theirs = match storage::read_soon(|| read_file(file)) {
        Ok(theirs) => theirs,
        Err(Unread::NotNow) => return Err(io::ErrorKind::PermissionDenied.into()),
        Err(why) => {
            if why == Unread::Damaged {
                keep_damaged_aside(file)?;
            }
            return Ok((ours.clone(), true));
        }
    };
    let (merged, retained_rows) = if theirs == *held {
        (ours.clone(), true)
    } else {
        let merged = merge_palette_lists(held, ours, &theirs, preference);
        // A default changed by another owner need not retire rows. An independent raw row change,
        // or a different merge result, cannot prove occurrence continuity, even with equal
        // displayed names/swatches (native notes and study provenance are not shown on mobile).
        let retained = theirs.0 == held.0 && merged.0 == ours.0;
        (merged, retained)
    };
    if merged.0.is_empty() {
        return Err(io::Error::other("concurrent palette deletions leave no palette")); // i18n: literal — private I/O diagnosis.
    }
    Ok((merged, retained_rows))
}

/// Source tags travel with each occurrence through the existing multiset merge. Equality still
/// compares only the palette data, retaining its established list policy. No persistent palette
/// identifiers are inferred from matching names or colours.
#[derive(Clone, Copy, PartialEq, Eq)]
enum MergeOrigin {
    Baseline,
    Local(usize),
    File(usize),
}

#[derive(Clone, Copy)]
struct MergeRow<'a> {
    palette: &'a Palette,
    origin: MergeOrigin,
}

impl PartialEq for MergeRow<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.palette == other.palette
    }
}

/// Also used when a temporarily unreadable store becomes available while an explicit study
/// export or user selection is pending, without forgetting the retained artist edits.
fn merge_palette_lists(
    held: &(Vec<Palette>, usize),
    ours: &(Vec<Palette>, usize),
    theirs: &(Vec<Palette>, usize),
    preference: DefaultPreference,
) -> (Vec<Palette>, usize) {
    if theirs == held {
        return ours.clone();
    }
    if preference == DefaultPreference::Front
        && ours.1 == 0
        && let Some((created, tail)) = ours.0.split_first()
    {
        // Merge unrelated changes before putting the exact pending front row back in front.
        // Even an identical independently imported palette must not replace this selected row.
        let (mut merged, _) = merge_palette_lists(held, &(tail.to_vec(), 0), theirs, DefaultPreference::Inferred);
        merged.insert(0, created.clone());
        return (merged, 0);
    }
    let baseline = held.0.iter().map(|palette| MergeRow { palette, origin: MergeOrigin::Baseline }).collect::<Vec<_>>();
    let local = ours
        .0
        .iter()
        .enumerate()
        .map(|(i, palette)| MergeRow { palette, origin: MergeOrigin::Local(i) })
        .collect::<Vec<_>>();
    let external = theirs
        .0
        .iter()
        .enumerate()
        .map(|(i, palette)| MergeRow { palette, origin: MergeOrigin::File(i) })
        .collect::<Vec<_>>();
    let mut all = merged_lists(&baseline, &local, &external);
    // Concurrent exact generated exports of a previously absent page
    // need one record, even across locales. Do not collapse old rows,
    // explicit duplicates, renamed/annotated variations or different RGBs.
    let coalesced = |p: &Palette| {
        p.munsell_study.as_ref().is_some_and(|s| s.generated_title)
            && !held.0.iter().any(|old| {
                old.munsell_study.as_ref().zip(p.munsell_study.as_ref()).is_some_and(|(a, b)| a.identity == b.identity)
            })
            && theirs.0.contains(p)
    };
    for page in ours.0.iter().filter(|p| coalesced(p)) {
        let mut kept = false;
        all.retain(|row| {
            if row.palette != page {
                return true;
            }
            let first = !kept;
            kept = true;
            first
        });
    }
    let default_of = |(list, at): &(Vec<Palette>, usize)| list.get(*at).cloned();
    let place = |of: Option<Palette>| of.and_then(|of| all.iter().position(|row| *row.palette == of));
    let exact_local = all
        .iter()
        .position(|row| row.origin == MergeOrigin::Local(ours.1))
        .or_else(|| ours.0.get(ours.1).filter(|p| coalesced(p)).and_then(|p| place(Some((*p).clone()))));
    let file_default =
        all.iter().position(|row| row.origin == MergeOrigin::File(theirs.1)).or_else(|| place(default_of(theirs)));
    // An explicit selection wins even at the same index/value as the earlier default.
    // If that actual local occurrence was removed by the merge, do not guess another duplicate.
    let default = if preference == DefaultPreference::Chosen {
        exact_local.or(file_default)
    } else {
        // Retain the established ordinary inferred-choice precedence.
        let chosen_here = ours.1 != held.1 && default_of(ours) != default_of(held);
        let theirs = if chosen_here { None } else { file_default };
        theirs.or(exact_local).or_else(|| place(default_of(ours)))
    }
    .unwrap_or(0);
    (all.into_iter().map(|row| (*row.palette).clone()).collect(), default)
}

/// Only move damaged bytes while holding this store's writer lock. If the
/// original has not been preserved, absolutely do not replace it.
fn keep_damaged_aside(file: &Path) -> io::Result<()> {
    if storage::holds_something(file) && storage::set_unreadable_aside(file).is_none() {
        return Err(io::Error::other("damaged palette store could not be preserved")); // i18n: literal — private I/O diagnosis; UI uses the save receipt.
    }
    Ok(())
}

fn palette_lock_path(file: &Path) -> PathBuf {
    let mut path = file.as_os_str().to_os_string();
    path.push(".lock");
    path.into()
}

/// All current independent owners use a persistent sibling lock, not the
/// replaced JSON inode. Never delete this coordination file after unlocking:
/// a new inode would permit two simultaneous owners. Refuse immediately
/// when busy; the in-memory edit remains pending for an explicit retry.
fn palette_writer_lock(file: &Path) -> io::Result<std::fs::File> {
    if let Some(dir) = file.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).map_err(storage::noted)?;
    }
    let path = palette_lock_path(file);
    #[cfg(unix)]
    let lock = {
        use rustix::fs::{Mode, OFlags, open};
        std::fs::File::from(
            open(
                &path,
                OFlags::RDWR | OFlags::CREATE | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
                Mode::RUSR | Mode::WUSR,
            )
            .map_err(|e| storage::noted(e.into()))?,
        )
    };
    #[cfg(windows)]
    let lock = {
        use std::os::windows::fs::OpenOptionsExt as _;
        std::fs::File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .share_mode(3)
            .custom_flags(0x0020_0000)
            .open(&path)
            .map_err(storage::noted)?
    };
    #[cfg(any(unix, windows))]
    {
        let meta = lock.metadata()?;
        if !meta.is_file() || meta.len() != 0 {
            return Err(io::Error::other("palette store lock is not an empty regular file")); // i18n: literal — private I/O diagnosis; UI uses the save receipt.
        }
        lock.try_lock().map_err(|_| io::Error::other("palette store writer busy or lock unavailable"))?; // i18n: literal — private I/O diagnosis; UI uses the save receipt.
        let named = std::fs::symlink_metadata(&path)?;
        if !named.is_file() || named.len() != 0 {
            return Err(io::Error::other("palette store lock changed"));
        } // i18n: literal — private I/O diagnosis; UI uses the save receipt.
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt as _;
            if (meta.dev(), meta.ino()) != (named.dev(), named.ino()) {
                return Err(io::Error::other("palette store lock changed")); // i18n: literal — private I/O diagnosis; UI uses the save receipt.
            }
        }
        #[cfg(windows)]
        if same_file::Handle::from_file(lock.try_clone()?)? != same_file::Handle::from_path(&path)? {
            return Err(io::Error::other("palette store lock changed")); // i18n: literal — private I/O diagnosis; UI uses the save receipt.
        }
        Ok(lock)
    }
    #[cfg(not(any(unix, windows)))]
    Err(io::Error::new(io::ErrorKind::Unsupported, "palette store locking unavailable")) // i18n: literal — private I/O diagnosis; UI uses the save receipt.
}

/// Rust-only native edit ticket, holding the exact old palette, not a
/// foreign palette index/name alias. UniFFI PaletteInfo is unchanged.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaletteNoteDraft {
    index: u32,
    old: Palette,
    shown_name: String,
}
impl PaletteNoteDraft {
    pub fn name(&self) -> &str {
        &self.shown_name
    }
    pub fn note(&self) -> &str {
        self.old.note.as_deref().unwrap_or("")
    }
}

/// Persistence of a native palette transaction, distinct from in-memory
/// page admission. A no-op retry can still write previously pending edits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaletteSaveStatus {
    Unchanged,
    Saved,
    Pending,
}

/// Outcome of a Munsell study export to ordinary sRGB palettes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MunsellPaletteReceipt {
    /// True if at least one new palette was appended to this owner.
    /// Check persistence before claiming the changes were kept on disk.
    pub added: bool,
    pub persistence: PaletteSaveStatus,
    /// Total displayable swatches in the complete requested study.
    pub swatches: usize,
    /// Occupied slots on newly appended pages in this owner, not slots
    /// already present in an exact surviving page. Zero on a no-op retry.
    /// Persistence remains separate.
    pub swatches_added: usize,
    pub excluded_out_of_gamut: usize,
    /// Number of new palette pages; a forty-hue study can require two.
    pub palettes_added: usize,
}
impl MunsellPaletteReceipt {
    /// Shared exceptional UI result. Existing per-study success and duplicate
    /// texts remain distinct when this returns None.
    pub fn persistence_notice(&self) -> Option<&'static str> {
        match self.persistence {
            PaletteSaveStatus::Pending => Some(tr("Palette changes are in memory, not saved. Try Save again.")),
            PaletteSaveStatus::Saved if !self.added => Some(tr("Pending palette changes saved.")),
            _ => None,
        }
    }
}

#[derive(Default)]
struct PaletteWriteState {
    notice: Option<String>,
    failing: bool,
    pending: bool,
    /// Do not drop an explicitly staged study and its subsequent artist
    /// edits when a previously inaccessible native store becomes readable.
    study_pending: bool,
    /// The latest explicit default choice is retained until its exact merged write succeeds.
    preference: DefaultPreference,
}

/// One exact decoded palette, belonging to the preparing store until it is
/// committed once or dropped. Preparation does not change the palette list.
#[derive(uniffi::Object)]
pub struct PreparedPalette {
    owner: Arc<()>,
    palette: Mutex<Option<Palette>>,
}

/// The palettes and which one is the default.
#[derive(uniffi::Object)]
pub struct Palettes {
    file: Option<PathBuf>,
    preparation_owner: Arc<()>,
    kept: Mutex<(Vec<Palette>, usize)>,
    /// Incremented while holding kept: local row mutation and external row adoption are separate
    /// changes. Thus a default-only choice preserves exact rows, and one known insertion can
    /// preserve its preceding rows only when no independent row change was also adopted.
    rows_epoch: AtomicU64,
    /// What was kept as the file was last read or written: another run of the app (two windows on a
    /// computer) may have changed it since ([`merged_lists`]).
    held: Mutex<(Vec<Palette>, usize)>,
    /// Why writing them out failed, not yet asked for, and whether it is failing (told once
    /// until a write works again).
    failure: Mutex<PaletteWriteState>,
    /// The file is there but couldn't be read as it was opened (nor set aside): the palettes here only
    /// stand in for the ones in it, and are never written over them.
    unread: AtomicBool,
    /// The person's couldn't be read as they were opened, and the starters are in their place: not told
    /// yet ([`Self::take_unread`]).
    replaced: AtomicBool,
}

#[uniffi::export]
impl Palettes {
    /// The palettes kept at `path` (or, when there are none there yet, the ones a new install
    /// starts with).
    #[uniffi::constructor]
    pub fn open(path: String) -> Arc<Palettes> {
        let file = PathBuf::from(path);
        let mut read = storage::read_soon(|| read_file(&file));
        if read.as_ref().is_err_and(|why| *why == Unread::Damaged)
            && let Ok(_lock) = palette_writer_lock(&file)
        {
            // Another owner may have repaired it between the initial read
            // and acquiring the lock. Recheck before setting anything aside.
            read = storage::read_soon(|| read_file(&file));
            if read.as_ref().is_err_and(|why| *why == Unread::Damaged) {
                let _ = keep_damaged_aside(&file);
            }
        }
        let damaged = read.as_ref().is_err_and(|why| *why == Unread::Damaged);
        // one that can't be read just now may be whole: it stays, and nothing is written over it
        let unread = AtomicBool::new(read.is_err() && storage::holds_something(&file));
        let kept = read.unwrap_or_else(|_| (palette::starters(), 0));
        Arc::new(Palettes {
            file: Some(file),
            preparation_owner: Arc::new(()),
            held: Mutex::new(kept.clone()),
            kept: Mutex::new(kept),
            rows_epoch: AtomicU64::new(0),
            failure: Mutex::default(),
            unread,
            replaced: damaged.into(),
        })
    }

    /// Why writing the palettes out failed, once until a write works and another fails (for the
    /// app to tell); none if it hasn't.
    pub fn take_failure(&self) -> Option<String> {
        self.failure.lock().unwrap_or_else(|e| e.into_inner()).notice.take()
    }

    /// What to tell, once, of palettes that couldn't be read as they were opened: the ones the app comes
    /// with are in their place (theirs set aside beside them). None if they were read.
    pub fn take_unread(&self) -> Option<String> {
        self.replaced
            .swap(false, Relaxed)
            .then(|| tr("The palettes couldn't be read, so the ones Menrva comes with are in their place.").to_owned())
    }

    pub fn list(&self) -> Vec<PaletteInfo> {
        self.read_again();
        let kept = self.kept();
        crate::i18n::with_messages(|messages| kept.0.iter().map(|p| palette_info(p, messages)).collect())
    }

    /// The mobile row objects and their default come from the same native lock and row epoch.
    /// Existing list/default methods remain available to the other hosts.
    pub fn mobile_palette_snapshot(&self) -> MobilePaletteSnapshot {
        self.read_again();
        let kept = self.kept();
        let rows = crate::i18n::with_messages(|messages| kept.0.iter().map(|p| palette_info(p, messages)).collect());
        MobilePaletteSnapshot { rows, active: kept.1 as u32, rows_epoch: self.rows_epoch.load(Relaxed) }
    }

    /// The palette shown under the colour pickers.
    pub fn default_palette(&self) -> u32 {
        self.kept().1 as u32
    }

    /// A new empty palette at the end.
    pub fn add(&self) {
        self.change(|p, _| p.push(Palette::empty(tr("Untitled Palette"))));
    }

    /// Mini's new named empty palette, inserted and selected in one transaction.
    pub fn add_named_first(&self, name: String) -> bool {
        let name = name.trim();
        if name.is_empty() {
            return false;
        }
        self.insert_first(Palette::empty(name));
        true
    }

    /// Our example palettes back, those missing added at the end.
    pub fn restore_examples(&self) {
        self.change(|p, _| {
            let missing: Vec<Palette> =
                palette::starters().into_iter().filter(|s| p.iter().all(|q| q.name != s.name)).collect();
            p.extend(missing);
        });
    }

    pub fn rename(&self, index: u32, name: String) {
        let name = name.trim().to_owned();
        if name.is_empty() {
            return;
        }
        self.change_if(|p, _| {
            let Some(q) = p.get_mut(index as usize) else {
                return false;
            };
            if crate::i18n::with_messages(|messages| shown_palette_name(q, messages)) == name {
                return false;
            }
            q.name = name;
            if let Some(study) = q.munsell_study.as_mut() {
                study.generated_title = false;
            }
            true
        });
    }

    /// A copy right after it.
    pub fn duplicate(&self, index: u32) {
        self.change_if(|p, default| {
            let i = index as usize;
            let Some(q) = p.get(i).cloned() else {
                return false;
            };
            let shown = crate::i18n::with_messages(|messages| shown_palette_name(&q, messages));
            p.insert(i + 1, Palette { name: trf("{name} copy", &[("name", &shown)]), munsell_study: None, ..q });
            if *default > i {
                *default += 1;
            }
            true
        });
    }

    /// Deletes it (never the last one); the default moves with the list.
    pub fn delete(&self, index: u32) {
        let i = index as usize;
        let _ = self.change_if_with_mode(
            |p, default| {
                if p.len() <= 1 || i >= p.len() {
                    return true;
                }
                p.remove(i);
                *default = match (*default).cmp(&i) {
                    std::cmp::Ordering::Equal => 0,
                    std::cmp::Ordering::Greater => *default - 1,
                    std::cmp::Ordering::Less => *default,
                };
                true
            },
            false,
            DefaultChange::Delete(i),
            write_palette_file,
        );
    }

    /// Moves palette `from` to place `to`, the ones between closing up; the default stays the
    /// same palette wherever it ends up. Places past the end do nothing.
    pub fn move_palette(&self, from: u32, to: u32) {
        let (from, to) = (from as usize, to as usize);
        self.change_if(|p, default| {
            if from == to || from >= p.len() || to >= p.len() {
                return false;
            }
            let q = p.remove(from);
            p.insert(to, q);
            let d = *default;
            *default = if d == from {
                to
            } else if from < d && d <= to {
                d - 1
            } else if to <= d && d < from {
                d + 1
            } else {
                d
            };
            true
        });
    }

    pub fn choose_default(&self, index: u32) {
        let i = index as usize;
        let _ = self.change_if_with_mode(
            |p, default| {
                if i < p.len() {
                    *default = i;
                }
                true
            },
            false,
            DefaultChange::Choose(i),
            write_palette_file,
        );
    }

    /// Puts `rgb` in a palette's `slot`, or empties it when none.
    pub fn set_swatch(&self, index: u32, slot: u32, rgb: Option<u32>) {
        self.change(|p, _| {
            if let Some(c) = p.get_mut(index as usize).and_then(|q| q.colors.get_mut(slot as usize)) {
                *c = rgb.map(|v| v & 0xFF_FFFF);
            }
        });
    }

    /// A palette file (ours, or another program's colour swatch or swatch exchange file) added at
    /// the end; false if it isn't one.
    pub fn import_file(&self, bytes: Vec<u8>, file_name: Option<String>) -> bool {
        match imported_palette(&bytes, file_name.as_deref()) {
            Some(p) => {
                self.change(|list, _| list.push(p));
                true
            }
            None => false,
        }
    }

    /// Decode a palette off the UI thread without mutating any row or choosing a default.
    pub fn prepare_palette_file(&self, bytes: Vec<u8>, file_name: Option<String>) -> Option<Arc<PreparedPalette>> {
        Some(self.prepare(imported_palette(&bytes, file_name.as_deref())?))
    }

    /// Extract a picture's colours using the existing palette rule, without mutating the store.
    pub fn prepare_palette_argb(&self, argb: Vec<u8>) -> Option<Arc<PreparedPalette>> {
        Some(self.prepare(picture_palette(argb.as_chunks::<4>().0.iter().map(|p| u32::from_be_bytes(*p)))?))
    }

    /// Commit the actual prepared row at the front and choose it, without a later index lookup.
    /// False for a token from another owner, or one already consumed, with neither list changed.
    pub fn commit_prepared_first(&self, prepared: Arc<PreparedPalette>) -> bool {
        let Some(palette) = self.take_prepared(&prepared) else { return false };
        self.insert_first(palette);
        true
    }

    /// Commit the same one-shot prepared row at the end, keeping the current default.
    /// Full and Mini can prepare concurrently without either mutating the shared store on a worker.
    pub fn commit_prepared_append(&self, prepared: Arc<PreparedPalette>) -> bool {
        let Some(palette) = self.take_prepared(&prepared) else { return false };
        self.change(|list, _| list.push(palette));
        true
    }

    /// Palette `index` as a swatches file, to share.
    pub fn swatches_file(&self, index: u32) -> Option<Vec<u8>> {
        let kept = self.kept();
        let p = kept.0.get(index as usize)?;
        if p.munsell_study.as_ref().is_some_and(|s| s.generated_title) {
            let mut shown = p.clone();
            shown.name = crate::i18n::with_messages(|messages| shown_palette_name(p, messages));
            Some(palette::write_swatches(&shown, &crate::layers::srgb_profile()))
        } else {
            Some(palette::write_swatches(p, &crate::layers::srgb_profile()))
        }
    }

    /// A palette of a picture's colours (`pixels` 0xAARRGGBB, straight, sRGB), by hue, added at
    /// the end (see [`palette::main_colours`]: a picture of few colours gives exactly its own);
    /// false if it has none (all see-through).
    pub fn add_from_pixels(&self, pixels: Vec<u32>) -> bool {
        self.add_picture_colours(pixels.into_iter())
    }

    /// [`Self::add_from_pixels`] with the pixels as bytes, four a pixel (alpha, red, green, blue):
    /// a whole picture crosses from the app at once, not a number at a time.
    pub fn add_from_argb(&self, argb: Vec<u8>) -> bool {
        self.add_picture_colours(argb.as_chunks::<4>().0.iter().map(|p| u32::from_be_bytes(*p)))
    }
}

impl Palettes {
    /// Export the exact discrete study to the existing native palette owner.
    /// All in-gamut display RGBs are retained in canonical study order, with
    /// no implicit clipping, interpolation, deduplication or truncation.
    /// A long study is split into 30-slot palette pages in one transaction.
    pub fn add_munsell_study(&self, anchor: usize, kind: crate::munsell::Reference) -> Option<MunsellPaletteReceipt> {
        use crate::munsell::{Reference, chips, reference_indices};
        let source = chips().get(anchor)?;
        let mut references = reference_indices(anchor, kind);
        if references.is_empty() {
            return None;
        }
        if !references.contains(&anchor) {
            references.insert(0, anchor);
        }
        let anchor = study_sample(source);
        let source = match kind {
            Reference::Chroma => MunsellStudySource::Chroma { hue: anchor.hue?, value_tenths: anchor.value_tenths },
            Reference::Value => MunsellStudySource::Value { hue: anchor.hue, chroma: anchor.chroma },
            Reference::Hue => MunsellStudySource::Hue { value_tenths: anchor.value_tenths, chroma: anchor.chroma },
            Reference::AdjacentHueLower => MunsellStudySource::PreviousHue { anchor },
            Reference::AdjacentHueHigher => MunsellStudySource::NextHue { anchor },
            Reference::OppositeHue => MunsellStudySource::OppositeHue { anchor },
            Reference::NeutralAtValue => MunsellStudySource::NeutralAtValue { anchor },
        };
        let samples = references.into_iter().map(|i| chips().get(i).map(study_sample)).collect::<Option<Vec<_>>>()?;
        self.add_munsell_pages(source, samples, None)
    }

    /// Append one complete ordered, displayable trajectory; preserve repeated
    /// steps and exact source notation in the native-local note.
    pub fn add_munsell_path(&self, spec: crate::munsell::path::Spec) -> Option<MunsellPaletteReceipt> {
        use crate::munsell::{
            chips,
            path::{Kind, compose, receipt_controls, study_receipt},
        };
        let refs = compose(spec)?;
        if refs.len() > palette::SLOTS {
            return None;
        }
        let atlas = chips();
        let samples = refs
            .iter()
            .map(|s| atlas.get(s.selected).filter(|chip| chip.in_gamut).map(study_sample))
            .collect::<Option<Vec<_>>>()?;
        let note = study_receipt(spec, &refs);
        if !palette::valid_note(&note) {
            return None;
        }
        let path = match spec.kind {
            Kind::Flat => MunsellStudyPath::Flat,
            Kind::Cylindrical => MunsellStudyPath::Cylindrical,
            Kind::Conical => MunsellStudyPath::Conical,
            Kind::Circuit => MunsellStudyPath::Circuit,
        };
        let (value, chroma) = receipt_controls(spec);
        let source = MunsellStudySource::Path {
            path,
            anchor: study_sample(atlas.get(spec.anchor)?),
            steps: spec.steps,
            hue_travel: spec.hue_travel,
            value,
            chroma,
            displayable: spec.displayable,
        };
        self.add_munsell_pages(source, samples, Some(note))
    }

    /// Save an explicitly pinned, ordered set of exact displayable source
    /// references under the currently accepted artist key. The native
    /// Palette owner retains the constraints and notation in its note.
    pub fn add_munsell_key_selection(
        &self,
        key: crate::munsell::range::Key,
        ids: &[usize],
    ) -> Option<MunsellPaletteReceipt> {
        use crate::munsell::{chips, range::selection_receipt};
        let note = selection_receipt(key, ids)?;
        if !palette::valid_note(&note) {
            return None;
        }
        let samples = ids.iter().map(|&id| chips().get(id).map(study_sample)).collect::<Option<Vec<_>>>()?;
        if samples.len() > palette::SLOTS {
            return None;
        }
        let source = MunsellStudySource::WorkingKey {
            min_value: key.min_value,
            max_value: key.max_value,
            min_chroma: key.min_chroma,
            max_chroma: key.max_chroma,
            hue_center: key.hue_center,
            hue_radius: key.hue_radius,
            include_neutral: key.include_neutral,
        };
        self.add_munsell_pages(source, samples, Some(note))
    }

    /// Construct the precise original page colours from genuine ordered
    /// source samples. Native provenance is optional on old/imported rows;
    /// their titles and swatches are never guessed to be this export.
    fn add_munsell_pages(
        &self,
        source: MunsellStudySource,
        samples: Vec<MunsellStudySample>,
        note: Option<String>,
    ) -> Option<MunsellPaletteReceipt> {
        let colors = samples.iter().filter(|s| s.in_gamut).map(|s| s.rgb).collect::<Vec<_>>();
        if colors.is_empty() {
            return None;
        }
        let count = u8::try_from(colors.len().div_ceil(palette::SLOTS)).ok()?;
        let mut candidates = Vec::with_capacity(usize::from(count));
        for (index, chunk) in colors.chunks(palette::SLOTS).enumerate() {
            let identity = MunsellStudyIdentity {
                version: MunsellStudyIdentity::VERSION,
                source: source.clone(),
                samples: samples.clone(),
                page: (index + 1) as u8,
                pages: count,
            };
            if !identity.valid() {
                return None;
            }
            // English source title remains a readable fallback for older
            // native readers; current UI projects the active catalog.
            let mut p = Palette::new(study_title(&identity, &PaletteMessages::new()), chunk.iter().copied().map(Some));
            p.note = note.clone();
            p.munsell_study = Some(MunsellStudy { identity, generated_title: true });
            candidates.push(p);
        }
        let mut added = 0;
        let mut swatches_added = 0;
        let persistence = self.change_study_if(|list, _| {
            for p in candidates {
                if !list.iter().any(|q| same_study_page(q, &p)) {
                    swatches_added += p.colors.iter().flatten().count();
                    list.push(p);
                    added += 1;
                }
            }
            added != 0
        });
        Some(MunsellPaletteReceipt {
            added: added != 0,
            persistence,
            swatches: colors.len(),
            swatches_added,
            excluded_out_of_gamut: samples.len() - colors.len(),
            palettes_added: added,
        })
    }

    pub(crate) fn add_scientific_region_palette(
        &self,
        entries: &[crate::scientific_analysis::RegionSwatch],
        note: &str,
        atlas: bool,
        alpha: crate::scientific_analysis::AlphaPolicy,
    ) -> Option<MunsellPaletteReceipt> {
        use crate::scientific_analysis::AlphaPolicy;
        let (title, header) = match alpha {
            AlphaPolicy::ExcludeTransparent => {
                // Preserve the earlier exact uncomposited recipe and
                // dedup identity. Its underlying note already records
                // the actual alpha policy and source route.
                if atlas {
                    ("Scientific region · Munsell".to_owned(), "Atlas display matches".to_owned())
                } else {
                    ("Scientific region · source RGB".to_owned(), "Interpreted source RGB".to_owned())
                }
            }
            AlphaPolicy::CompositeOnNeutral(v) => {
                let backing = format!("#{v:02X}{v:02X}{v:02X}");
                if atlas {
                    (
                        format!("Scientific region · Munsell composite · {backing}"),
                        format!(
                            "Atlas display matches of linear-light composited sRGB over opaque neutral sRGB backing {backing}; full effective coverage."
                        ),
                    )
                } else {
                    (
                        format!("Scientific region · composited RGB · {backing}"),
                        format!(
                            "Linear-light composited sRGB over opaque neutral sRGB backing {backing}; full effective coverage, not source RGB."
                        ),
                    )
                }
            }
        };
        let note = format!("{header}\n{note}");
        if entries.is_empty() || entries.len() > 8 || !palette::valid_note(&note) {
            return None;
        }
        let mut colors = Vec::with_capacity(entries.len());
        for e in entries {
            let c = crate::munsell::chips().get(e.nearest)?;
            if !c.in_gamut {
                return None;
            }
            colors.push(Some(if atlas { c.rgb } else { e.rgb }));
        }
        let mut p = Palette::new(title, colors);
        p.note = Some(note);
        let mut added = false;
        let mut swatches_added = 0;
        let persistence = self.change_study_if(|list, _| {
            if list.contains(&p) {
                return false;
            }
            swatches_added = p.colors.iter().flatten().count();
            list.push(p);
            added = true;
            true
        });
        Some(MunsellPaletteReceipt {
            added,
            persistence,
            swatches: entries.len(),
            swatches_added,
            excluded_out_of_gamut: 0,
            palettes_added: usize::from(added),
        })
    }

    /// Notes remain native-local metadata, not interoperable swatches.
    pub const NOTE_CHARS_MAX: usize = palette::NOTE_CHARS_MAX;
    pub fn note_draft(&self, index: u32) -> Option<PaletteNoteDraft> {
        let old = self.kept().0.get(index as usize)?.clone();
        let shown_name = crate::i18n::with_messages(|messages| shown_palette_name(&old, messages));
        Some(PaletteNoteDraft { index, old, shown_name })
    }
    /// Refuse a stale/changed/deleted target or invalid text, no mutation.
    /// A successful unchanged edit performs no redundant disk write.
    /// Persistence failures are still reported by the existing take_failure.
    pub fn commit_note(&self, draft: &PaletteNoteDraft, text: &str) -> bool {
        if !palette::valid_note(text) {
            return false;
        }
        let note = (!text.is_empty()).then(|| text.to_owned());
        let mut accepted = false;
        self.change_if(|list, _| {
            let Some(p) = list.get_mut(draft.index as usize) else {
                return false;
            };
            if *p != draft.old {
                return false;
            }
            accepted = true;
            if p.note == note {
                return false;
            }
            p.note = note;
            true
        });
        accepted
    }

    /// Explicit desktop alternative: actual visible source representatives
    /// in perceptual Oklab. Legacy methods and all mobile call sites are unchanged.
    pub fn add_from_pixels_perceptual(&self, pixels: &[u32]) -> bool {
        let colours = crate::perceptual_palette::extract(pixels, palette::SLOTS);
        if colours.is_empty() {
            return false;
        }
        self.change(|p, _| p.push(Palette::new(tr("Perceptual palette from image"), colours.into_iter().map(Some))));
        true
    }

    fn add_picture_colours(&self, pixels: impl Iterator<Item = u32>) -> bool {
        let Some(palette) = picture_palette(pixels) else { return false };
        self.change(|p, _| p.push(palette));
        true
    }

    fn prepare(&self, palette: Palette) -> Arc<PreparedPalette> {
        Arc::new(PreparedPalette { owner: Arc::clone(&self.preparation_owner), palette: Mutex::new(Some(palette)) })
    }

    fn take_prepared(&self, prepared: &PreparedPalette) -> Option<Palette> {
        if !Arc::ptr_eq(&self.preparation_owner, &prepared.owner) {
            return None;
        }
        prepared.palette.lock().unwrap_or_else(|e| e.into_inner()).take()
    }

    fn insert_first(&self, palette: Palette) {
        let _ = self.change_if_with_mode(
            |list, default| {
                list.insert(0, palette);
                *default = 0;
                true
            },
            false,
            DefaultChange::InsertFirst,
            write_palette_file,
        );
    }
}

fn imported_palette(bytes: &[u8], file_name: Option<&str>) -> Option<Palette> {
    palette::read_swatches(bytes).or_else(|| palette::read_other(bytes, file_name))
}

fn picture_palette(pixels: impl Iterator<Item = u32>) -> Option<Palette> {
    let opaque: Vec<u32> = pixels.filter(|p| *p >> 24 > 128).map(|p| p & 0xFF_FFFF).collect();
    let colours = palette::main_colours(&opaque, palette::SLOTS);
    if colours.is_empty() {
        return None;
    }
    Some(Palette::new(tr("Palette from image"), colours.into_iter().map(Some)))
}

/// A plain name for a colour (0xRRGGBB), as a palette's cards show it: a grey by its lightness, or
/// a hue with "Dark", "Light" or "Grayish" before it.
#[uniffi::export]
pub fn colour_name(rgb: u32) -> String {
    let [r, g, b] = [16, 8, 0].map(|shift| ((rgb >> shift) & 0xFF) as f32 / 255.0);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let lightness = (max + min) / 2.0;
    let saturation = if max > 0.0 { (max - min) / max } else { 0.0 };
    if saturation < 0.05 {
        let grey = if lightness > 0.98 {
            message!("White")
        } else if lightness > 0.75 {
            message!("Light Gray")
        } else if lightness > 0.35 {
            message!("Gray")
        } else if lightness > 0.08 {
            message!("Dark Gray")
        } else {
            message!("Black")
        };
        return tr(grey).to_owned();
    }
    // the hue in degrees, as a colour picker reads it
    let d = max - min;
    let hue = if max == r {
        60.0 * ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        60.0 * ((b - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    };
    // each name up to the hue it ends at
    const NAMES: [(f32, &str); 18] = [
        (8.0, message!("Red")),
        (20.0, message!("Red Orange")),
        (40.0, message!("Orange")),
        (50.0, message!("Yellow Orange")),
        (65.0, message!("Yellow")),
        (80.0, message!("Yellow Green")),
        (150.0, message!("Green")),
        (170.0, message!("Green Cyan")),
        (195.0, message!("Cyan")),
        (220.0, message!("Sky Blue")),
        (250.0, message!("Blue")),
        (275.0, message!("Violet")),
        (290.0, message!("Purple")),
        (320.0, message!("Magenta")),
        (325.0, message!("Magenta Pink")),
        (342.0, message!("Pink")),
        (352.0, message!("Pink Red")),
        (361.0, message!("Red")),
    ];
    let name = tr(NAMES.iter().find(|(end, _)| hue < *end).map_or("Red", |(_, n)| n));
    if saturation < 0.2 {
        trf("Grayish {name}", &[("name", &name)])
    } else if lightness < 0.5 {
        trf("Dark {name}", &[("name", &name)])
    } else if lightness > 0.8 {
        trf("Light {name}", &[("name", &name)])
    } else {
        name.to_owned()
    }
}

impl Palettes {
    /// The current list length, with the same unread recovery as list().
    /// Do not materialize titles or colors merely to size a native panel.
    pub fn palette_count(&self) -> usize {
        self.read_again();
        self.kept().0.len()
    }

    /// The exact displayed name at an existing palette index. Generated study
    /// titles still use the current catalog; artist-authored titles stay literal.
    pub fn palette_name_at(&self, index: u32) -> Option<String> {
        self.read_again();
        let kept = self.kept();
        let p = kept.0.get(index as usize)?;
        Some(crate::i18n::with_messages(|messages| shown_palette_name(p, messages)))
    }

    /// A single immutable record from the same native owner as list().
    /// Preserve the exact stored swatch sequence, without padding, clipping,
    /// or materializing other palettes. No change to the foreign list API.
    pub fn palette_info_at(&self, index: u32) -> Option<PaletteInfo> {
        self.read_again();
        let kept = self.kept();
        let p = kept.0.get(index as usize)?;
        Some(crate::i18n::with_messages(|messages| palette_info(p, messages)))
    }

    /// An immutable ordered swatch-only snapshot for the compact desktop
    /// picker. It never uses palette titles or any generated study metadata.
    /// Keep the same unread-store recovery as list(), and copy the exact
    /// 30 displayed slots under one owner rather than one Vec/name per palette.
    pub fn compact_swatches(&self) -> Vec<[Option<u32>; palette::SLOTS]> {
        self.read_again();
        self.kept().0.iter().map(|p| std::array::from_fn(|i| p.colors.get(i).copied().flatten())).collect()
    }

    /// Palettes kept nowhere (tests).
    #[cfg(test)]
    pub(crate) fn in_memory() -> Arc<Palettes> {
        Arc::new(Palettes {
            file: None,
            preparation_owner: Arc::new(()),
            kept: Mutex::new((palette::starters(), 0)),
            rows_epoch: AtomicU64::new(0),
            held: Mutex::default(),
            failure: Mutex::default(),
            unread: AtomicBool::new(false),
            replaced: AtomicBool::new(false),
        })
    }

    /// The person's palettes in place of the stand-ins once the file can
    /// be read. Ordinary stand-in edits retain the existing recovery
    /// policy; an explicit pending study or default choice retains its merge intent.
    fn read_again(&self) {
        let Some(file) = self.file.as_deref().filter(|_| self.unread.load(Relaxed)) else { return };
        let mut held = self.held.lock().unwrap_or_else(|e| e.into_inner());
        let mut kept = self.kept();
        if !self.unread.load(Relaxed) {
            return;
        }
        let mut read = read_file(file);
        if read.as_ref().is_err_and(|why| *why == Unread::Damaged) {
            let Ok(_lock) = palette_writer_lock(file) else { return };
            read = read_file(file);
            if read.as_ref().is_err_and(|why| *why == Unread::Damaged) {
                if keep_damaged_aside(file).is_err() {
                    return;
                }
                self.replaced.store(true, Relaxed);
                read = Err(Unread::Gone);
            }
        }
        match read {
            Ok(read) => {
                let mut state = self.failure.lock().unwrap_or_else(|e| e.into_inner());
                if state.study_pending || state.pending && state.preference != DefaultPreference::Inferred {
                    let merged = merge_palette_lists(&held, &kept, &read, state.preference);
                    if merged.0.is_empty() {
                        return;
                    }
                    *kept = merged;
                    if *kept == read {
                        *state = PaletteWriteState::default();
                    }
                } else {
                    *kept = read.clone();
                    *state = PaletteWriteState::default();
                }
                // Recovery has replaced or merged the provisional rows. Matching displayed
                // colours/names do not identify which native row was recovered.
                self.rows_epoch.fetch_add(1, Relaxed);
                *held = read;
            }
            Err(Unread::Gone) => {}
            Err(_) => return,
        }
        self.unread.store(false, Relaxed);
    }

    fn kept(&self) -> std::sync::MutexGuard<'_, (Vec<Palette>, usize)> {
        self.kept.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Changes the palettes and writes them out at once.
    fn change(&self, f: impl FnOnce(&mut Vec<Palette>, &mut usize)) {
        self.change_if(|list, default| {
            f(list, default);
            true
        });
    }

    /// An ordinary unchanged owner performs no redundant write.
    fn change_if(&self, f: impl FnOnce(&mut Vec<Palette>, &mut usize) -> bool) {
        let _ = self.change_if_with(f, write_palette_file);
    }

    /// Explicit Study Save is also the retry affordance; exact already
    /// staged pages must not suppress an outstanding write.
    fn change_study_if(&self, f: impl FnOnce(&mut Vec<Palette>, &mut usize) -> bool) -> PaletteSaveStatus {
        self.read_again();
        self.change_if_with_mode(f, true, DefaultChange::Retain, write_palette_file)
    }

    fn change_if_with(
        &self,
        f: impl FnOnce(&mut Vec<Palette>, &mut usize) -> bool,
        write: impl FnOnce(&Path, String) -> io::Result<()>,
    ) -> PaletteSaveStatus {
        self.change_if_with_mode(f, false, DefaultChange::Retain, write)
    }

    // The same-owner mutation/publication order plus an independent store
    // writer lock spanning read/merge/sync/rename. Read/recovery uses the
    // same held -> kept order, with no blocking file-lock acquisition.
    fn change_if_with_mode(
        &self,
        f: impl FnOnce(&mut Vec<Palette>, &mut usize) -> bool,
        retry: bool,
        selection: DefaultChange,
        write: impl FnOnce(&Path, String) -> io::Result<()>,
    ) -> PaletteSaveStatus {
        let mut held = self.held.lock().unwrap_or_else(|e| e.into_inner());
        let mut kept = self.kept();
        let (list, default) = &mut *kept;
        let (old_count, old_default) = (list.len(), *default);
        let changed = f(list, default);
        let (pending, mut preference) = {
            let state = self.failure.lock().unwrap_or_else(|e| e.into_inner());
            (state.pending, state.preference)
        };
        if !changed && !(retry && pending) {
            return PaletteSaveStatus::Unchanged;
        }
        // Only Choose is exclusively a default-index mutation. Any other admitted row edit
        // retires the prior list, even an equal-looking reorder of duplicate occurrences.
        if changed && !matches!(selection, DefaultChange::Choose(_)) {
            self.rows_epoch.fetch_add(1, Relaxed);
        }
        *default = (*default).min(list.len().saturating_sub(1));
        preference = match selection {
            DefaultChange::InsertFirst => DefaultPreference::Front,
            DefaultChange::Choose(i) if i < old_count && !(i == 0 && preference == DefaultPreference::Front) => {
                DefaultPreference::Chosen
            }
            // A deleted target no longer has a selection intent. The ordinary fallback applies.
            DefaultChange::Delete(i) if old_count > 1 && i == old_default && i < old_count => {
                DefaultPreference::Inferred
            }
            _ => preference,
        };
        // Moving the selected pending front palette is an ordinary reorder, not a request to put it back at zero.
        if preference == DefaultPreference::Front && *default != 0 {
            preference = DefaultPreference::Chosen;
        }
        let Some(file) = &self.file else {
            return PaletteSaveStatus::Saved;
        };
        let ours = kept.clone();
        let written = (|| {
            let _lock = palette_writer_lock(file)?;
            if self.unread.load(Relaxed) && storage::holds_something(file) {
                return Err(io::ErrorKind::PermissionDenied.into());
            }
            let (merged, retained_rows) = with_other_runs(file, &held, &ours, preference)?;
            write(file, palette::write_store(&merged.0, merged.1))?;
            Ok::<_, io::Error>((merged, retained_rows))
        })();
        let mut state = self.failure.lock().unwrap_or_else(|e| e.into_inner());
        match written {
            Ok((merged, retained_rows)) => {
                // An independent raw row change must retire old row handles separately from a
                // local insertion. A failed write below never adopts that external merge.
                if !retained_rows {
                    self.rows_epoch.fetch_add(1, Relaxed);
                }
                // Both the live UI and the next three-way merge start from the exact snapshot
                // whose bytes were just written, including any other owner's changes.
                *held = merged.clone();
                *kept = merged;
                *state = PaletteWriteState::default();
                PaletteSaveStatus::Saved
            }
            Err(e) => {
                log::error!("saving the palettes: {e}");
                state.pending = true;
                state.study_pending |= retry;
                state.preference = preference;
                if !state.failing {
                    state.notice = Some(e.to_string());
                    state.failing = true;
                }
                PaletteSaveStatus::Pending
            }
        }
    }
}

static PALETTE_TEMP_TURN: AtomicU64 = AtomicU64::new(0);

/// The writer lock is held by the caller. Reserve a new file rather than
/// truncating an old/fellow writer's .tmp. Sync this exact open handle;
/// the original JSON stays whole on partial writes or late sync refusal.
fn write_palette_file(file: &Path, text: String) -> io::Result<()> {
    let (tmp, mut writer) = {
        let mut reservation = None;
        for _ in 0..32 {
            let turn = PALETTE_TEMP_TURN.fetch_add(1, Relaxed);
            let mut path = file.as_os_str().to_os_string();
            path.push(format!(".{}.{}.tmp", std::process::id(), turn));
            let path = PathBuf::from(path);
            match storage::create_new(&path) {
                Ok(writer) => {
                    reservation = Some((path, writer));
                    break;
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(e),
            }
        }
        reservation.ok_or_else(|| io::Error::other("palette temporary reservation unavailable"))? // i18n: literal — private I/O diagnosis; UI uses the save receipt.
    };
    let written = writer.write_all(text.as_bytes()).and_then(|()| writer.sync_new(&tmp));
    let owned = writer.owned_path(&tmp);
    drop(writer);
    let owned = match owned {
        Ok(owned) => owned,
        Err(e) => return written.and(Err(e)),
    };
    let result =
        written.and_then(|()| owned.verify()).and_then(|()| std::fs::rename(&tmp, file).map_err(storage::noted));
    if result.is_err() {
        let _ = owned.remove();
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_active_palette_projection_only_materializes_requested_name_and_swatches() {
        let owner = Palettes::in_memory();
        let index = 777u32;
        {
            let mut kept = owner.kept();
            kept.0 = (0..1024)
                .map(|i| Palette::new(format!("Artist {i}"), [Some(i as u32), None, Some(0x010203)]))
                .collect();
            kept.1 = index as usize;
            kept.0[index as usize].colors.truncate(7);
            kept.0[0].colors.extend([None, Some(0xFFEEDD)]);
            kept.0[index as usize].note = Some("Original annotation".into());
        }
        let (rows, total_slots, active_slots) = {
            let kept = owner.kept();
            (kept.0.len(), kept.0.iter().map(|p| p.colors.len()).sum::<usize>(), kept.0[index as usize].colors.len())
        };
        let before = owner.kept().0.clone();
        PALETTE_PROJECTION_WORK.with(|work| work.set([0; 3]));
        // Exact former active panel's count, title and swatch retrieval (three separate native reads).
        let former_count = owner.list().len();
        let former_name = owner.list().into_iter().nth(index as usize).map(|p| p.name);
        let former = owner.list().into_iter().nth(index as usize);
        assert_eq!(PALETTE_PROJECTION_WORK.with(|work| work.get()), [3 * rows, 3 * rows, 3 * total_slots]);

        PALETTE_PROJECTION_WORK.with(|work| work.set([0; 3]));
        assert_eq!(owner.palette_count(), former_count);
        assert_eq!(PALETTE_PROJECTION_WORK.with(|work| work.get()), [0; 3]);
        assert_eq!(owner.palette_name_at(index), former_name);
        assert_eq!(PALETTE_PROJECTION_WORK.with(|work| work.get()), [1, 0, 0]);
        let current = owner.palette_info_at(index);
        assert_eq!(current, former);
        assert_eq!(PALETTE_PROJECTION_WORK.with(|work| work.get()), [2, 1, active_slots]);
        assert_eq!(owner.kept().0, before);
        assert_eq!(owner.default_palette(), index);

        for missing in [1024, u32::MAX] {
            PALETTE_PROJECTION_WORK.with(|work| work.set([0; 3]));
            assert!(owner.palette_name_at(missing).is_none());
            assert!(owner.palette_info_at(missing).is_none());
            assert_eq!(PALETTE_PROJECTION_WORK.with(|work| work.get()), [0; 3]);
        }
        // A real selected row may move and be edited; no retained cache or
        // accidental former-index reuse conceals the new default.
        owner.move_palette(index, 0);
        assert_eq!(owner.default_palette(), 0);
        owner.set_swatch(0, 1, Some(0xABCD12));
        owner.rename(0, "Artist's moved title".into());
        assert_eq!(owner.palette_name_at(0).as_deref(), Some("Artist's moved title"));
        assert_eq!(owner.palette_info_at(0), owner.list().into_iter().next());
        assert_eq!(current.unwrap().colors[1], None);
        assert_eq!(owner.palette_info_at(0).unwrap().colors[1], Some(0xABCD12));

        // Actual generated title projection uses the existing current catalog;
        // allow any installed catalog without mutating process-global locale.
        let generated_at = owner.palette_count() as u32;
        let anchor = crate::munsell::lookup_notation("5R 5/2").unwrap();
        assert!(owner.add_munsell_study(anchor, crate::munsell::Reference::Hue).unwrap().added);
        let generated = owner.kept().0[generated_at as usize].clone();
        let expected_names = crate::i18n::LANGUAGE_CHOICE_TABLE
            .iter()
            .map(|&(tag, _)| shown_palette_name(&generated, &crate::i18n::messages_for(&[tag.into()])))
            .collect::<Vec<_>>();
        assert!(expected_names.contains(&owner.palette_name_at(generated_at).unwrap()));
        let projected = owner.palette_info_at(generated_at).unwrap();
        assert!(expected_names.contains(&projected.name));
        assert_eq!(projected.colors, generated.colors);
        assert_eq!(owner.kept().0[generated_at as usize], generated);
    }

    #[test]
    fn native_active_palette_read_projections_recover_exact_unread_store_without_rewrite() {
        for projection in 0..3 {
            let path = palette_test_path("active-projection-recovery");
            let owner = Palettes::open(path.to_string_lossy().into_owned());
            let rows = vec![
                Palette::new("Recovered A", [Some(0x123456)]),
                Palette::new("Recovered B", [None, Some(0xABCDEF)]),
            ];
            let bytes = palette::write_store(&rows, 1);
            std::fs::write(&path, &bytes).unwrap();
            // The actual read_again owner after a previously unread native store.
            // Keep its provisional default until the first read, as list() did.
            owner.unread.store(true, Relaxed);
            assert_eq!(owner.default_palette(), 0);
            let requested = owner.default_palette();
            match projection {
                0 => assert_eq!(owner.palette_count(), rows.len()),
                1 => assert_eq!(owner.palette_name_at(requested).as_deref(), Some("Recovered A")),
                _ => assert_eq!(owner.palette_info_at(requested).unwrap().colors, rows[0].colors),
            }
            assert!(!owner.unread.load(Relaxed));
            assert_eq!(owner.kept().0, rows);
            assert_eq!(owner.default_palette(), 1);
            assert_eq!(owner.palette_name_at(1).as_deref(), Some("Recovered B"));
            assert_eq!(std::fs::read_to_string(&path).unwrap(), bytes);
            let _ = std::fs::remove_file(path);
        }
    }

    #[test]
    fn native_compact_palette_snapshot_matches_exact_legacy_slots_order_and_owner() {
        let p = Palettes::in_memory();
        let legacy = || {
            p.list()
                .iter()
                .map(|row| std::array::from_fn::<_, { palette::SLOTS }, _>(|i| row.colors.get(i).copied().flatten()))
                .collect::<Vec<_>>()
        };
        assert_eq!(p.compact_swatches(), legacy());
        p.add();
        let at = p.list().len() - 1;
        p.rename(at as u32, "Compact authored fixture".into());
        p.set_swatch(at as u32, 0, Some(0));
        p.set_swatch(at as u32, 29, Some(0x39_8A_C1));
        p.choose_default(at as u32);
        let before = p.list();
        let first = p.compact_swatches();
        assert_eq!(first, legacy());
        assert_eq!(first[at][0], Some(0));
        assert_eq!(first[at][1], None);
        assert_eq!(first[at][29], Some(0x39_8A_C1));
        assert_eq!(p.list(), before);
        assert_eq!(p.default_palette(), at as u32);
        p.move_palette(at as u32, 0);
        p.set_swatch(0, 1, Some(0xff_00_80));
        let second = p.compact_swatches();
        assert_eq!(second, legacy());
        assert_eq!(second[0][1], Some(0xff_00_80));
        assert_eq!(first[at][1], None, "the earlier snapshot stays owned");
        assert_eq!(p.default_palette(), 0);
        // Even an in-memory malformed length is interpreted exactly like
        // the former compact rows (pad missing colors, ignore surplus).
        {
            let mut kept = p.kept();
            kept.0[0].colors.truncate(1);
            kept.0[1].colors.extend([Some(0x77_66_55); 3]);
        }
        assert_eq!(p.compact_swatches(), legacy());
        assert_eq!(p.compact_swatches()[0][29], None);
    }

    #[test]
    fn munsell_study_exports_exact_40_hue_palette_in_two_pages_without_replacing_default() {
        use crate::munsell::{Reference, chips, lookup_notation, reference_indices};
        let p = Palettes::in_memory();
        let before = p.list();
        let anchor = lookup_notation("5R 5/2").unwrap();
        let expected: Vec<u32> = reference_indices(anchor, Reference::Hue)
            .into_iter()
            .map(|id| {
                let c = &chips()[id];
                assert!(c.in_gamut);
                c.rgb
            })
            .collect();
        assert_eq!(expected.len(), 40);
        let r = p.add_munsell_study(anchor, Reference::Hue).unwrap();
        assert_eq!(
            r,
            MunsellPaletteReceipt {
                added: true,
                persistence: PaletteSaveStatus::Saved,
                swatches: 40,
                swatches_added: 40,
                excluded_out_of_gamut: 0,
                palettes_added: 2
            }
        );
        let list = p.list();
        assert_eq!(&list[..before.len()], &before);
        assert_eq!(list.len(), before.len() + 2);
        assert_eq!(p.default_palette(), 0);
        assert_eq!(
            list[before.len()..].iter().flat_map(|q| q.colors.iter().flatten().copied()).collect::<Vec<_>>(),
            expected
        );
        // Same fixed V/C study, changed selected hue, remains one export.
        let again = lookup_notation("5B 5/2").unwrap();
        let r = p.add_munsell_study(again, Reference::Hue).unwrap();
        assert!(!r.added);
        assert_eq!((r.palettes_added, r.swatches_added, r.swatches), (0, 0, 40));
        assert_eq!(p.list(), list);
    }

    #[test]
    fn native_scientific_region_palette_receipt_counts_occupied_slots_not_duplicates() {
        use crate::scientific_analysis::{AlphaPolicy, AnalysisOptions, Encoding, Region, region_swatches};
        let owner = Palettes::in_memory();
        let before = owner.list();
        let mut options = AnalysisOptions::new(Region { x: 0, y: 0, width: 2, height: 1 });
        options.alpha = AlphaPolicy::ExcludeTransparent;
        let entries =
            region_swatches(2, 1, &[64, 128, 192, 255, 32, 64, 96, 255], Encoding::SrgbStraightRgba8, &options, 8)
                .unwrap();
        assert_eq!(entries.len(), 2);
        for atlas in [false, true] {
            let receipt =
                owner.add_scientific_region_palette(&entries, "Exact source region", atlas, options.alpha).unwrap();
            assert_eq!((receipt.palettes_added, receipt.swatches_added, receipt.swatches), (1, 2, 2));
            assert!(receipt.added && receipt.persistence == PaletteSaveStatus::Saved);
            let kept = owner.list();
            assert_eq!(kept.last().unwrap().colors.iter().flatten().count(), 2);
            let repeated =
                owner.add_scientific_region_palette(&entries, "Exact source region", atlas, options.alpha).unwrap();
            assert_eq!((repeated.palettes_added, repeated.swatches_added, repeated.swatches), (0, 0, 2));
            assert!(!repeated.added && repeated.persistence == PaletteSaveStatus::Unchanged);
            assert_eq!(owner.list(), kept);
        }
        assert_eq!(owner.list().len(), before.len() + 2);
        assert_eq!(owner.default_palette(), 0);
    }

    #[test]
    fn munsell_study_excludes_actual_out_of_gamut_and_keeps_real_persistent_order() {
        use crate::munsell::{Reference, chips, lookup_notation, reference_indices};
        let path = std::env::temp_dir().join(format!(
            "procraft-munsell-study-{}-{}.json",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        let p = Palettes::open(path.to_string_lossy().into_owned());
        let anchor = lookup_notation("10RP 1/12").unwrap();
        let ids = reference_indices(anchor, Reference::Chroma);
        let expected = ids
            .iter()
            .filter_map(|&id| {
                let c = &chips()[id];
                c.in_gamut.then_some(c.rgb)
            })
            .collect::<Vec<_>>();
        assert!(!expected.is_empty() && expected.len() < ids.len());
        assert!(p.add_munsell_study(usize::MAX, Reference::Value).is_none());
        let r = p.add_munsell_study(anchor, Reference::Chroma).unwrap();
        assert_eq!(r.excluded_out_of_gamut, ids.len() - expected.len());
        assert_eq!(r.swatches, expected.len());
        assert_eq!(r.swatches_added, expected.len());
        assert!(r.added);
        let kept = p.list();
        assert_eq!(kept.last().unwrap().colors.iter().flatten().copied().collect::<Vec<_>>(), expected);
        assert_eq!(p.default_palette(), 0);
        drop(p);
        let reopen = Palettes::open(path.to_string_lossy().into_owned());
        assert_eq!(reopen.list(), kept);
        assert_eq!(reopen.default_palette(), 0);
        assert!(!reopen.add_munsell_study(anchor, Reference::Chroma).unwrap().added);
        let _ = std::fs::remove_file(path);
    }

    fn palette_test_path(label: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!(
            "procraft-palette-{label}-{}-{}.json",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ))
    }

    fn miniature_swatches(name: &str, rgb: u32) -> Vec<u8> {
        palette::write_swatches(&Palette::new(name, [Some(rgb)]), &crate::layers::srgb_profile())
    }

    #[test]
    fn native_mini_prepared_palette_commits_exact_row_once_and_keeps_intentional_duplicates() {
        let owner = Palettes::in_memory();
        let foreign = Palettes::in_memory();
        let original = owner.list();
        let a = miniature_swatches("A", 0xAABBCC);
        let b = miniature_swatches("B", 0x003355);
        let older = owner.prepare_palette_file(a.clone(), None).unwrap();
        let newer = owner.prepare_palette_file(b, None).unwrap();
        assert_eq!(owner.list(), original);
        assert!(!foreign.commit_prepared_first(Arc::clone(&older)));
        assert_eq!(foreign.list(), original);
        assert!(owner.add_named_first("Manual".into()));
        assert!(owner.commit_prepared_first(newer));
        assert_eq!((owner.list()[0].name.as_str(), owner.default_palette()), ("B", 0));
        // A legacy append from another accepted operation must not be mistaken for the
        // delayed import's own row.
        assert!(owner.import_file(miniature_swatches("Append", 0xAA0000), None));
        assert!(owner.commit_prepared_first(Arc::clone(&older)));
        let after = owner.list();
        assert_eq!(after[0].name, "A");
        assert_eq!(after[0].colors[0], Some(0xAABBCC));
        assert_eq!(after[1].name, "B");
        assert_eq!(after[2].name, "Manual");
        assert_eq!(&after[3..3 + original.len()], &original);
        assert_eq!(after.last().unwrap().name, "Append");
        assert_eq!(owner.default_palette(), 0);
        assert!(!owner.commit_prepared_first(older));
        assert_eq!(owner.list(), after);
        // Another deliberate import of identical data is its own token and its own row.
        assert!(owner.commit_prepared_first(owner.prepare_palette_file(a, None).unwrap()));
        assert_eq!(&owner.list()[..2], &[after[0].clone(), after[0].clone()]);
        assert!(owner.prepare_palette_file(vec![1, 2, 3], None).is_none());
        assert!(owner.prepare_palette_argb(vec![0, 0xAA, 0xBB, 0xCC]).is_none());
        let visible = owner.prepare_palette_argb(vec![255, 0x11, 0x33, 0x55]).unwrap();
        assert!(owner.commit_prepared_first(visible));
        assert_eq!(owner.list()[0].colors[0], Some(0x113355));
        assert_eq!(owner.default_palette(), 0);
    }

    #[test]
    fn native_android_shared_palette_owner_commits_prepared_front_and_append_once() {
        let dir = palette_test_path("android-shared");
        std::fs::create_dir(&dir).unwrap();
        let file = dir.join("palettes.json");
        let owner = Palettes::open(file.to_string_lossy().into_owned());
        let start = owner.list();
        let full = owner.prepare_palette_file(miniature_swatches("Full", 0xA21355), None).unwrap();
        let mini = owner.prepare_palette_file(miniature_swatches("Mini", 0x112233), None).unwrap();
        let other = Palettes::in_memory();
        assert!(!other.commit_prepared_append(Arc::clone(&full)));
        assert_eq!(owner.list(), start);
        assert!(owner.commit_prepared_first(Arc::clone(&mini)));
        assert!(owner.commit_prepared_append(Arc::clone(&full)));
        assert!(!owner.commit_prepared_first(full));
        assert!(!owner.commit_prepared_append(mini));
        // A deliberate repeat is a separate prepared row, not a deduplicated retry.
        let duplicate = owner.prepare_palette_file(miniature_swatches("Full", 0xA21355), None).unwrap();
        assert!(owner.commit_prepared_append(duplicate));
        let kept = owner.list();
        assert_eq!(kept[0].name, "Mini");
        assert_eq!(owner.default_palette(), 0);
        assert_eq!(&kept[1..1 + start.len()], &start);
        assert_eq!(kept.len(), start.len() + 3);
        assert_eq!(kept[kept.len() - 2], kept[kept.len() - 1]);
        assert!(owner.take_failure().is_none());
        drop(owner);
        let reopened = Palettes::open(file.to_string_lossy().into_owned());
        assert_eq!(reopened.list(), kept);
        assert_eq!(reopened.default_palette(), 0);
        drop(reopened);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn native_mini_first_palette_preserves_other_owner_rows_and_default_on_disk() {
        let dir = palette_test_path("mini-prepared-first");
        std::fs::create_dir(&dir).unwrap();
        let file = dir.join("palettes.json");
        let first = Palettes::open(file.to_string_lossy().into_owned());
        let original = first.list();
        first.choose_default(0);
        let identical = miniature_swatches("Same", 0xAA3388);
        let held = first.prepare_palette_file(identical.clone(), None).unwrap();
        let other = Palettes::open(file.to_string_lossy().into_owned());
        assert!(other.import_file(identical, None));
        assert!(other.add_named_first("Foreign front".into()));
        assert!(first.commit_prepared_first(held));
        assert_eq!(first.default_palette(), 0);
        assert!(first.take_failure().is_none());
        let live_merged = first.list();
        assert!(live_merged.iter().any(|p| p.name == "Foreign front"));
        assert_eq!(live_merged.len(), original.len() + 3);
        assert_eq!(Palettes::open(file.to_string_lossy().into_owned()).list(), live_merged);
        drop(first);
        drop(other);
        let reopen = Palettes::open(file.to_string_lossy().into_owned());
        let list = reopen.list();
        assert_eq!(list[0].name, "Same");
        assert_eq!(reopen.default_palette(), 0);
        assert_eq!(list.len(), original.len() + 3);
        assert_eq!(list.iter().filter(|p| p.name == "Same").count(), 2);
        assert_eq!(list.iter().filter(|p| p.name == "Foreign front").count(), 1);
        for old in original {
            assert!(list.contains(&old));
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn native_munsell_palette_locale_identity_legacy_and_artist_title_custody() {
        use crate::munsell::{Reference, chips, lookup_notation, reference_indices};
        // The same real catalog resolver used by configure_app_language;
        // explicit snapshots avoid racing other native tests' process locale.
        let en = crate::i18n::messages_for(&["en".into()]);
        let zh = crate::i18n::messages_for(&["zh-hans".into()]);
        let de = crate::i18n::messages_for(&["de".into()]);
        assert_eq!(zh.get("Hue"), Some(&"色相"));
        assert_eq!(de.get("Hue"), Some(&"Farbton"));
        let path = palette_test_path("munsell-locale");
        let owner = Palettes::open(path.to_string_lossy().into_owned());
        owner.choose_default(1);
        let anchor = lookup_notation("5R 5/2").unwrap();
        let other = lookup_notation("5B 5/2").unwrap();
        let samples = reference_indices(anchor, Reference::Hue)
            .into_iter()
            .map(|i| study_sample(&chips()[i]))
            .collect::<Vec<_>>();
        assert_eq!(samples.len(), 40);
        assert!(samples.iter().all(|s| s.in_gamut));
        // A pre-provenance artist/import row may look exactly like a
        // generated localized title and contain the same colours. Never guess.
        let legacy = "Munsell V5/C2 · 色相 1/2";
        owner.change(|list, _| {
            let mut old = Palette::new(legacy, samples[..30].iter().map(|s| Some(s.rgb)));
            old.note = Some("legacy artist title and note".into());
            list.push(old);
        });
        assert_eq!(
            owner.add_munsell_study(anchor, Reference::Hue).unwrap(),
            MunsellPaletteReceipt {
                added: true,
                persistence: PaletteSaveStatus::Saved,
                swatches: 40,
                swatches_added: 40,
                excluded_out_of_gamut: 0,
                palettes_added: 2
            }
        );
        let before = owner.kept().0.clone();
        assert_eq!(before.len(), 5);
        assert!(before[2].munsell_study.is_none());
        assert_eq!(before[2].name, legacy);
        for (index, page) in [(3u32, 1u8), (4, 2)] {
            let p = &before[index as usize];
            let provenance = p.munsell_study.as_ref().unwrap();
            assert!(provenance.generated_title);
            assert_eq!(provenance.identity.samples, samples);
            assert_eq!((provenance.identity.page, provenance.identity.pages), (page, 2));
            assert_eq!(p.name, format!("Munsell V5/C2 · Hue {page}/2"));
            assert_eq!(palette_info(p, &en).name, p.name);
            assert_eq!(palette_info(p, &zh).name, format!("Munsell V5/C2 · 色相 {page}/2"));
            assert_eq!(palette_info(p, &de).name, format!("Munsell V5/C2 · Farbton {page}/2"));
            assert_eq!(palette_info(p, &zh).colors, p.colors);
        }
        assert_eq!(palette_info(&before[2], &de).name, legacy);
        // The native UI may submit its unchanged prefilled display title.
        owner.rename(3, owner.list()[3].name.clone());
        assert!(owner.kept().0[3].munsell_study.as_ref().unwrap().generated_title);
        assert!(!owner.add_munsell_study(other, Reference::Hue).unwrap().added);
        let artist = "Hue {0} — 色相, our study";
        owner.rename(3, artist.into());
        let draft = owner.note_draft(3).unwrap();
        assert_eq!(draft.name(), artist);
        assert!(owner.commit_note(&draft, "our actual artist annotation"));
        owner.duplicate(3);
        let kept = owner.kept().0.clone();
        assert_eq!(kept.len(), 6);
        assert_eq!(kept[3].name, artist);
        assert!(!kept[3].munsell_study.as_ref().unwrap().generated_title);
        assert_eq!(
            kept[3].munsell_study.as_ref().unwrap().identity,
            before[3].munsell_study.as_ref().unwrap().identity
        );
        assert!(kept[4].munsell_study.is_none(), "a deliberate manual copy has no export identity");
        assert_eq!(kept[4].note, kept[3].note);
        for catalog in [&en, &zh, &de] {
            assert_eq!(palette_info(&kept[3], catalog).name, artist);
            assert_eq!(palette_info(&kept[2], catalog).name, legacy);
        }
        let shared = palette::read_swatches(&owner.swatches_file(3).unwrap()).unwrap();
        assert_eq!(shared.name, artist);
        assert!(shared.munsell_study.is_none() && shared.note.is_none());
        assert_eq!(shared.colors, kept[3].colors);
        assert!(owner.take_failure().is_none());
        drop(owner);
        let reopen = Palettes::open(path.to_string_lossy().into_owned());
        assert_eq!(reopen.kept().0, kept);
        assert_eq!(palette_info(&reopen.kept().0[5], &zh).name, "Munsell V5/C2 · 色相 2/2");
        assert_eq!(reopen.default_palette(), 1);
        assert!(!reopen.add_munsell_study(other, Reference::Hue).unwrap().added);
        // Repair only the removed original page. A changed artist page
        // survives, but no longer stands for the exact original RGB page.
        reopen.delete(5);
        let restored_tail = reopen.add_munsell_study(anchor, Reference::Hue).unwrap();
        assert_eq!((restored_tail.palettes_added, restored_tail.swatches_added, restored_tail.swatches), (1, 10, 40));
        assert_eq!(restored_tail.persistence, PaletteSaveStatus::Saved);
        assert_eq!(reopen.kept().0, kept);
        let changed = kept[3].colors[0].unwrap() ^ 0xFF_FFFF;
        reopen.set_swatch(3, 0, Some(changed));
        let restored_head = reopen.add_munsell_study(other, Reference::Hue).unwrap();
        assert_eq!((restored_head.palettes_added, restored_head.swatches_added, restored_head.swatches), (1, 30, 40));
        assert_eq!(restored_head.persistence, PaletteSaveStatus::Saved);
        assert_eq!(reopen.kept().0[3].name, artist);
        assert_eq!(reopen.kept().0[3].colors[0], Some(changed));
        assert_eq!(reopen.note_draft(3).unwrap().note(), "our actual artist annotation");
        assert_eq!(reopen.kept().0.last().unwrap().colors, kept[3].colors);
        assert_eq!(reopen.default_palette(), 1);
        let no_op = reopen.add_munsell_study(anchor, Reference::Hue).unwrap();
        assert!(!no_op.added);
        assert_eq!((no_op.palettes_added, no_op.swatches_added, no_op.swatches), (0, 0, 40));
        assert_eq!(no_op.persistence, PaletteSaveStatus::Unchanged);
        assert!(reopen.take_failure().is_none());
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn native_munsell_palette_exact_path_key_and_excluded_source_identity() {
        use crate::munsell::{
            Reference, chips, lookup_notation,
            path::{Kind, Spec, compose, study_receipt},
            range::{Key, selection_receipt},
            reference_indices,
        };
        let owner = Palettes::in_memory();
        let anchor = lookup_notation("10RP 1/12").unwrap();
        let expected = reference_indices(anchor, Reference::Chroma)
            .into_iter()
            .map(|i| study_sample(&chips()[i]))
            .collect::<Vec<_>>();
        let receipt = owner.add_munsell_study(anchor, Reference::Chroma).unwrap();
        assert_eq!(receipt.excluded_out_of_gamut, expected.iter().filter(|s| !s.in_gamut).count());
        assert!(receipt.excluded_out_of_gamut > 0);
        let kept = owner.kept().0.last().unwrap().clone();
        assert_eq!(kept.munsell_study.unwrap().identity.samples, expected);
        assert_eq!(
            kept.colors.iter().flatten().copied().collect::<Vec<_>>(),
            expected.iter().filter(|s| s.in_gamut).map(|s| s.rgb).collect::<Vec<_>>()
        );

        let a = lookup_notation("5R 5/2").unwrap();
        let b = lookup_notation("2.5R 5/2").unwrap();
        let spec =
            Spec { anchor: a, kind: Kind::Flat, steps: 24, hue_travel: 1, value: 5, chroma: 2, displayable: true };
        let steps = compose(spec).unwrap();
        assert!(steps.iter().any(|s| s.repeated));
        let index = owner.list().len() as u32;
        assert!(owner.add_munsell_path(spec).unwrap().added);
        let original = owner.kept().0[index as usize].clone();
        let provenance = original.munsell_study.as_ref().unwrap();
        assert_eq!(
            provenance.identity.samples,
            steps.iter().map(|s| study_sample(&chips()[s.selected])).collect::<Vec<_>>()
        );
        assert_eq!(original.note.as_deref(), Some(study_receipt(spec, &steps).as_str()));
        owner.rename(index, "Artist trajectory".into());
        assert!(owner.commit_note(&owner.note_draft(index).unwrap(), "my edited note"));
        assert!(!owner.add_munsell_path(spec).unwrap().added);
        // Flat paths fix V by their anchor. Hidden V state does not
        // identify a different authored path or rewrite an artist page.
        let another = Spec { value: 6, ..spec };
        let before_hidden = owner.kept().0.clone();
        assert!(!owner.add_munsell_path(another).unwrap().added);
        assert_eq!(owner.kept().0, before_hidden);
        assert_eq!(owner.note_draft(index).unwrap().name(), "Artist trajectory");
        assert_eq!(owner.note_draft(index).unwrap().note(), "my edited note");

        let ids = [a, b];
        let key = Key::default();
        let index = owner.list().len() as u32;
        assert!(owner.add_munsell_key_selection(key, &ids).unwrap().added);
        let original = owner.kept().0[index as usize].clone();
        assert_eq!(original.note.as_deref(), Some(selection_receipt(key, &ids).unwrap().as_str()));
        owner.rename(index, "Artist key".into());
        assert!(owner.commit_note(&owner.note_draft(index).unwrap(), "key annotation"));
        assert!(!owner.add_munsell_key_selection(key, &ids).unwrap().added);
        let narrow = Key { min_value: 50, max_value: 50, ..key };
        assert!(owner.add_munsell_key_selection(narrow, &ids).unwrap().added);
        assert_eq!(owner.kept().0.last().unwrap().colors, original.colors);
        assert_ne!(
            owner.kept().0.last().unwrap().munsell_study.as_ref().unwrap().identity,
            original.munsell_study.as_ref().unwrap().identity
        );
        assert!(owner.add_munsell_key_selection(key, &[b, a]).unwrap().added);
        assert_eq!(owner.note_draft(index).unwrap().name(), "Artist key");
        assert_eq!(owner.note_draft(index).unwrap().note(), "key annotation");
        assert!(owner.add_munsell_key_selection(key, &[a, a]).is_none());
        assert_eq!(owner.default_palette(), 0);
    }

    #[test]
    fn native_munsell_path_fixed_axis_receipt_preserves_legacy_artist_rows_and_active_direction() {
        use crate::munsell::{
            lookup_notation,
            path::{Kind, Spec, compose},
        };
        let root = palette_test_path("munsell-path-fixed");
        std::fs::create_dir(&root).unwrap();
        struct Scratch(std::path::PathBuf);
        impl Drop for Scratch {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let root = Scratch(root);
        let file = root.0.join("palettes.json");
        let open = || Palettes::open(file.to_string_lossy().into_owned());
        let owner = open();
        owner.choose_default(1);
        let anchor = lookup_notation("5R 5/2").unwrap();
        let flat = Spec { anchor, kind: Kind::Flat, steps: 3, hue_travel: 2, value: 9, chroma: 2, displayable: true };
        let cyl = Spec { kind: Kind::Cylindrical, value: 7, chroma: 38, ..flat };
        let flat_at = owner.list().len();
        assert!(owner.add_munsell_path(flat).unwrap().added);
        assert!(owner.add_munsell_path(cyl).unwrap().added);
        let cyl_at = flat_at + 1;
        let saved = owner.kept().0.clone();
        for (i, value, chroma) in [(flat_at, 5, 2), (cyl_at, 7, 2)] {
            let identity = &saved[i].munsell_study.as_ref().unwrap().identity;
            assert!(
                matches!(&identity.source, MunsellStudySource::Path {value: v, chroma: c, ..} if (*v,*c)==(value,chroma))
            );
        }
        assert!(saved[flat_at].note.as_deref().unwrap().contains("(V fixed by anchor)"));
        assert!(saved[cyl_at].note.as_deref().unwrap().contains("(C fixed by anchor)"));
        // Simulate exact v1 stored identities made before the fixed-axis
        // correction; preserve those rows, user titles, notes and bytes.
        owner.rename(flat_at as u32, "My flat study".into());
        assert!(owner.commit_note(&owner.note_draft(flat_at as u32).unwrap(), "artist flat annotation"));
        owner.rename(cyl_at as u32, "My cylindrical study".into());
        assert!(owner.commit_note(&owner.note_draft(cyl_at as u32).unwrap(), "artist cylinder annotation"));
        owner.change(|list, _| {
            if let MunsellStudySource::Path { value, .. } =
                &mut list[flat_at].munsell_study.as_mut().unwrap().identity.source
            {
                *value = 9;
            } else {
                panic!("old flat path identity")
            }
            if let MunsellStudySource::Path { chroma, .. } =
                &mut list[cyl_at].munsell_study.as_mut().unwrap().identity.source
            {
                *chroma = 38;
            } else {
                panic!("old cylindrical path identity")
            }
        });
        let kept = owner.kept().0.clone();
        let bytes = std::fs::read(&file).unwrap();
        drop(owner);
        let owner = open();
        assert_eq!(owner.kept().0, kept);
        for variant in [Spec { value: -4, ..flat }, Spec { chroma: -9, ..cyl }] {
            let receipt = owner.add_munsell_path(variant).unwrap();
            assert!(!receipt.added);
            assert_eq!(receipt.persistence, PaletteSaveStatus::Unchanged);
        }
        assert_eq!(owner.kept().0, kept);
        assert_eq!(std::fs::read(&file).unwrap(), bytes);
        assert_eq!(owner.default_palette(), 1);

        let full = Spec { kind: Kind::Circuit, hue_travel: 40, value: 1, chroma: 0, ..flat };
        let reversed = Spec { hue_travel: -40, ..full };
        let inverse = Spec { value: -1, ..full };
        let ids = |spec| compose(spec).unwrap().iter().map(|p| p.selected).collect::<Vec<_>>();
        assert_eq!(ids(full), ids(reversed));
        assert_eq!(ids(full), ids(inverse));
        let first = owner.list().len();
        for spec in [full, reversed, inverse] {
            assert!(owner.add_munsell_path(spec).unwrap().added);
            assert!(!owner.add_munsell_path(spec).unwrap().added);
        }
        let final_rows = owner.kept().0.clone();
        assert_eq!(&final_rows[..first], &kept);
        for p in &final_rows[first + 1..] {
            assert_eq!(p.colors, final_rows[first].colors);
            assert_ne!(
                p.munsell_study.as_ref().unwrap().identity,
                final_rows[first].munsell_study.as_ref().unwrap().identity
            );
        }
        assert_eq!(open().kept().0, final_rows);
    }

    #[test]
    fn native_munsell_palette_two_open_owners_merge_only_new_identical_pages() {
        use crate::munsell::{Reference, lookup_notation};
        let path = palette_test_path("munsell-two-windows");
        let first = Palettes::open(path.to_string_lossy().into_owned());
        first.choose_default(1);
        first.add();
        first.rename(2, "Artist row".into());
        let second = Palettes::open(path.to_string_lossy().into_owned());
        let a = lookup_notation("5R 5/2").unwrap();
        let b = lookup_notation("5B 5/2").unwrap();
        assert_eq!(first.add_munsell_study(a, Reference::Hue).unwrap().palettes_added, 2);
        assert_eq!(second.add_munsell_study(b, Reference::Hue).unwrap().palettes_added, 2);
        assert!(first.take_failure().is_none() && second.take_failure().is_none());
        let reopened = Palettes::open(path.to_string_lossy().into_owned());
        assert_eq!(reopened.list().len(), 5);
        assert_eq!(reopened.list()[2].name, "Artist row");
        assert_eq!(reopened.default_palette(), 1);
        assert!(!reopened.add_munsell_study(a, Reference::Hue).unwrap().added);
        // Deliberate native duplicate is ordinary user custody, never
        // collapsed just because its original has identical swatches.
        reopened.duplicate(3);
        assert_eq!(reopened.list().len(), 6);
        assert!(reopened.kept().0[4].munsell_study.is_none());
        assert!(!reopened.add_munsell_study(a, Reference::Hue).unwrap().added);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn native_munsell_key_palette_exact_order_note_default_and_reopen() {
        use crate::munsell::{
            chips, lookup_notation,
            range::{Key, selection_receipt},
        };
        let path = palette_test_path("munsell-key");
        let owner = Palettes::open(path.to_string_lossy().into_owned());
        owner.choose_default(1);
        let before = owner.list();
        let a = lookup_notation("10RP 5/2").unwrap();
        let b = lookup_notation("2.5R 5/2").unwrap();
        let rogue = lookup_notation("5R 5/2").unwrap();
        let oog = lookup_notation("7.5PB 1/38").unwrap();
        let key = Key { hue_center: Some(39), hue_radius: 1, ..Key::default() };
        assert!(owner.add_munsell_key_selection(key, &[a, rogue]).is_none());
        assert!(owner.add_munsell_key_selection(key, &[a, a]).is_none());
        assert!(owner.add_munsell_key_selection(Key::default(), &[oog]).is_none());
        assert_eq!(owner.list(), before);
        let ids = [b, a];
        let receipt = owner.add_munsell_key_selection(key, &ids).unwrap();
        assert_eq!(
            receipt,
            MunsellPaletteReceipt {
                added: true,
                persistence: PaletteSaveStatus::Saved,
                swatches: 2,
                swatches_added: 2,
                excluded_out_of_gamut: 0,
                palettes_added: 1
            }
        );
        let list = owner.list();
        assert_eq!(&list[..before.len()], &before);
        assert_eq!(
            list.last().unwrap().colors.iter().flatten().copied().collect::<Vec<_>>(),
            ids.map(|i| chips()[i].rgb)
        );
        let expected = selection_receipt(key, &ids).unwrap();
        assert_eq!(owner.note_draft(before.len() as u32).unwrap().note(), expected);
        assert_eq!(owner.default_palette(), 1);
        assert!(owner.take_failure().is_none());
        assert!(!owner.add_munsell_key_selection(key, &ids).unwrap().added);
        drop(owner);
        let reopened = Palettes::open(path.to_string_lossy().into_owned());
        assert_eq!(reopened.list(), list);
        assert_eq!(reopened.default_palette(), 1);
        assert_eq!(reopened.note_draft(before.len() as u32).unwrap().note(), expected);
        assert!(!reopened.add_munsell_key_selection(key, &ids).unwrap().added);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn native_perceptual_image_palette_real_owner_and_persistent_default() {
        let path = palette_test_path("perceptual");
        let p = Palettes::open(path.to_string_lossy().into_owned());
        p.choose_default(1);
        let before = p.list();
        let mut pixels = Vec::new();
        for b in 0..31 {
            pixels.extend(std::iter::repeat_n(0xFF_CC2000 | b, 10));
        }
        pixels.push(0xFF_0010EE);
        pixels.push(0x00_00FF00);
        assert!(p.add_from_pixels_perceptual(&pixels));
        let list = p.list();
        assert_eq!(&list[..before.len()], &before);
        assert_eq!(p.default_palette(), 1);
        assert!(list.last().unwrap().colors.contains(&Some(0x0010EE)));
        assert!(!list.last().unwrap().colors.contains(&Some(0x00FF00)));
        assert!(!p.add_from_pixels_perceptual(&[0x00_123456, 0x80_FFFFFF]));
        assert_eq!(p.list(), list);
        // The ordinary default remains independently available, with
        // exact frequency-ranked admission rather than perceptual representatives.
        assert!(p.add_from_pixels(pixels));
        assert!(!p.list().last().unwrap().colors.contains(&Some(0x0010EE)));
        let final_list = p.list();
        drop(p);
        let reopened = Palettes::open(path.to_string_lossy().into_owned());
        assert_eq!(reopened.list(), final_list);
        assert_eq!(reopened.default_palette(), 1);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn native_image_palette_keeps_dominant_neutral_and_authored_order_across_argb_reopen() {
        let path = palette_test_path("dominant-neutral");
        let owner = Palettes::open(path.to_string_lossy().into_owned());
        owner.choose_default(1);
        owner.add();
        let authored = owner.list().len() as u32 - 1;
        owner.rename(authored, "Artist's sequence".into());
        owner.set_swatch(authored, 0, Some(0xffffff));
        owner.set_swatch(authored, 3, Some(0xff0000));
        owner.set_swatch(authored, 6, Some(0xffffff));
        let before = owner.list();

        let reds: Vec<u32> = (0..30).map(|v| 0xff0000 | (v << 8) | v).collect();
        let mut pixels: Vec<u32> = vec![0xff_ffffff; 1000];
        pixels.extend(reds.iter().map(|&rgb| 0xff_000000 | rgb));
        // These colours are not admitted, even though there are more than the dominant white.
        pixels.extend(std::iter::repeat_n(0x80_0010ff, 1500));
        let mut expected: Vec<Option<u32>> = reds[..palette::SLOTS - 1].iter().copied().map(Some).collect();
        expected.push(Some(0xffffff));
        assert!(owner.add_from_pixels(pixels.clone()));
        let list = owner.list();
        assert_eq!(&list[..before.len()], &before);
        assert_eq!(list.last().unwrap().colors, expected);
        assert_eq!(owner.default_palette(), 1);

        // Same source in reverse order, and the actual tablet ARGB-byte import route.
        pixels.reverse();
        let argb: Vec<u8> = pixels.iter().flat_map(|p| p.to_be_bytes()).collect();
        assert!(owner.add_from_argb(argb));
        let list = owner.list();
        assert_eq!(&list[..before.len()], &before);
        assert_eq!(list[before.len()].colors, expected);
        assert_eq!(list[before.len() + 1].colors, expected);
        assert_eq!(owner.default_palette(), 1);
        assert!(owner.take_failure().is_none());
        drop(owner);
        let reopened = Palettes::open(path.to_string_lossy().into_owned());
        assert_eq!(reopened.list(), list);
        assert_eq!(reopened.default_palette(), 1);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn native_palette_note_stale_edit_duplicate_move_and_reopen() {
        let path = palette_test_path("note");
        let p = Palettes::open(path.to_string_lossy().into_owned());
        p.choose_default(1);
        let draft = p.note_draft(1).unwrap();
        let original_name = draft.name().to_owned();
        let note = "Paint after dusk — 青\nKeep swatches separate.";
        assert!(p.commit_note(&draft, note));
        assert!(!p.commit_note(&draft, "stale overwrite"));
        let current = p.note_draft(1).unwrap();
        assert!(!p.commit_note(&current, &"x".repeat(Palettes::NOTE_CHARS_MAX + 1)));
        assert!(!p.commit_note(&current, "\u{0000}"));
        p.duplicate(0);
        assert_eq!(p.default_palette(), 2);
        assert_eq!(p.note_draft(2).unwrap().note(), note);
        p.move_palette(2, 0);
        assert_eq!(p.default_palette(), 0);
        assert_eq!(p.note_draft(0).unwrap().name(), original_name);
        assert!(!p.commit_note(&current, "stale after move"));
        p.duplicate(0);
        assert_eq!(p.note_draft(1).unwrap().note(), note);
        let copy = p.note_draft(1).unwrap();
        assert!(p.commit_note(&copy, ""));
        assert_eq!(p.note_draft(0).unwrap().note(), note);
        assert_eq!(p.note_draft(1).unwrap().note(), "");
        assert!(p.import_file(p.swatches_file(0).unwrap(), Some("artist.swatches".into())));
        let index = p.list().len() as u32 - 1;
        assert_eq!(p.note_draft(index).unwrap().note(), "");
        let kept = p.list();
        drop(p);
        let reopened = Palettes::open(path.to_string_lossy().into_owned());
        assert_eq!(reopened.list(), kept);
        assert_eq!(reopened.note_draft(0).unwrap().note(), note);
        assert_eq!(reopened.note_draft(1).unwrap().note(), "");
        assert_eq!(reopened.default_palette(), 0);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn native_palette_study_pending_retry_preserves_old_bytes_and_artist_edits() {
        use crate::munsell::{Reference, lookup_notation};
        use crate::storage::simulated::{FullDisk, ONE_AT_A_TIME, fresh};
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        fresh();
        let dir = palette_test_path("munsell-pending-write");
        std::fs::create_dir(&dir).unwrap();
        let file = dir.join("palettes.json");
        let owner = Palettes::open(file.to_string_lossy().into_owned());
        owner.choose_default(1);
        let original = std::fs::read(&file).unwrap();
        let a = lookup_notation("5R 5/2").unwrap();
        let b = lookup_notation("5B 5/2").unwrap();
        let disk = FullDisk::at(&dir, 64);
        let first = owner.add_munsell_study(a, Reference::Hue).unwrap();
        assert_eq!(
            (first.persistence, first.palettes_added, first.swatches_added),
            (PaletteSaveStatus::Pending, 2, 40)
        );
        assert!(first.added && first.persistence_notice().is_some());
        assert!(disk.taken() > 0 && disk.refused() > 0, "actual partial temporary write denied");
        assert_eq!(std::fs::read(&file).unwrap(), original);
        assert_eq!(owner.list().len(), 4);
        assert!(owner.take_failure().is_some());
        // Artist changes to a staged page remain in memory, even though
        // each attempted publication continues to be refused.
        owner.rename(2, "Artist title".into());
        assert!(owner.commit_note(&owner.note_draft(2).unwrap(), "Actual annotation while storage full"));
        let staged = owner.kept().0.clone();
        assert_eq!(staged.len(), 4);
        let repeated = owner.add_munsell_study(b, Reference::Hue).unwrap();
        assert_eq!(
            (repeated.persistence, repeated.palettes_added, repeated.swatches_added),
            (PaletteSaveStatus::Pending, 0, 0)
        );
        assert!(!repeated.added && repeated.persistence_notice().is_some());
        assert_eq!(owner.kept().0, staged);
        assert_eq!(owner.take_failure(), None, "one warning while failing");
        assert_eq!(std::fs::read(&file).unwrap(), original);
        let no_tmp =
            || std::fs::read_dir(&dir).unwrap().all(|e| !e.unwrap().file_name().to_string_lossy().ends_with(".tmp"));
        assert!(no_tmp(), "partial own temporary reclaimed");

        // The whole write may fit but strict sync can still refuse. This
        // test gates the actual writer handle, not a simulated status bool.
        disk.make_room(1 << 20);
        disk.refuse_next_sync();
        let late = owner.add_munsell_study(a, Reference::Hue).unwrap();
        assert_eq!(late.persistence, PaletteSaveStatus::Pending);
        assert!(!late.added);
        assert_eq!(std::fs::read(&file).unwrap(), original);
        assert_eq!(owner.kept().0, staged);
        assert!(no_tmp(), "late sync refused temporary reclaimed");
        let saved = owner.add_munsell_study(b, Reference::Hue).unwrap();
        assert_eq!((saved.persistence, saved.palettes_added, saved.swatches_added), (PaletteSaveStatus::Saved, 0, 0));
        assert!(!saved.added && saved.persistence_notice().is_some());
        assert_eq!(owner.take_failure(), None);
        assert_ne!(std::fs::read(&file).unwrap(), original);
        let reopened = Palettes::open(file.to_string_lossy().into_owned());
        assert_eq!(reopened.kept().0, staged);
        assert_eq!(reopened.default_palette(), 1);
        assert_eq!(reopened.note_draft(2).unwrap().name(), "Artist title");
        assert_eq!(reopened.note_draft(2).unwrap().note(), "Actual annotation while storage full");
        let already = reopened.add_munsell_study(a, Reference::Hue).unwrap();
        assert_eq!(already.persistence, PaletteSaveStatus::Unchanged);
        assert!(!already.added && already.persistence_notice().is_none());
        assert!(no_tmp());
        drop(disk);
        fresh();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn native_mobile_palette_epoch_preserves_default_only_and_retires_equal_occurrence_edits() {
        let owner = Palettes::in_memory();
        let before = owner.mobile_palette_snapshot();
        assert_eq!(before.rows, owner.list());
        assert_eq!(before.active, owner.default_palette());
        owner.choose_default(1);
        let selected = owner.mobile_palette_snapshot();
        assert_eq!(selected.rows, before.rows);
        assert_eq!(selected.rows_epoch, before.rows_epoch);
        assert_eq!(selected.active, 1);

        assert!(owner.add_named_first("Same".into()));
        assert!(owner.add_named_first("Same".into()));
        let duplicates = owner.mobile_palette_snapshot();
        assert_ne!(duplicates.rows_epoch, selected.rows_epoch);
        assert_eq!(duplicates.rows[0], duplicates.rows[1]);
        owner.choose_default(1);
        let chosen = owner.mobile_palette_snapshot();
        assert_eq!(chosen.rows_epoch, duplicates.rows_epoch);
        assert_eq!(chosen.active, 1);
        // The displayed list is byte-for-byte equal, but a real reorder changed its occurrences.
        owner.move_palette(0, 1);
        let moved = owner.mobile_palette_snapshot();
        assert_eq!(moved.rows, chosen.rows);
        assert_ne!(moved.rows_epoch, chosen.rows_epoch);
        assert_eq!(moved.active, 0);
        owner.delete(0);
        let deleted = owner.mobile_palette_snapshot();
        assert_eq!(deleted.rows.len(), moved.rows.len() - 1);
        assert_ne!(deleted.rows_epoch, moved.rows_epoch);
    }

    #[test]
    fn native_mobile_palette_default_retry_and_independent_hidden_row_merge_have_distinct_epochs() {
        use crate::storage::simulated::{FullDisk, ONE_AT_A_TIME, fresh};
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        fresh();
        let dir = palette_test_path("mobile-palette-row-epoch");
        std::fs::create_dir(&dir).unwrap();
        let file = dir.join("palettes.json");
        let open = || Palettes::open(file.to_string_lossy().into_owned());
        let local = open();
        local.choose_default(0);
        let initial = local.mobile_palette_snapshot();
        let original = std::fs::read(&file).unwrap();

        let disk = FullDisk::at(&dir, 64);
        local.choose_default(1);
        let pending = local.mobile_palette_snapshot();
        assert_eq!(pending.rows_epoch, initial.rows_epoch);
        assert_eq!(pending.rows, initial.rows);
        assert_eq!(pending.active, 1);
        assert!(disk.refused() > 0 && local.take_failure().is_some());
        assert_eq!(std::fs::read(&file).unwrap(), original);

        disk.make_room(1 << 20);
        local.choose_default(1);
        let retried = local.mobile_palette_snapshot();
        assert_eq!(retried, pending);
        assert_eq!(open().default_palette(), 1);

        // The other owner changes only its default; our exact raw rows still continue.
        let external = open();
        external.choose_default(0);
        local.choose_default(1);
        let same = local.mobile_palette_snapshot();
        assert_eq!(same, retried);

        // The other owner now modifies metadata that the mobile row projection does not carry.
        // The observed displayed list is unchanged, but preserving row identity would be unsafe.
        let foreign = open();
        let draft = foreign.note_draft(1).unwrap();
        assert!(foreign.commit_note(&draft, "Independent artist note"));
        assert_eq!(foreign.list(), same.rows);
        local.choose_default(0);
        let merged = local.mobile_palette_snapshot();
        assert_eq!(merged.rows, same.rows);
        assert_ne!(merged.rows_epoch, same.rows_epoch);
        assert_eq!(merged.active, 0);
        assert_eq!(local.note_draft(1).unwrap().note(), "Independent artist note");

        // Even equal-looking recovery is an independent native adoption. Enter the real recovery
        // path deterministically as though the owner's formerly unreadable file became readable.
        local.unread.store(true, Relaxed);
        let recovered = local.mobile_palette_snapshot();
        assert_eq!(recovered.rows, merged.rows);
        assert_eq!(recovered.active, merged.active);
        assert_ne!(recovered.rows_epoch, merged.rows_epoch);
        drop(foreign);
        drop(external);
        drop(local);
        drop(disk);
        fresh();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn native_palette_pending_front_retry_keeps_live_and_disk_merged_rows() {
        use crate::storage::simulated::{FullDisk, ONE_AT_A_TIME, fresh};
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        fresh();
        let dir = palette_test_path("pending-front-merge");
        std::fs::create_dir(&dir).unwrap();
        let file = dir.join("palettes.json");
        let open = || Palettes::open(file.to_string_lossy().into_owned());
        let local = open();
        local.choose_default(0);
        let original = std::fs::read(&file).unwrap();
        let foreign = open();
        let disk = FullDisk::at(&dir, 64);
        assert!(local.add_named_first("Local front".into()));
        assert!(disk.refused() > 0);
        assert!(local.take_failure().is_some());
        assert_eq!(std::fs::read(&file).unwrap(), original);
        assert_eq!(local.list()[0].name, "Local front");
        assert_eq!(local.default_palette(), 0);
        {
            let state = local.failure.lock().unwrap();
            assert!(state.pending && state.preference == DefaultPreference::Front);
        }

        disk.make_room(1 << 20);
        assert!(foreign.add_named_first("Foreign front".into()));
        assert!(foreign.take_failure().is_none());
        assert_eq!(foreign.list()[0].name, "Foreign front");
        // A genuine ordinary edit is also a retry; the previously admitted front remains first.
        local.set_swatch(0, 0, Some(0x123456));
        assert!(local.take_failure().is_none());
        let live = local.list();
        assert_eq!(live[0].name, "Local front");
        assert_eq!(live[0].colors[0], Some(0x123456));
        assert_eq!(live[1].name, "Foreign front");
        assert_eq!(live.len(), 4);
        assert_eq!(local.default_palette(), 0);
        let reopened = open();
        assert_eq!(reopened.list(), live);
        assert_eq!(reopened.default_palette(), local.default_palette());
        assert_eq!(*local.held.lock().unwrap(), *local.kept());

        // Without dropping local, edit the actual merged row; never a starter at its old index.
        local.rename(1, "Foreign edited".into());
        assert_eq!(local.list()[1].name, "Foreign edited");
        let final_read = open();
        assert_eq!(final_read.list(), local.list());
        assert_eq!(final_read.default_palette(), 0);
        assert_eq!(final_read.list().len(), live.len());
        // A fresh explicit selection of the same local index still overrides a different choice
        // made by another owner after our last successful publication.
        final_read.choose_default(1);
        assert_eq!(final_read.default_palette(), 1);
        assert_eq!(local.default_palette(), 0);
        local.choose_default(0);
        assert_eq!(local.default_palette(), 0);
        assert_eq!(open().default_palette(), 0);
        assert_eq!(open().list(), local.list());
        drop(final_read);
        drop(reopened);
        drop(foreign);
        drop(local);
        drop(disk);
        fresh();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn native_palette_later_failed_explicit_choice_wins_retry_of_identical_rows() {
        use crate::storage::simulated::{FullDisk, ONE_AT_A_TIME, fresh};
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        fresh();
        let dir = palette_test_path("pending-explicit-duplicate");
        std::fs::create_dir(&dir).unwrap();
        let file = dir.join("palettes.json");
        let open = || Palettes::open(file.to_string_lossy().into_owned());
        let local = open();
        let duplicate = miniature_swatches("Same", 0x4488CC);
        assert!(local.import_file(duplicate.clone(), None));
        local.choose_default(0);
        let foreign = open();
        let original = std::fs::read(&file).unwrap();

        let disk = FullDisk::at(&dir, 64);
        assert!(local.commit_prepared_first(local.prepare_palette_file(duplicate, None).unwrap()));
        assert!(local.take_failure().is_some());
        let rows = local.list();
        let old_copy = rows.len() - 1;
        assert_eq!(rows[0], rows[old_copy]);
        assert_eq!(local.default_palette(), 0);
        // The later explicit choice selects the old equal-looking occurrence, and also fails to write.
        local.choose_default(old_copy as u32);
        assert_eq!(local.default_palette(), old_copy as u32);
        assert!(local.take_failure().is_none(), "one notice during the failed-write run");
        assert_eq!(std::fs::read(&file).unwrap(), original);
        {
            let state = local.failure.lock().unwrap();
            assert!(state.pending && state.preference == DefaultPreference::Chosen);
        }

        disk.make_room(1 << 20);
        assert!(foreign.add_named_first("Foreign choice".into()));
        assert_eq!(foreign.default_palette(), 0);
        local.restore_examples();
        assert!(local.take_failure().is_none());
        let live = local.list();
        assert_eq!(live[0].name, "Foreign choice");
        assert_eq!(live[1], live.last().unwrap().clone());
        assert_eq!(live.len(), rows.len() + 1);
        assert_eq!(local.default_palette() as usize, live.len() - 1);
        let reopened = open();
        assert_eq!(reopened.list(), live);
        assert_eq!(reopened.default_palette(), local.default_palette());
        local.rename(local.default_palette(), "Chosen old copy".into());
        let final_read = open();
        assert_eq!(final_read.list(), local.list());
        assert_eq!(final_read.list()[1].name, "Same");
        assert_eq!(final_read.list().last().unwrap().name, "Chosen old copy");
        assert_eq!(final_read.default_palette(), local.default_palette());
        drop(final_read);
        drop(reopened);
        drop(foreign);
        drop(local);
        drop(disk);
        fresh();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn native_palette_pending_front_respects_moving_or_deleting_the_selected_row() {
        for delete_selected in [false, true] {
            let dir = palette_test_path("pending-front-edit");
            std::fs::create_dir(&dir).unwrap();
            let file = dir.join("palettes.json");
            let open = || Palettes::open(file.to_string_lossy().into_owned());
            let local = open();
            local.choose_default(0);
            let foreign = open();
            let original = std::fs::read(&file).unwrap();
            let blocked = palette_writer_lock(&file).unwrap();
            assert!(local.add_named_first("Pending front".into()));
            assert!(local.take_failure().is_some());
            local.move_palette(0, 2);
            assert_eq!(local.default_palette(), 2);
            assert_eq!(local.list()[2].name, "Pending front");
            assert!(local.failure.lock().unwrap().preference == DefaultPreference::Chosen);
            if delete_selected {
                local.delete(2);
                assert_eq!(local.default_palette(), 0);
                assert!(local.failure.lock().unwrap().preference == DefaultPreference::Inferred);
            }
            assert_eq!(std::fs::read(&file).unwrap(), original);
            drop(blocked);
            assert!(foreign.add_named_first("External".into()));
            local.restore_examples();
            let live = local.list();
            assert_eq!(live[0].name, "External");
            if delete_selected {
                assert!(!live.iter().any(|p| p.name == "Pending front"));
                assert_eq!(local.default_palette(), 0);
            } else {
                assert_eq!(live.last().unwrap().name, "Pending front");
                assert_eq!(local.default_palette() as usize, live.len() - 1);
            }
            let reopened = open();
            assert_eq!(reopened.list(), live);
            assert_eq!(reopened.default_palette(), local.default_palette());
            drop(reopened);
            drop(foreign);
            drop(local);
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    #[test]
    fn native_palette_opposing_last_row_deletions_refuse_unreadable_empty_merge() {
        let dir = palette_test_path("conflicting-last-row");
        std::fs::create_dir(&dir).unwrap();
        let file = dir.join("palettes.json");
        let open = || Palettes::open(file.to_string_lossy().into_owned());
        let first = open();
        first.choose_default(0);
        let original = first.list();
        assert_eq!(original.len(), 2);
        let second = open();

        first.delete(0);
        assert_eq!(first.list(), [original[1].clone()]);
        let valid_bytes = std::fs::read(&file).unwrap();
        second.delete(1);
        assert!(second.take_failure().is_some());
        assert_eq!(second.list(), [original[0].clone()]);
        assert_eq!(second.default_palette(), 0);
        assert_eq!(std::fs::read(&file).unwrap(), valid_bytes);
        assert_eq!(open().list(), first.list());
        second.delete(0);
        assert_eq!(second.list().len(), 1);
        assert_eq!(std::fs::read(&file).unwrap(), valid_bytes);
        assert!(second.failure.lock().unwrap().pending);

        // An explicit addition allows the formerly incompatible removals to merge into a valid store.
        assert!(second.add_named_first("Recovery palette".into()));
        assert_eq!(second.list().len(), 1);
        assert_eq!(second.list()[0].name, "Recovery palette");
        assert_eq!(second.default_palette(), 0);
        assert_eq!(open().list(), second.list());
        assert!(!second.failure.lock().unwrap().pending);
        drop(second);
        drop(first);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn native_palette_two_independent_writers_pending_retry_and_foreign_merge() {
        use crate::munsell::{Reference, lookup_notation};
        use std::sync::mpsc;
        let dir = palette_test_path("munsell-independent-writers");
        std::fs::create_dir(&dir).unwrap();
        let file = dir.join("palettes.json");
        let first = Palettes::open(file.to_string_lossy().into_owned());
        first.choose_default(1);
        let original = std::fs::read(&file).unwrap();
        let second = Palettes::open(file.to_string_lossy().into_owned());
        let (entered_tx, entered_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let writer = std::thread::spawn(move || {
            first.change_if_with(
                |list, _| {
                    list.push(Palette::new("Independent artist", [Some(0x225588)]));
                    true
                },
                |file, text| {
                    entered_tx.send(()).unwrap();
                    release_rx.recv().unwrap();
                    write_palette_file(file, text)
                },
            )
        });
        entered_rx.recv().unwrap();
        // Separate owner and separate file descriptor, not the first's
        // same-object mutex. It cannot enter the merge/write window.
        assert!(palette_writer_lock(&file).is_err());
        let a = lookup_notation("5R 5/2").unwrap();
        let b = lookup_notation("5B 5/2").unwrap();
        let pending = second.add_munsell_study(a, Reference::Hue).unwrap();
        assert_eq!((pending.persistence, pending.palettes_added), (PaletteSaveStatus::Pending, 2));
        assert_eq!(std::fs::read(&file).unwrap(), original);
        assert_eq!(second.list().len(), 4);
        assert!(second.take_failure().is_some());
        release_tx.send(()).unwrap();
        assert_eq!(writer.join().unwrap(), PaletteSaveStatus::Saved);
        assert_ne!(std::fs::read(&file).unwrap(), original);
        let retry = second.add_munsell_study(b, Reference::Hue).unwrap();
        assert_eq!((retry.persistence, retry.palettes_added), (PaletteSaveStatus::Saved, 0));
        let reopen = Palettes::open(file.to_string_lossy().into_owned());
        let kept = reopen.kept().0.clone();
        assert_eq!(second.kept().0, kept, "the live owner retains the actual merged rows");
        assert_eq!(second.default_palette(), reopen.default_palette());
        assert_eq!(kept.len(), 5);
        assert_eq!(kept.iter().filter(|p| p.name == "Independent artist").count(), 1);
        assert_eq!(kept.iter().filter(|p| p.munsell_study.is_some()).count(), 2);
        assert_eq!(reopen.default_palette(), 1);
        assert_eq!(reopen.add_munsell_study(a, Reference::Hue).unwrap().persistence, PaletteSaveStatus::Unchanged);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn native_palette_damaged_original_waits_for_writer_and_is_preserved_on_retry() {
        use crate::munsell::{Reference, lookup_notation};
        let dir = palette_test_path("munsell-damaged-locked");
        std::fs::create_dir(&dir).unwrap();
        let file = dir.join("palettes.json");
        let damaged = b"{\"palettes\":[{\"name\":\"Original";
        std::fs::write(&file, damaged).unwrap();
        let held = palette_writer_lock(&file).unwrap();
        let owner = Palettes::open(file.to_string_lossy().into_owned());
        let a = lookup_notation("5R 5/2").unwrap();
        let r = owner.add_munsell_study(a, Reference::Hue).unwrap();
        assert_eq!((r.persistence, r.palettes_added), (PaletteSaveStatus::Pending, 2));
        assert_eq!(std::fs::read(&file).unwrap(), damaged);
        assert!(!dir.join("palettes.json.unreadable").exists());
        drop(held);
        let saved = owner.add_munsell_study(a, Reference::Hue).unwrap();
        assert_eq!((saved.persistence, saved.palettes_added, saved.swatches_added), (PaletteSaveStatus::Saved, 0, 0));
        assert_eq!(std::fs::read(dir.join("palettes.json.unreadable")).unwrap(), damaged);
        let reopen = Palettes::open(file.to_string_lossy().into_owned());
        assert_eq!(reopen.kept().0.iter().filter(|p| p.munsell_study.is_some()).count(), 2);
        assert_eq!(reopen.add_munsell_study(a, Reference::Hue).unwrap().persistence, PaletteSaveStatus::Unchanged);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn native_palette_writer_lock_refuses_foreign_nonempty_file_and_keeps_store() {
        use crate::munsell::{Reference, lookup_notation};
        let dir = palette_test_path("munsell-lock-collision");
        std::fs::create_dir(&dir).unwrap();
        let file = dir.join("palettes.json");
        let owner = Palettes::open(file.to_string_lossy().into_owned());
        owner.choose_default(1);
        let original = std::fs::read(&file).unwrap();
        let lock = palette_lock_path(&file);
        std::fs::write(&lock, b"unrelated user file").unwrap();
        assert_eq!(
            owner.add_munsell_study(lookup_notation("5R 5/2").unwrap(), Reference::Hue).unwrap().persistence,
            PaletteSaveStatus::Pending
        );
        assert_eq!(std::fs::read(&file).unwrap(), original);
        assert_eq!(std::fs::read(&lock).unwrap(), b"unrelated user file");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn native_palette_write_is_serialized_through_actual_atomic_rename() {
        use std::sync::mpsc;
        let path = palette_test_path("concurrent");
        let p = Palettes::open(path.to_string_lossy().into_owned());
        let (writing_tx, writing_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let first = p.clone();
        let writer = std::thread::spawn(move || {
            first.change_if_with(
                |list, _| {
                    list.push(Palette::new("first", [Some(0x11FF00)]));
                    true
                },
                |file, text| {
                    writing_tx.send(()).unwrap();
                    release_rx.recv().unwrap();
                    write_palette_file(file, text)
                },
            );
        });
        writing_rx.recv().unwrap();
        // Exact internal discriminator, no timing/sleep assumption:
        // ownership must still be held while first snapshot is being written.
        assert!(matches!(p.kept.try_lock(), Err(std::sync::TryLockError::WouldBlock)));
        let second = p.clone();
        let other = std::thread::spawn(move || {
            second.change(|list, default| {
                list.push(Palette::new("second", [Some(0x22CC00)]));
                *default = list.len() - 1;
            });
        });
        release_tx.send(()).unwrap();
        writer.join().unwrap();
        other.join().unwrap();
        assert!(p.take_failure().is_none());
        let list = p.list();
        assert_eq!(list.len(), 4);
        assert_eq!(p.default_palette(), 3);
        assert_eq!(list[2].name, "first");
        assert_eq!(list[3].name, "second");
        let reopened = Palettes::open(path.to_string_lossy().into_owned());
        assert_eq!(reopened.list(), list);
        assert_eq!(reopened.default_palette(), 3);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn palettes_that_cant_be_written_say_so_once() {
        // a file where their folder would be
        let blocked = std::env::temp_dir().join(format!("procraft-palettes-blocked-{}", std::process::id()));
        std::fs::write(&blocked, b"not a folder").unwrap();
        let p = Palettes::open(blocked.join("palettes.json").to_string_lossy().into_owned());
        assert_eq!(p.take_failure(), None);
        p.add();
        let told = p.take_failure();
        p.add();
        let again = p.take_failure();
        let _ = std::fs::remove_file(&blocked);
        assert!(told.is_some(), "a failed write told");
        assert_eq!(again, None, "not told again while failing");
        assert_eq!(p.list().len(), 4, "the palettes as changed, though not kept");
    }

    /// Palettes whose file is there but can't be read (cut short here) aren't the starters written
    /// over it at the first change: the file is set aside beside its place, as it was.
    #[test]
    fn palettes_that_cant_be_read_are_set_aside_not_written_over() {
        let dir = std::env::temp_dir().join(format!("procraft-palettes-unreadable-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("palettes.json");
        let cut: &[u8] = br#"{"default":0,"palettes":[{"name":"Mine","colors":[255,"#;
        std::fs::write(&file, cut).unwrap();
        let p = Palettes::open(file.to_string_lossy().into_owned());
        let told = p.take_unread().expect("nothing told of palettes that went");
        assert!(told.starts_with("The palettes couldn't be read"), "{told}");
        assert_eq!(p.take_unread(), None, "told twice");
        p.add();
        let aside = std::fs::read(dir.join("palettes.json.unreadable")).ok();
        let written = std::fs::read_to_string(&file).ok().and_then(|t| palette::read_store(&t));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(aside.as_deref(), Some(cut), "what the file held is still there");
        assert_eq!(written.map(|(list, _)| list.len()), Some(3), "the palettes in use are kept in its place");
    }

    /// The palettes are on the disk itself before they take the last ones' place.
    #[test]
    fn palettes_are_on_the_disk_before_they_take_the_last_ones_place() {
        let dir = std::env::temp_dir().join(format!("procraft-palettes-flushed-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("palettes.json");
        let p = Palettes::open(file.to_string_lossy().into_owned());
        assert_eq!(p.take_unread(), None, "a first start");
        crate::storage::FLUSHED.with_borrow_mut(Vec::clear);
        p.add();
        let flushed = crate::storage::FLUSHED.with_borrow(|files| {
            files.iter().any(|p| {
                p.parent() == Some(dir.as_path())
                    && p.file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| n.starts_with("palettes.json.") && n.ends_with(".tmp"))
            })
        });
        let kept = file.is_file();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(kept, "the palettes are kept");
        assert!(flushed, "the palettes written beside their place weren't flushed");
    }

    /// Two windows open at once: a palette made, renamed or taken out in one is still so once the other
    /// has written its own change, and again as the first writes its next.
    #[test]
    fn palettes_changed_in_two_windows_are_all_kept() {
        let dir = std::env::temp_dir().join(format!("procraft-palettes-two-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("palettes.json");
        let open = || Palettes::open(file.to_string_lossy().into_owned());
        let names = || open().list().into_iter().map(|p| p.name).collect::<Vec<_>>();
        let starters = names();
        let (one, two) = (open(), open());
        one.rename(0, "First's".into());
        two.rename(1, "Second's".into());
        two.choose_default(1);
        assert_eq!(names(), ["First's", "Second's"], "of {starters:?}");
        one.duplicate(0);
        one.set_swatch(0, 29, Some(0x123456));
        let (all, default) = (names(), open().default_palette());
        assert_eq!((all.len(), all.contains(&"Second's".into())), (3, true), "{all:?}");
        assert_eq!(all.get(default as usize).map(String::as_str), Some("Second's"), "the default chosen there");
        two.delete(0);
        assert_eq!(names().len(), 3, "one deleted there as it was, changed here since: kept as changed");
        assert_eq!((one.take_failure(), two.take_failure()), (None, None));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn palettes_change_and_keep_their_default() {
        let p = Palettes::in_memory();
        assert_eq!(p.list().len(), 2);
        p.add();
        p.choose_default(2);
        p.set_swatch(2, 0, Some(0x123456));
        p.rename(2, "  Mine ".into());
        assert_eq!(
            p.list().get(2).map(|q| (q.name.clone(), q.colors.first().copied().flatten())),
            Some(("Mine".into(), Some(0x123456)))
        );
        p.delete(0);
        assert_eq!(p.default_palette(), 1);
        p.delete(1);
        assert_eq!(p.default_palette(), 0);
        p.delete(0);
        assert_eq!(p.list().len(), 1, "the last palette stays");
        p.restore_examples();
        assert_eq!(p.list().len(), 2);
        let file = p.swatches_file(0).unwrap();
        assert!(p.import_file(file, Some("Basics.swatches".into())));
        assert!(!p.import_file(vec![1, 2, 3], None));
        assert!(p.add_from_pixels(vec![0xFF102030, 0x00FFFFFF, 0xFFF0E0D0]));
        assert_eq!(p.list().last().map(|q| q.colors[..3].to_vec()), Some(vec![Some(0xF0E0D0), Some(0x102030), None]));
        // the same as bytes, as the tablet sends a picture (the see-through pixel left out)
        let argb: Vec<u8> = [0xFF102030u32, 0x00FFFFFF, 0xFFF0E0D0].iter().flat_map(|p| p.to_be_bytes()).collect();
        assert!(p.add_from_argb(argb));
        assert_eq!(p.list().last().map(|q| q.colors[..3].to_vec()), Some(vec![Some(0xF0E0D0), Some(0x102030), None]));
        assert!(!p.add_from_argb(vec![0, 1, 2, 3]), "all see-through");
    }

    #[test]
    fn palettes_move_and_the_default_follows() {
        let p = Palettes::in_memory();
        let names = |p: &Palettes| p.list().into_iter().map(|q| q.name).collect::<Vec<_>>();
        let starters = names(&p);
        let (a, b) = (starters[0].as_str(), starters[1].as_str());
        p.add();
        p.rename(2, "C".into());
        p.add();
        p.rename(3, "D".into());
        p.choose_default(1);
        // a new palette brought to the front, as the phone shows one made
        p.move_palette(3, 0);
        assert_eq!(names(&p), ["D", a, b, "C"]);
        assert_eq!(p.default_palette(), 2, "the default moved back with its palette");
        // the default itself moved
        p.move_palette(2, 0);
        assert_eq!(names(&p), [b, "D", a, "C"]);
        assert_eq!(p.default_palette(), 0);
        // moved past the default, towards the end
        p.move_palette(1, 3);
        assert_eq!(names(&p), [b, a, "C", "D"]);
        assert_eq!(p.default_palette(), 0);
        p.choose_default(2);
        p.move_palette(0, 3);
        assert_eq!(names(&p), [a, "C", "D", b]);
        assert_eq!(p.default_palette(), 1, "C moved up one");
        // places past the end, or the same place, change nothing
        p.move_palette(4, 0);
        p.move_palette(0, 4);
        p.move_palette(2, 2);
        assert_eq!(names(&p), [a, "C", "D", b]);
        assert_eq!(p.default_palette(), 1);
    }

    #[test]
    fn colours_get_plain_names() {
        assert_eq!(colour_name(0xFFFFFF), "White");
        assert_eq!(colour_name(0x808080), "Gray");
        assert_eq!(colour_name(0x000000), "Black");
        assert_eq!(colour_name(0xFF0000), "Red");
        assert_eq!(colour_name(0x800000), "Dark Red");
        assert_eq!(colour_name(0x0000FF), "Blue");
        assert_eq!(colour_name(0xA0C8FF), "Light Sky Blue");
        assert_eq!(colour_name(0x8C7A7A), "Grayish Red");
    }
}
