//! The version of an artwork its folder held before, kept in the folder (`previous/`, laid out as
//! the artwork is), so a save that wrote something wrong can be undone from the gallery: a GPU
//! that showed and then saved the memory's garbage in the layers (Discord, 12-02: an artwork
//! opened again after a Crop & Resize), or a change regretted after the app had saved it.
//!
//! What is kept is the folder as the first save after each of these finds it, before it writes
//! over it: the artwork opened (the version it was opened as), and a canvas-wide change whose
//! undo history doesn't outlive the run (Crop & Resize, Flatten: the version before it, as last
//! saved). One version is kept, the newest such: each new one takes the old one's place. The
//! layers' pictures, the big files, are linked where the storage can (a save writes each beside its
//! place and renames it over the old, never in place, so a layer it writes again keeps its old
//! file only here), copied where it can't; the rest, small, is copied, so nothing written in place
//! reaches the kept version. The version is made beside its place and put there whole, so a keep
//! cut short leaves the last version as it was. The time-lapse isn't kept: it only grows, and what
//! a save left beside its place isn't either.
//!
//! Restoring puts the kept version back and keeps the one it replaces in its place, so a restore
//! can itself be undone. The gallery shows nothing of it until it is asked for.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// The kept version's folder, in the artwork's.
pub(crate) const FOLDER: &str = "previous";
/// A version being made, then the one it replaces as it is put in place, and one being restored:
/// beside it, never read as a version.
const MAKING: &str = "previous.making";
const REPLACED: &str = "previous.replaced";
const RESTORING: &str = "previous.restoring";
/// What the kept version's folder says of it: when it was kept (ms since 1970) and why.
const NOTE: &str = "kept.txt";
/// The artwork's document, in its folder and in the kept version's.
const DOCUMENT: &str = "artwork.json";
/// What the folder holds that no version is made of: the time-lapse (it only grows), the undo history
/// (its files never change, and stay while a version's document names them: see
/// `project/history_file.rs`), the kept version and those being made, and what a save writes beside
/// its place before it goes there.
fn left_out(name: &str) -> bool {
    use crate::project::history_file;
    name == "timelapse"
        || name == history_file::FOLDER
        || name == history_file::OLD_FILE
        || name == FOLDER
        || name.starts_with("previous.")
        || name.ends_with(".tmp")
}

/// What a session's `previous_due` holds: no version due to be kept by the next save, or one due
/// as the artwork was opened, or before Crop & Resize or Flatten.
pub(crate) const NOT_DUE: u8 = 0;
pub(crate) const DUE_OPENED: u8 = 1;
pub(crate) const DUE_CROP: u8 = 2;
pub(crate) const DUE_FLATTEN: u8 = 3;

/// Why a version due as `due` says is kept (none: none is due).
pub(crate) fn due_why(due: u8) -> Option<Why> {
    match due {
        DUE_OPENED => Some(Why::Opened),
        DUE_CROP => Some(Why::BeforeCropResize),
        DUE_FLATTEN => Some(Why::BeforeFlatten),
        _ => None,
    }
}

/// A closed set of actual reasons written by the previous-version keeper. This is a storage
/// cause, not a translated display label or a guess from the age of the artwork.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Why {
    Opened,
    BeforeCropResize,
    BeforeFlatten,
    Restored,
}

impl Why {
    fn note(self) -> &'static str {
        // Retain the original on-disk tokens. Localize their meaning only in the interface.
        match self {
            Why::Opened => "as it was opened",               // i18n: literal — legacy note token
            Why::BeforeCropResize => "before Crop & Resize", // i18n: literal — legacy note token
            Why::BeforeFlatten => "before Flatten",          // i18n: literal — legacy note token
            Why::Restored => "as it was before a restore",   // i18n: literal — legacy note token
        }
    }
}

/// The actual known cause of a kept version. Old, missing or unfamiliar reasons are unknown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreviousVersionCause {
    Opened,
    BeforeCropResize,
    BeforeFlatten,
    BeforeRestore,
    Unknown,
}

/// Retained metadata, separate from availability, file-copy proof and a clock-relative age.
/// A recorded timestamp may be structurally valid but still in the future on this clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PreviousVersionInfo {
    pub kept_ms: Option<u64>,
    pub cause: PreviousVersionCause,
}

/// Same positive epoch/date boundary as the strict earlier-copy note admission.
pub(crate) const MAX_KEPT_MS: u64 = 253_402_300_799_999;

fn valid_kept_ms(ms: u64) -> bool {
    (1..=MAX_KEPT_MS).contains(&ms)
}

impl PreviousVersionInfo {
    /// A usable age only when both the saved date and current clock are valid, and the date
    /// hasn't been pushed into the future. In particular no epoch or saturating-zero fallback.
    pub fn age_at(self, now_ms: Option<u64>) -> Option<u64> {
        let now = now_ms.filter(|ms| valid_kept_ms(*ms))?;
        let kept = self.kept_ms.filter(|ms| valid_kept_ms(*ms))?;
        now.checked_sub(kept)
    }
}

pub(crate) fn kept_note_info(note: &[u8]) -> PreviousVersionInfo {
    let mut lines = note.split(|b| *b == b'\n');
    let kept_ms = lines
        .next()
        .and_then(|line| std::str::from_utf8(line).ok())
        .and_then(|line| line.trim().parse::<u64>().ok())
        .filter(|ms| valid_kept_ms(*ms));
    // The date and cause are independent; a damaged date needn't erase a recognizable
    // keeper token in the next line. Never display arbitrary legacy reason text as a cause.
    let reason = lines.next().and_then(|line| std::str::from_utf8(line).ok()).map(str::trim);
    let cause = match reason {
        Some("as it was opened") => PreviousVersionCause::Opened, // i18n: literal — legacy note token
        Some("before Crop & Resize") => PreviousVersionCause::BeforeCropResize, // i18n: literal — legacy note token
        Some("before Flatten") => PreviousVersionCause::BeforeFlatten, // i18n: literal — legacy note token
        Some("as it was before a restore") => PreviousVersionCause::BeforeRestore, // i18n: literal — legacy note token
        _ => PreviousVersionCause::Unknown,
    };
    PreviousVersionInfo { kept_ms, cause }
}

/// Exact note witness for the reviewed Restore receipt. Different malformed notes must
/// not be collapsed into the same optional date/cause and thereby authorize a later change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct KeptVersion {
    note: Option<Vec<u8>>,
    pub(crate) info: PreviousVersionInfo,
}

/// The kept artwork's actual presence is independent of its optional readable metadata.
pub(crate) fn kept(dir: &Path) -> Option<KeptVersion> {
    let at = dir.join(FOLDER);
    if !at.join(DOCUMENT).is_file() {
        return None;
    }
    let note = fs::read(at.join(NOTE)).ok();
    let info = kept_note_info(note.as_deref().unwrap_or_default());
    Some(KeptVersion { note, info })
}

/// Keeps the artwork in `dir` as its folder holds it now, `why`, in place of the version kept
/// before: whole, or (failing) not at all, the last version left as it was. False if the folder
/// holds no artwork yet (nothing to keep).
pub(crate) fn keep(dir: &Path, why: Why) -> io::Result<bool> {
    keep_checked(dir, why, |_| Ok(()))
}

/// The caller may verify the exact new version before it displaces the old.
/// A failed check leaves the old previous version in its original place.
fn keep_checked(dir: &Path, why: Why, check: impl FnOnce(&Path) -> io::Result<()>) -> io::Result<bool> {
    if !dir.join(DOCUMENT).is_file() {
        return Ok(false);
    }
    let making = dir.join(MAKING);
    // An incomplete prior keep may hold the only old or new version.
    // Refuse before making any new copy; never clean an existing stage
    // to manufacture permission for this keep.
    require_absent_stage(&dir.join(REPLACED))?;
    fs::create_dir(&making)?;
    let owner = crate::gallery::PreviousVersionArea::capture(&making, false)?;
    let made = (|| {
        mirror(dir, &making, true)?;
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
        crate::storage::write(making.join(NOTE), format!("{now}\n{}\n", why.note()))?;
        check(&making)
    })();
    if let Err(e) = made {
        if let Err(cleanup) = owner.discard(&making) {
            log::warn!("leaving uncertain incomplete previous-version stage: {cleanup}");
        }
        return Err(e);
    }
    put_in_place(&making, owner, &dir.join(FOLDER))?;
    Ok(true)
}

/// Lets go of the version kept of the artwork in `dir` (the storage full); whether there was one.
pub(crate) fn forget(dir: &Path) -> bool {
    let at = dir.join(FOLDER);
    at.exists() && fs::remove_dir_all(at).is_ok()
}

/// Open a specific ordinary Reference member, not an arbitrary root
/// filename. Actual absence is distinct from any read or identity refusal.
fn open_reference(path: &Path) -> io::Result<Option<(fs::File, crate::storage::OwnedPath)>> {
    let before = match fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_file() => meta,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
        Ok(_) => return Err(io::Error::other("unavailable previous-version reference file")), // i18n: literal — internal recovery diagnostic
    };
    #[cfg(test)]
    crate::project::recovery_read_hook::reading(path)?;
    #[cfg(unix)]
    let file = {
        use rustix::fs::{Mode, OFlags, open};
        fs::File::from(open(
            path,
            OFlags::RDONLY | OFlags::NONBLOCK | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        )?)
    };
    #[cfg(windows)]
    let file = {
        use std::os::windows::fs::{MetadataExt as _, OpenOptionsExt as _};
        let file = fs::File::options().read(true).custom_flags(0x0020_0000).open(path)?;
        if file.metadata()?.file_attributes() & 0x400 != 0 {
            return Err(io::Error::other("unavailable previous-version reference file")); // i18n: literal — internal recovery diagnostic
        }
        file
    };
    #[cfg(not(any(unix, windows)))]
    let file = fs::File::open(path)?;
    let actual = file.metadata()?;
    if !actual.is_file() || actual.len() != before.len() || actual.modified()? != before.modified()? {
        return Err(io::Error::other("previous-version reference file changed")); // i18n: literal — internal recovery diagnostic
    }
    let owner = crate::storage::OwnedPath::from_open_file(path, &file)?;
    owner.verify()?;
    Ok(Some((file, owner)))
}

fn same_reference_bytes(a: &mut fs::File, b: &mut fs::File) -> io::Result<bool> {
    use std::io::{Read as _, Seek as _};
    let mut remaining = a.metadata()?.len();
    if b.metadata()?.len() != remaining {
        return Ok(false);
    }
    a.rewind()?;
    b.rewind()?;
    let window = remaining.min(64 * 1024) as usize;
    let mut left = vec![0; window];
    let mut right = vec![0; window];
    while remaining != 0 {
        let n = remaining.min(window as u64) as usize;
        let a_bytes = left.get_mut(..n).ok_or(io::ErrorKind::InvalidData)?;
        let b_bytes = right.get_mut(..n).ok_or(io::ErrorKind::InvalidData)?;
        a.read_exact(a_bytes)?;
        b.read_exact(b_bytes)?;
        if a_bytes != b_bytes {
            return Ok(false);
        }
        remaining -= n as u64;
    }
    Ok(a.read(&mut [0])? == 0 && b.read(&mut [0])? == 0)
}

/// A live Reference picture absent from the chosen earlier version. Its
/// actual original and the new kept copy are independent evidence; never
/// remove a live name merely because the staged version omits that name.
struct RetiredReference {
    name: PathBuf,
    source: fs::File,
    owner: crate::storage::OwnedPath,
    copy: Option<fs::File>,
}

impl RetiredReference {
    fn check_copy(&mut self, making: &Path) -> io::Result<()> {
        let Some((mut copy, check)) = open_reference(&making.join(&self.name))? else {
            return Err(io::Error::other("new kept reference copy is unavailable")); // i18n: literal — internal recovery diagnostic
        };
        self.owner.verify()?;
        if !same_reference_bytes(&mut self.source, &mut copy)? {
            return Err(io::Error::other("new kept reference copy differs")); // i18n: literal — internal recovery diagnostic
        }
        check.verify()?;
        self.owner.verify()?;
        self.copy = Some(copy);
        Ok(())
    }

    fn verify_kept(&mut self, kept: &Path) -> io::Result<()> {
        let copy = self.copy.as_mut().ok_or_else(|| io::Error::other("no retained reference copy"))?; // i18n: literal — internal recovery diagnostic
        let check = crate::storage::OwnedPath::from_open_file(&kept.join(&self.name), copy)?;
        self.owner.verify()?;
        check.verify()?;
        if !same_reference_bytes(&mut self.source, copy)? {
            return Err(io::Error::other("new kept reference copy differs")); // i18n: literal — internal recovery diagnostic
        }
        check.verify()?;
        self.owner.verify()
    }
}

fn reference_retirements(dir: &Path, restoring: &Path) -> io::Result<Vec<RetiredReference>> {
    use crate::reference_window::{MOST_REFERENCE_WINDOWS, REFERENCE_PICTURE, more_picture};
    let names = std::iter::once(REFERENCE_PICTURE.to_owned()).chain((0..MOST_REFERENCE_WINDOWS - 1).map(more_picture));
    let mut out = Vec::new();
    for name in names {
        let name = PathBuf::from(name);
        match fs::symlink_metadata(restoring.join(&name)) {
            Ok(meta) if meta.file_type().is_file() => continue,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
            Ok(_) => return Err(io::Error::other("earlier reference is not a regular file")), // i18n: literal — internal recovery diagnostic
        }
        if let Some((source, owner)) = open_reference(&dir.join(&name))? {
            out.push(RetiredReference { name, source, owner, copy: None });
        }
    }
    Ok(out)
}

/// Puts the kept version of the artwork in `dir` back, keeping the version it replaces in its
/// place (a restore undone by restoring again). The artwork mustn't be open. False if no version
/// is kept.
pub(crate) fn restore(dir: &Path) -> io::Result<bool> {
    let kept_at = dir.join(FOLDER);
    if !kept_at.join(DOCUMENT).is_file() {
        return Ok(false);
    }
    // the kept version staged beside the artwork first: keeping the one it replaces takes its place
    let restoring = dir.join(RESTORING);
    // A prior interrupted restore can be the only retained earlier
    // evidence after its keep succeeded. Never erase it on a blind retry.
    fs::create_dir(&restoring)?;
    if let Err(e) = mirror(&kept_at, &restoring, false) {
        let _ = fs::remove_dir_all(&restoring);
        return Err(e);
    }
    let mut retirements = match reference_retirements(dir, &restoring) {
        Ok(retirements) => retirements,
        Err(e) => {
            let _ = fs::remove_dir_all(&restoring);
            return Err(e);
        }
    };
    let kept = keep_checked(dir, Why::Restored, |making| {
        for reference in &mut retirements {
            reference.check_copy(making)?;
        }
        Ok(())
    });
    match kept {
        Ok(true) => {}
        Ok(false) => {
            let _ = fs::remove_dir_all(&restoring);
            return Err(io::Error::other("current artwork disappeared during restore")); // i18n: literal — internal recovery diagnostic
        }
        Err(e) => {
            let _ = fs::remove_dir_all(&restoring);
            return Err(e);
        }
    }
    // The old current version is now the kept one; the selected earlier
    // artwork exists independently in the restoring stage. Exercise this
    // actual interruption boundary before any of its live files change.
    crate::project::cut_short::step();
    // The displaced version is now kept. Retire only the exact live
    // Reference members it holds independently and that the earlier
    // version does not have. Do this before the restored document marker.
    // On any later refusal leave the staged earlier version recoverable.
    for reference in &mut retirements {
        reference.verify_kept(&kept_at)?;
    }
    for reference in retirements {
        reference.owner.remove()?;
    }
    let _ = fs::remove_file(restoring.join(NOTE));
    // its files moved into place, the document last (an artwork whose document is there is whole)
    let mut files = Vec::new();
    list_files(&restoring, Path::new(""), &mut files)?;
    let document = Path::new(DOCUMENT);
    files.sort_by_key(|f| f.as_path() == document);
    for file in &files {
        let to = dir.join(file);
        if let Some(parent) = to.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::rename(restoring.join(file), &to)?;
    }
    // the layers' files the restored version has no use for go (those of layers added since)
    let layers = dir.join("layers");
    if let Ok(entries) = fs::read_dir(&layers) {
        for entry in entries.flatten() {
            let name = PathBuf::from("layers").join(entry.file_name());
            if entry.path().is_file() && !files.contains(&name) && !left_out(&entry.file_name().to_string_lossy()) {
                let _ = fs::remove_file(entry.path());
            }
        }
    }
    let _ = fs::remove_dir_all(&restoring);
    Ok(true)
}

/// Every file under `from` (but those [`left_out`] at its top, if `top`, and what a save left
/// beside its place anywhere) into `to` at the same place: a layer's picture linked where the
/// storage can (see [`linked`]), any other copied.
fn mirror(from: &Path, to: &Path, top: bool) -> io::Result<()> {
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if (top && left_out(&name)) || name.ends_with(".tmp") {
            continue;
        }
        let (source, target) = (entry.path(), to.join(&name));
        if entry.file_type()?.is_dir() {
            fs::create_dir_all(&target)?;
            mirror(&source, &target, false)?;
        } else if !linked(&source) || fs::hard_link(&source, &target).is_err() {
            fs::copy(&source, &target).map_err(crate::storage::noted)?;
        }
    }
    Ok(())
}

/// Whether the artwork's file at `path` is kept by a link to it: a layer's picture (`layers/
/// <id>.png`), which every save writes beside its place and renames over the old (see
/// `project.rs`).
fn linked(path: &Path) -> bool {
    let in_layers = path.parent().and_then(Path::file_name).is_some_and(|p| p == "layers");
    in_layers && path.extension().is_some_and(|e| e == "png" || e == "outside" || e == crate::board::PICTURE)
}

/// The files under `dir` (as paths from it, `at` the folder looked in so far), into `files`.
fn list_files(dir: &Path, at: &Path, files: &mut Vec<PathBuf>) -> io::Result<()> {
    for entry in fs::read_dir(dir.join(at))? {
        let entry = entry?;
        let path = at.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            list_files(dir, &path, files)?;
        } else {
            files.push(path);
        }
    }
    Ok(())
}

fn require_absent_stage(path: &Path) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
        Ok(_) => Err(io::Error::new(io::ErrorKind::AlreadyExists, "unresolved previous-version keeper stage")), // i18n: literal — internal recovery diagnostic
    }
}

#[cfg(test)]
#[derive(Clone, Copy)]
enum AfterRetire {
    Interrupt,
    OccupyDestination,
}

#[cfg(test)]
std::thread_local! {
    // Separate from cut_short::step: Restore has its own interruption
    // ordinal immediately after a complete keep (see restore).
    static KEEP_AFTER_RETIRE: std::cell::Cell<Option<AfterRetire>> = const { std::cell::Cell::new(None) };
}

/// The exact newly made version goes into the absent final name. Only a
/// complete successful publication authorizes retiring its old version.
fn put_in_place(made: &Path, owner: crate::gallery::PreviousVersionArea, place: &Path) -> io::Result<()> {
    let replaced = place.with_file_name(REPLACED);
    require_absent_stage(&replaced)?;
    let retired = match fs::symlink_metadata(place) {
        Ok(_) => Some(crate::gallery::PreviousVersionArea::capture(place, true)?),
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => return Err(e),
    };
    if let Some(retired) = &retired {
        retired.move_exclusive(place, &replaced)?;
        #[cfg(test)]
        match KEEP_AFTER_RETIRE.with(|action| action.take()) {
            Some(AfterRetire::Interrupt) => std::panic::resume_unwind(Box::new(crate::project::cut_short::Ended)),
            Some(AfterRetire::OccupyDestination) => {
                fs::create_dir(place)?;
                fs::write(place.join("foreign"), b"foreign publication destination")?; // i18n: literal — native fixture
            }
            None => {}
        }
    }
    if let Err(e) = owner.move_exclusive(made, place) {
        // A rollback is only an exclusive move of our actual old version.
        // If either publication or rollback refused, preserve both stages
        // for explicit reconciliation; no unconditional subtree cleanup.
        if let Some(retired) = &retired
            && let Err(rollback) = retired.move_exclusive(&replaced, place)
        {
            log::warn!("leaving displaced previous-version stage after rollback refusal: {rollback}");
        }
        return Err(e);
    }
    if let Some(retired) = retired
        && let Err(e) = retired.discard(&replaced)
    {
        log::warn!("leaving unverified retired previous-version stage: {e}");
    }
    Ok(())
}

/// A previous-version operation may have been interrupted at any of
/// these names. Its document can be the sole name of an undo index in
/// the artwork's shared history folder. Treat every existing leaf and
/// any indeterminate observation as unresolved; never inspect or prune
/// a stage to derive authority to release history here.
pub(crate) fn unresolved_version_stages(dir: &Path) -> io::Result<bool> {
    for name in [MAKING, REPLACED, RESTORING] {
        match fs::symlink_metadata(dir.join(name)) {
            Ok(_) => return Ok(true),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
    }
    Ok(false)
}

/// Whether the folder named `name`, in an artwork's folder, is a kept version or one being made
/// (not an artwork of its own, whatever it holds).
pub(crate) fn is_version_folder(name: &str) -> bool {
    name == FOLDER || name.starts_with("previous.")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("procraft-previous-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("layers")).unwrap();
        dir
    }

    fn write(dir: &Path, name: &str, text: &str) {
        let path = dir.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn read(dir: &Path, name: &str) -> Option<String> {
        fs::read_to_string(dir.join(name)).ok()
    }

    #[test]
    fn interrupted_previous_keep_retains_both_stages_on_retry_and_allows_explicit_recovery() {
        use std::panic::{AssertUnwindSafe, catch_unwind};
        let root = folder("interrupted-keeper-gallery");
        let gallery = crate::gallery::ArtworkStore::open(root.to_string_lossy().into_owned());
        let dir = PathBuf::from(gallery.new_folder(None));
        let text = || dir.to_string_lossy().into_owned();
        let marker = dir.join(DOCUMENT);
        let previous = dir.join(FOLDER);
        let making = dir.join(MAKING);
        let replaced = dir.join(REPLACED);

        let a = crate::CanvasSession::new(16, 16);
        assert!(a.set_name("Earlier A".to_owned())); // i18n: literal — native fixture title
        a.save(text()).unwrap();
        drop(a);
        let a_document = fs::read(&marker).unwrap();
        let b = crate::CanvasSession::open(text()).unwrap();
        assert!(b.set_name("Saved B".to_owned())); // i18n: literal — native fixture title
        b.save(text()).unwrap();
        drop(b);
        let b_document = fs::read(&marker).unwrap();
        let a_note = fs::read(previous.join(NOTE)).unwrap();
        assert_eq!(fs::read(previous.join(DOCUMENT)).unwrap(), a_document);
        assert_ne!(a_document, b_document);

        // The actual next artwork save is interrupted in keep, just
        // after moving old A out of previous and before publishing B.
        let c = crate::CanvasSession::open(text()).unwrap();
        assert!(c.set_name("Pending C".to_owned())); // i18n: literal — native fixture title
        KEEP_AFTER_RETIRE.with(|action| action.set(Some(AfterRetire::Interrupt)));
        let interrupted = catch_unwind(AssertUnwindSafe(|| c.save(text())));
        KEEP_AFTER_RETIRE.with(|action| action.set(None));
        assert!(interrupted.err().is_some_and(|e| e.is::<crate::project::cut_short::Ended>()));
        drop(c);
        assert!(!previous.exists());
        assert_eq!(fs::read(replaced.join(DOCUMENT)).unwrap(), a_document);
        assert_eq!(fs::read(replaced.join(NOTE)).unwrap(), a_note);
        assert_eq!(fs::read(making.join(DOCUMENT)).unwrap(), b_document);
        assert_eq!(fs::read(&marker).unwrap(), b_document);
        let b_note = fs::read(making.join(NOTE)).unwrap();

        // Restart Gallery and try the same legitimate artwork save again.
        // Previous keeping refuses the two ambiguous stages, but the
        // existing policy still saves the current artwork (R147 retains
        // shared history until explicit recovery).
        drop(gallery);
        let restarted = crate::gallery::ArtworkStore::open(root.to_string_lossy().into_owned());
        assert!(keep(&dir, Why::Opened).is_err());
        let c = crate::CanvasSession::open(text()).unwrap();
        assert!(c.set_name("Saved C".to_owned())); // i18n: literal — native fixture title
        c.save(text()).unwrap();
        drop(c);
        let c_document = fs::read(&marker).unwrap();
        assert_ne!(b_document, c_document);
        assert!(!previous.exists());
        assert_eq!(fs::read(replaced.join(DOCUMENT)).unwrap(), a_document);
        assert_eq!(fs::read(replaced.join(NOTE)).unwrap(), a_note);
        assert_eq!(fs::read(making.join(DOCUMENT)).unwrap(), b_document);
        assert_eq!(fs::read(making.join(NOTE)).unwrap(), b_note);

        // Synthetic explicit recovery: preserve the separate B candidate,
        // then re-admit exact A to previous. Ordinary restore and its undo
        // again work without automatic overwrite or removal of either stage.
        let retained = dir.join("previous.retained-test");
        fs::rename(&making, &retained).unwrap();
        fs::rename(&replaced, &previous).unwrap();
        assert!(restarted.restore_previous_version(text()));
        assert_eq!(fs::read(&marker).unwrap(), a_document);
        assert!(restarted.restore_previous_version(text()));
        assert_eq!(fs::read(&marker).unwrap(), c_document);
        assert_eq!(fs::read(retained.join(DOCUMENT)).unwrap(), b_document);
        assert_eq!(fs::read(retained.join(NOTE)).unwrap(), b_note);
        drop(restarted);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn previous_keeper_refuses_each_preexisting_stage_before_writing() {
        let dir = folder("keeper-preexisting-stage");
        write(&dir, DOCUMENT, "old document"); // i18n: literal — native fixture
        assert!(keep(&dir, Why::Opened).unwrap());
        let previous = dir.join(FOLDER);
        let marker = fs::read(previous.join(DOCUMENT)).unwrap();
        let note = fs::read(previous.join(NOTE)).unwrap();
        write(&dir, DOCUMENT, "new document"); // i18n: literal — native fixture
        for stage in [MAKING, REPLACED] {
            let path = dir.join(stage);
            fs::create_dir(&path).unwrap();
            let evidence = path.join("unrelated");
            fs::write(&evidence, b"preexisting recovery evidence").unwrap(); // i18n: literal — native fixture
            assert_eq!(keep(&dir, Why::Opened).unwrap_err().kind(), io::ErrorKind::AlreadyExists);
            assert_eq!(fs::read(&evidence).unwrap(), b"preexisting recovery evidence");
            assert_eq!(fs::read(previous.join(DOCUMENT)).unwrap(), marker);
            assert_eq!(fs::read(previous.join(NOTE)).unwrap(), note);
            fs::remove_dir_all(path).unwrap();
        }
        assert!(keep(&dir, Why::Opened).unwrap());
        assert_eq!(read(&previous, DOCUMENT).as_deref(), Some("new document")); // i18n: literal — native fixture
        assert!(!dir.join(MAKING).exists() && !dir.join(REPLACED).exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn previous_keeper_late_destination_collision_preserves_exact_old_and_new_candidates() {
        let dir = folder("keeper-late-collision");
        write(&dir, DOCUMENT, "old document"); // i18n: literal — native fixture
        assert!(keep(&dir, Why::Opened).unwrap());
        let previous = dir.join(FOLDER);
        let old = fs::read(previous.join(DOCUMENT)).unwrap();
        let old_note = fs::read(previous.join(NOTE)).unwrap();
        write(&dir, DOCUMENT, "new document"); // i18n: literal — native fixture
        let new = fs::read(dir.join(DOCUMENT)).unwrap();
        KEEP_AFTER_RETIRE.with(|action| action.set(Some(AfterRetire::OccupyDestination)));
        assert!(keep(&dir, Why::Opened).is_err());
        assert_eq!(fs::read(previous.join("foreign")).unwrap(), b"foreign publication destination");
        assert_eq!(fs::read(dir.join(REPLACED).join(DOCUMENT)).unwrap(), old);
        assert_eq!(fs::read(dir.join(REPLACED).join(NOTE)).unwrap(), old_note);
        assert_eq!(fs::read(dir.join(MAKING).join(DOCUMENT)).unwrap(), new);
        assert_eq!(fs::read(dir.join(DOCUMENT)).unwrap(), new);
        assert!(keep(&dir, Why::Opened).is_err());
        assert_eq!(fs::read(previous.join("foreign")).unwrap(), b"foreign publication destination");
        assert_eq!(fs::read(dir.join(REPLACED).join(DOCUMENT)).unwrap(), old);
        assert_eq!(fs::read(dir.join(MAKING).join(DOCUMENT)).unwrap(), new);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn unresolved_version_stage_presence_is_never_empty_dependency_authority() {
        let dir = folder("unresolved-version-stage");
        assert!(!unresolved_version_stages(&dir).unwrap());
        for name in [MAKING, REPLACED, RESTORING] {
            let stage = dir.join(name);
            fs::create_dir(&stage).unwrap();
            assert!(unresolved_version_stages(&dir).unwrap());
            fs::remove_dir(&stage).unwrap();
            fs::write(&stage, b"unverified non-directory recovery evidence").unwrap(); // i18n: literal — native fixture
            assert!(unresolved_version_stages(&dir).unwrap());
            fs::remove_file(stage).unwrap();
            assert!(!unresolved_version_stages(&dir).unwrap());
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn kept_version_typed_causes_and_independent_optional_date_preserve_legacy_note_tokens() {
        let dir = folder("typed-note");
        write(&dir, DOCUMENT, "saved artwork");
        let note = dir.join(FOLDER).join(NOTE);
        for (why, cause, token) in [
            (Why::Opened, PreviousVersionCause::Opened, "as it was opened"),
            (Why::BeforeCropResize, PreviousVersionCause::BeforeCropResize, "before Crop & Resize"),
            (Why::BeforeFlatten, PreviousVersionCause::BeforeFlatten, "before Flatten"),
            (Why::Restored, PreviousVersionCause::BeforeRestore, "as it was before a restore"),
        ] {
            assert!(keep(&dir, why).unwrap());
            let version = kept(&dir).unwrap();
            assert_eq!(version.info.cause, cause);
            assert!(version.info.kept_ms.is_some(), "actual keeper supplied its current time");
            assert_eq!(fs::read_to_string(&note).unwrap().lines().nth(1), Some(token));
        }

        // The artwork remains available to Restore even if its date is not known.
        for text in [
            "not a date\nbefore Flatten\n",
            "0\nbefore Flatten\n",
            "\nbefore Flatten\n",
            "-1\nbefore Flatten\n",
            "253402300800000\nbefore Flatten\n",
            "18446744073709551616\nbefore Flatten\n",
        ] {
            fs::write(&note, text).unwrap();
            assert_eq!(
                kept(&dir).unwrap().info,
                PreviousVersionInfo { kept_ms: None, cause: PreviousVersionCause::BeforeFlatten }
            );
        }
        fs::write(&note, b"\xff\nbefore Flatten\n").unwrap();
        assert_eq!(
            kept(&dir).unwrap().info,
            PreviousVersionInfo { kept_ms: None, cause: PreviousVersionCause::BeforeFlatten }
        );

        // Malformed date/unknown cause can have the same presentation, but remain different
        // note witnesses for an already-reviewed in-place Restore.
        fs::write(&note, b"broken\nsomething new\n").unwrap();
        let first = kept(&dir).unwrap();
        fs::write(&note, b"also broken\nanother unfamiliar cause\n").unwrap();
        let second = kept(&dir).unwrap();
        assert_eq!(first.info, second.info);
        assert_ne!(first, second);
        assert_eq!(second.info, PreviousVersionInfo { kept_ms: None, cause: PreviousVersionCause::Unknown });
        fs::remove_file(&note).unwrap();
        let missing = kept(&dir).unwrap();
        assert_eq!(missing.info, second.info);
        assert_ne!(missing, second);

        fs::write(&note, b"123\nunrecognized old cause\n").unwrap();
        assert_eq!(
            kept(&dir).unwrap().info,
            PreviousVersionInfo { kept_ms: Some(123), cause: PreviousVersionCause::Unknown }
        );
        fs::write(&note, b"1\r\nas it was opened\r\n").unwrap();
        assert_eq!(
            kept(&dir).unwrap().info,
            PreviousVersionInfo { kept_ms: Some(1), cause: PreviousVersionCause::Opened }
        );
        fs::write(&note, format!("{MAX_KEPT_MS}\nbefore Crop & Resize\n")).unwrap();
        let boundary = kept(&dir).unwrap().info;
        assert_eq!(boundary.kept_ms, Some(MAX_KEPT_MS));
        assert_eq!(boundary.age_at(Some(MAX_KEPT_MS)), Some(0));
        assert_eq!(boundary.age_at(Some(MAX_KEPT_MS - 1)), None, "future time is not just now");
        assert_eq!(boundary.age_at(Some(MAX_KEPT_MS + 1)), None, "current time out of range");
        assert_eq!(boundary.age_at(None), None);
        assert_eq!(
            PreviousVersionInfo { kept_ms: Some(1), cause: PreviousVersionCause::Opened }.age_at(Some(MAX_KEPT_MS)),
            Some(MAX_KEPT_MS - 1)
        );
        fs::remove_file(dir.join(FOLDER).join(DOCUMENT)).unwrap();
        assert!(kept(&dir).is_none(), "a note isn't an artwork");
        fs::remove_dir_all(dir).unwrap();
    }

    /// The version kept as the folder held it, files the save then writes again kept as they were
    /// (linked files keep the old contents once a save puts a new file in their place); restored,
    /// it is the artwork again, every file as kept, a layer added since gone, and the version it
    /// replaced kept in its place, so restoring again undoes the restore. The time-lapse and what
    /// a save left beside its place are no part of a version.
    #[test]
    fn a_kept_version_comes_back_whole_and_the_one_it_replaced_is_kept() {
        let dir = folder("kept");
        assert!(!keep(&dir, Why::Opened).unwrap(), "nothing to keep before a first save");
        write(&dir, DOCUMENT, "doc 1");
        write(&dir, "thumbnail.png", "thumb 1");
        write(&dir, "layers/1.png", "layer 1, first");
        write(&dir, "layers/2.png", "layer 2, first");
        write(&dir, "timelapse/1.jpg", "frame");
        write(&dir, "layers/1.png.7.tmp", "staged");
        assert!(keep(&dir, Why::Opened).unwrap());
        assert_eq!(kept(&dir).map(|k| k.info.cause), Some(PreviousVersionCause::Opened));
        assert!(!dir.join(FOLDER).join("timelapse").exists());
        assert!(!dir.join(FOLDER).join("layers/1.png.7.tmp").exists());
        // a save: new files put in place as a save does (written beside, renamed over), a layer added
        for (name, text) in [("layers/1.png", "layer 1, garbage"), (DOCUMENT, "doc 2"), ("layers/3.png", "layer 3")] {
            write(&dir, &format!("{name}.9.tmp"), text);
            fs::rename(dir.join(format!("{name}.9.tmp")), dir.join(name)).unwrap();
        }
        assert_eq!(read(&dir.join(FOLDER), "layers/1.png").as_deref(), Some("layer 1, first"));
        assert!(restore(&dir).unwrap());
        assert_eq!(read(&dir, DOCUMENT).as_deref(), Some("doc 1"));
        assert_eq!(read(&dir, "layers/1.png").as_deref(), Some("layer 1, first"));
        assert_eq!(read(&dir, "layers/2.png").as_deref(), Some("layer 2, first"));
        assert_eq!(read(&dir, "thumbnail.png").as_deref(), Some("thumb 1"));
        assert_eq!(read(&dir, "layers/3.png"), None, "a layer added since goes");
        assert_eq!(read(&dir, "timelapse/1.jpg").as_deref(), Some("frame"), "the time-lapse stays");
        assert_eq!(read(&dir, NOTE), None);
        assert!(!dir.join(RESTORING).exists() && !dir.join(MAKING).exists() && !dir.join(REPLACED).exists());
        // the version it replaced kept: restored again, the restore is undone
        assert_eq!(kept(&dir).map(|k| k.info.cause), Some(PreviousVersionCause::BeforeRestore));
        assert!(restore(&dir).unwrap());
        assert_eq!(read(&dir, DOCUMENT).as_deref(), Some("doc 2"));
        assert_eq!(read(&dir, "layers/1.png").as_deref(), Some("layer 1, garbage"));
        assert_eq!(read(&dir, "layers/3.png").as_deref(), Some("layer 3"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn previous_reference_removal_refuses_unavailable_source_and_existing_restore_evidence() {
        use crate::project::recovery_read_hook::with_error;
        let dir = folder("reference-retirement");
        write(&dir, DOCUMENT, "before picture");
        assert!(keep(&dir, Why::Opened).unwrap());
        write(&dir, DOCUMENT, "after picture");
        let reference = dir.join(crate::reference_window::REFERENCE_PICTURE);
        fs::write(&reference, b"exact newer reference bytes").unwrap(); // i18n: literal — native fixture
        let unrelated = dir.join("unrelated.txt");
        fs::write(&unrelated, b"unrelated root file").unwrap(); // i18n: literal — native fixture

        // A real source read refusal cannot authorize deleting the reference
        // or replacing the previous version, even when its marker is absent.
        assert!(with_error(&reference, 0, io::ErrorKind::PermissionDenied, || restore(&dir)).is_err());
        assert_eq!(read(&dir, DOCUMENT).as_deref(), Some("after picture")); // i18n: literal — native fixture
        assert_eq!(read(&dir.join(FOLDER), DOCUMENT).as_deref(), Some("before picture")); // i18n: literal — native fixture
        assert_eq!(fs::read(&reference).unwrap(), b"exact newer reference bytes");
        assert!(!dir.join(RESTORING).exists());

        // A previously interrupted restore's staged evidence is never
        // removed to make room for an unreviewed fresh attempt.
        let prior_stage = dir.join(RESTORING);
        fs::create_dir(&prior_stage).unwrap();
        let evidence = prior_stage.join("retained-evidence");
        fs::write(&evidence, b"other restore evidence").unwrap(); // i18n: literal — native fixture
        assert!(restore(&dir).is_err());
        assert_eq!(fs::read(&evidence).unwrap(), b"other restore evidence");
        assert_eq!(fs::read(&reference).unwrap(), b"exact newer reference bytes");
        fs::remove_dir_all(&prior_stage).unwrap();

        assert!(restore(&dir).unwrap());
        assert!(!reference.exists());
        assert_eq!(
            fs::read(dir.join(FOLDER).join(crate::reference_window::REFERENCE_PICTURE)).unwrap(),
            b"exact newer reference bytes"
        );
        assert_eq!(fs::read(&unrelated).unwrap(), b"unrelated root file");
        assert!(restore(&dir).unwrap());
        assert_eq!(fs::read(&reference).unwrap(), b"exact newer reference bytes");
        assert_eq!(fs::read(&unrelated).unwrap(), b"unrelated root file");
        fs::remove_dir_all(dir).unwrap();
    }

    /// One version kept, the newest: a new one takes the old one's place, whole; with no version
    /// kept there is nothing to restore and nothing changes.
    #[test]
    fn one_version_is_kept_the_newest() {
        let dir = folder("newest");
        assert!(!restore(&dir).unwrap(), "nothing kept, nothing restored");
        write(&dir, DOCUMENT, "doc 1");
        assert!(keep(&dir, Why::Opened).unwrap());
        write(&dir, DOCUMENT, "doc 2");
        assert!(keep(&dir, Why::BeforeCropResize).unwrap());
        assert_eq!(read(&dir.join(FOLDER), DOCUMENT).as_deref(), Some("doc 2"));
        assert_eq!(kept(&dir).map(|k| k.info.cause), Some(PreviousVersionCause::BeforeCropResize));
        assert!(kept(&dir).and_then(|k| k.info.kept_ms).is_some(), "when it was kept");
        let entries: Vec<String> =
            fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        assert_eq!(entries.iter().filter(|n| is_version_folder(n)).count(), 1, "{entries:?}");
        // let go (the storage full): none kept, nothing to restore
        assert!(forget(&dir));
        assert!(kept(&dir).is_none() && !forget(&dir));
        assert!(!restore(&dir).unwrap());
        let _ = fs::remove_dir_all(&dir);
    }

    /// A keep that can't be made (its folder's place taken by a file) leaves the version kept
    /// before as it was, and nothing made half beside it.
    #[test]
    fn a_keep_that_fails_leaves_the_last_version_as_it_was() {
        let dir = folder("fails");
        write(&dir, DOCUMENT, "doc 1");
        assert!(keep(&dir, Why::Opened).unwrap());
        write(&dir, DOCUMENT, "doc 2");
        // the place a version is made in taken by a file that can't go
        let blocker = dir.join(MAKING);
        fs::write(&blocker, "in the way").unwrap();
        assert!(keep(&dir, Why::BeforeFlatten).is_err());
        assert_eq!(read(&dir.join(FOLDER), DOCUMENT).as_deref(), Some("doc 1"));
        let _ = fs::remove_dir_all(&dir);
    }
}
