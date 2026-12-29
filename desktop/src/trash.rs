//! Artworks and stacks deleted in the gallery go to the system's own trash (the Recycle Bin on
//! Windows, the Trash on a Mac, the desktop's trash on Linux), not erased: one deleted by mistake,
//! or deleted because it looked lost (Discord, 12-02: an artwork whose layers a GPU had filled with
//! garbage, deleted, gone for good though an earlier version of it was still on the disk), comes
//! back from there. The gallery's Delete asks saying where they go ([`DELETED_GO`]).
//! Nothing is erased unasked: what the trash doesn't take is tried again while something still uses
//! its files ([`Deletes`]), then stays, and the gallery asks whether to erase it for good
//! ([`for_good`], [`erase`]). Where the system asked that itself and was told no, it stays too.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use menrva_core::{tr, trf};

/// How the gallery's Delete question ends: where deleted artworks go, by the name the system's
/// trash goes by (in place of the tablets' "This can't be undone.").
#[cfg(windows)]
pub const DELETED_GO: &str =
    menrva_core::message!("Deleted artworks go to the Recycle Bin, where you can get them back.");
#[cfg(target_os = "macos")]
pub const DELETED_GO: &str = menrva_core::message!("Deleted artworks go to the Trash, where you can get them back.");
#[cfg(all(unix, not(target_os = "macos")))]
pub const DELETED_GO: &str = menrva_core::message!("Deleted artworks go to the trash, where you can get them back.");

/// Why something didn't go to the trash.
#[derive(Debug, PartialEq, Eq)]
pub enum Refused {
    /// The user, asked whether to erase it for good, said no (or it was left for want of an answer).
    #[cfg_attr(not(windows), allow(dead_code))]
    Kept,
    /// The trash can't take it.
    CantTake(String),
}

impl From<&str> for Refused {
    fn from(why: &str) -> Self {
        Refused::CantTake(why.to_owned())
    }
}

/// How something is put in the trash: [`to_trash`], or a test's.
pub type ToTrash = Box<dyn FnMut(&Path) -> Result<(), Refused>>;

/// What the trash didn't take is tried again this often, for this long after the app itself last had
/// its files in hand. Only Windows holds on to a folder whose files are open; elsewhere a no is a no.
const AGAIN: Duration = Duration::from_millis(150);
const TRY_FOR: Duration = Duration::from_millis(if cfg!(windows) { 1500 } else { 0 });
/// The longest the app's own work with the files is waited for.
const HELD_AT_MOST: Duration = Duration::from_secs(20);

/// A failed authorization is not a failed trash operation. Never offer irreversible deletion
/// for a replaced/unverifiable path or a newly opened artwork.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blocked {
    Busy,
    Changed,
}

#[derive(Default)]
pub struct DeleteBlocks {
    pub busy: bool,
    pub changed: bool,
}

impl DeleteBlocks {
    fn note(&mut self, why: Blocked) {
        match why {
            Blocked::Busy => self.busy = true,
            Blocked::Changed => self.changed = true,
        }
    }
}

type DirectoryKey = (u64, [u8; 16]);

fn real_directory(path: &Path) -> std::io::Result<()> {
    let meta = std::fs::symlink_metadata(path)?;
    if !meta.file_type().is_dir() {
        return Err(std::io::Error::other("deletion target is not a real directory"));
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt as _;
        use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
            return Err(std::io::Error::other("deletion target is a reparse point"));
        }
    }
    Ok(())
}

#[cfg(unix)]
fn open_directory(path: &Path) -> std::io::Result<std::fs::File> {
    std::fs::File::open(path)
}

#[cfg(windows)]
fn open_directory(path: &Path) -> std::io::Result<std::fs::File> {
    use std::os::windows::fs::OpenOptionsExt as _;
    use windows::Win32::Storage::FileSystem::{
        FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE,
        FILE_SHARE_READ, FILE_SHARE_WRITE,
    };
    // Metadata-only handle with delete sharing: do not create a refusal by holding a read-data
    // handle while the Recycle Bin moves the directory.
    std::fs::File::options()
        .access_mode(FILE_READ_ATTRIBUTES.0)
        .share_mode(FILE_SHARE_READ.0 | FILE_SHARE_WRITE.0 | FILE_SHARE_DELETE.0)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0 | FILE_FLAG_OPEN_REPARSE_POINT.0)
        .open(path)
}

#[cfg(unix)]
fn key_of(file: &std::fs::File) -> std::io::Result<DirectoryKey> {
    use std::os::unix::fs::MetadataExt as _;
    let meta = file.metadata()?;
    if !meta.is_dir() || meta.ino() == 0 {
        return Err(std::io::Error::other("directory identity is unavailable"));
    }
    Ok((meta.dev(), u128::from(meta.ino()).to_le_bytes()))
}

#[cfg(windows)]
#[allow(unsafe_code)]
fn key_of(file: &std::fs::File) -> std::io::Result<DirectoryKey> {
    use std::os::windows::io::AsRawHandle as _;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Storage::FileSystem::{FILE_ID_INFO, FileIdInfo, GetFileInformationByHandleEx};
    if !file.metadata()?.is_dir() {
        return Err(std::io::Error::other("deletion handle is not a directory"));
    }
    let mut id = FILE_ID_INFO::default();
    // SAFETY: File owns a live handle; id is initialized, writable, and its exact size is passed.
    unsafe {
        GetFileInformationByHandleEx(
            HANDLE(file.as_raw_handle()),
            FileIdInfo,
            (&mut id as *mut FILE_ID_INFO).cast(),
            std::mem::size_of::<FILE_ID_INFO>() as u32,
        )
    }
    .map_err(|e| std::io::Error::other(e.to_string()))?;
    if id.FileId.Identifier == [0; 16] {
        return Err(std::io::Error::other("directory identity is unavailable"));
    }
    Ok((id.VolumeSerialNumber, id.FileId.Identifier))
}

#[derive(Debug)]
struct DirectoryPin {
    path: PathBuf,
    key: DirectoryKey,
    // Keep the original inode/file object alive so its identifier cannot be recycled while
    // this approval waits for another frame or the separate permanent-delete question.
    _file: std::fs::File,
}

impl DirectoryPin {
    fn capture(path: &Path) -> std::io::Result<Self> {
        real_directory(path)?;
        let file = open_directory(path)?;
        let key = key_of(&file)?;
        let pin = Self { path: path.to_path_buf(), key, _file: file };
        pin.verify()?;
        Ok(pin)
    }

    fn verify(&self) -> std::io::Result<()> {
        real_directory(&self.path)?;
        if key_of(&open_directory(&self.path)?)? != self.key {
            return Err(std::io::Error::other("deletion folder changed"));
        }
        Ok(())
    }
}

fn marker(path: &Path, name: &str) -> std::io::Result<bool> {
    match std::fs::symlink_metadata(path.join(name)) {
        Ok(m) if m.file_type().is_file() => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Ok(_) => Err(std::io::Error::other("deletion marker is not a regular file")),
        Err(e) => Err(e),
    }
}

fn item_kind(path: &Path, stack: bool) -> std::io::Result<()> {
    if marker(path, "stack.json")? != stack || marker(path, "artwork.json")? == stack {
        return Err(std::io::Error::other("deletion item kind changed"));
    }
    if marker(path, "making.run")? || marker(path, "import.run")? {
        return Err(std::io::Error::other("deletion target is still being made"));
    }
    Ok(())
}

/// Include all physical stack children, not just the readable thumbnails. An incomplete
/// enumeration or link is not a proof of the approved stack membership.
fn stack_entries(path: &Path) -> std::io::Result<(Vec<PathBuf>, Vec<PathBuf>)> {
    let mut dirs = Vec::new();
    let mut files = Vec::new();
    for entry in std::fs::read_dir(path)? {
        let entry = entry?;
        if entry.file_name().to_str().is_none() {
            return Err(std::io::Error::other("unidentifiable stack member"));
        }
        let kind = entry.file_type()?;
        if kind.is_dir() {
            real_directory(&entry.path())?;
            dirs.push(entry.path());
        } else if kind.is_file() {
            files.push(entry.path());
        } else {
            return Err(std::io::Error::other("linked or unidentifiable stack member"));
        }
    }
    dirs.sort();
    files.sort();
    Ok((dirs, files))
}

#[derive(Debug)]
struct DeleteOwner {
    root: DirectoryPin,
    parent: Option<DirectoryPin>,
    target: DirectoryPin,
    stack: bool,
    members: Vec<DirectoryPin>,
    stack_files: Vec<PathBuf>,
}

fn deletion_parent<'a>(root: &Path, dir: &'a Path, stack: bool) -> std::io::Result<Option<&'a Path>> {
    use std::path::Component::Normal;
    let relative = dir.strip_prefix(root).map_err(std::io::Error::other)?;
    let mut parts = relative.components();
    let nested = match (parts.next(), parts.next(), parts.next()) {
        (Some(Normal(_)), None, None) if dir.parent() == Some(root) => false,
        (Some(Normal(_)), Some(Normal(_)), None) if !stack => true,
        _ => return Err(std::io::Error::other("deletion target is not a local Gallery item")),
    };
    Ok(if nested { Some(dir.parent().ok_or_else(|| std::io::Error::other("missing deletion parent"))?) } else { None })
}

fn deletion_location(
    root: &Path,
    dir: &Path,
    stack: bool,
) -> std::io::Result<(DirectoryPin, Option<DirectoryPin>, DirectoryPin)> {
    let parent_path = deletion_parent(root, dir, stack)?;
    let root = DirectoryPin::capture(root)?;
    let parent = if let Some(path) = parent_path {
        let parent = DirectoryPin::capture(path)?;
        item_kind(&parent.path, true)?;
        Some(parent)
    } else {
        None
    };
    let target = DirectoryPin::capture(dir)?;
    item_kind(dir, stack)?;
    Ok((root, parent, target))
}

/// A title belongs to this exact saved member and its marker, not just the
/// displayed label. Rename does not claim authority over other stack members.
#[derive(Debug, PartialEq, Eq, Hash)]
pub(crate) struct GalleryTitleObservation {
    root: DirectoryKey,
    parent: Option<DirectoryKey>,
    target: DirectoryKey,
    stack: bool,
    marker: crate::gallery::ThumbnailFileStamp,
}

/// A listing-time destructive or copy witness additionally retains the
/// actual physical membership of a stack. Both reviews share the title
/// observation, and neither retains any open files for passive listings.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct DeleteObservation {
    title: std::sync::Arc<GalleryTitleObservation>,
    members: Vec<(PathBuf, DirectoryKey, Option<crate::gallery::ThumbnailFileStamp>)>,
    stack_files: Vec<PathBuf>,
}

pub(crate) struct GalleryRowObservation {
    pub(crate) title: std::sync::Arc<GalleryTitleObservation>,
    pub(crate) deletion: Option<DeleteObservation>,
}

// A compact snapshot does not need a directory pin. Unix can use a single
// non-following metadata lookup; Windows uses its existing native file-ID
// query on a short-lived metadata handle. Actual consent still uses pins.
#[cfg(unix)]
fn observed_directory(path: &Path) -> std::io::Result<DirectoryKey> {
    use std::os::unix::fs::MetadataExt as _;
    let meta = std::fs::symlink_metadata(path)?;
    if !meta.is_dir() || meta.ino() == 0 {
        return Err(std::io::Error::other("deletion directory identity unavailable")); // i18n: literal — internal custody diagnostic
    }
    Ok((meta.dev(), u128::from(meta.ino()).to_le_bytes()))
}

#[cfg(windows)]
fn observed_directory(path: &Path) -> std::io::Result<DirectoryKey> {
    real_directory(path)?;
    key_of(&open_directory(path)?)
}

fn observed_marker(path: &Path) -> std::io::Result<Option<crate::gallery::ThumbnailFileStamp>> {
    match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() => {
            #[cfg(unix)]
            let stamp = crate::gallery::ThumbnailFileStamp::named_metadata(meta);
            #[cfg(windows)]
            let stamp = crate::gallery::ThumbnailFileStamp::path(path);
            stamp.map(Some).ok_or_else(|| std::io::Error::other("deletion marker revision unavailable")) // i18n: literal — internal custody diagnostic
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
        Ok(_) => Err(std::io::Error::other("deletion marker changed kind")), // i18n: literal — internal custody diagnostic
    }
}

impl GalleryTitleObservation {
    fn read(root: &Path, dir: &Path, stack: bool) -> std::io::Result<Self> {
        let parent_path = deletion_parent(root, dir, stack)?;
        let root = observed_directory(root)?;
        let parent = if let Some(path) = parent_path {
            let key = observed_directory(path)?;
            item_kind(path, true)?;
            Some(key)
        } else {
            None
        };
        let target = observed_directory(dir)?;
        item_kind(dir, stack)?;
        let marker = observed_marker(&dir.join(if stack { "stack.json" } else { "artwork.json" }))?
            .ok_or_else(|| std::io::Error::other("Gallery title marker missing"))?; // i18n: literal — internal custody diagnostic
        Ok(Self { root, parent, target, stack, marker })
    }

    fn matches_location(
        &self,
        root: &DirectoryPin,
        parent: Option<&DirectoryPin>,
        target: &DirectoryPin,
        stack: bool,
    ) -> bool {
        self.root == root.key
            && self.parent == parent.map(|p| p.key)
            && self.target == target.key
            && self.stack == stack
    }

    /// At a real title click, upgrade only the displayed directory and
    /// marker. These short-lived pins bracket capture of the existing core
    /// Rename receipt; the core offer then owns its own pinned preimage.
    pub(crate) fn capture_offer<T>(
        &self,
        root: &Path,
        dir: &Path,
        stack: bool,
        capture: impl FnOnce() -> Option<T>,
        current: impl FnOnce(&T) -> bool,
    ) -> Option<T> {
        let pins = self.pin(root, dir, stack)?;
        let offer = capture()?;
        (pins.still_current(self) && current(&offer)).then_some(offer)
    }

    fn pin(&self, root: &Path, dir: &Path, stack: bool) -> Option<TitlePins> {
        let (root, parent, target) = deletion_location(root, dir, stack).ok()?;
        if !self.matches_location(&root, parent.as_ref(), &target, stack) {
            return None;
        }
        let marker =
            ReviewedMarker::capture(&dir.join(if stack { "stack.json" } else { "artwork.json" }), &self.marker)?;
        let pins = TitlePins { root, parent, target, marker };
        pins.still_current(self).then_some(pins)
    }
}

/// At a deliberate drag card aim, retain the same exact title and regular
/// marker proof as Rename uses, but for the lifetime of that aim. A stack
/// receiving one artwork is its title owner, not a selection of all its
/// contents; unrelated changes to its membership are allowed.
struct TitlePins {
    root: DirectoryPin,
    parent: Option<DirectoryPin>,
    target: DirectoryPin,
    marker: ReviewedMarker,
}

impl TitlePins {
    fn still_current(&self, title: &GalleryTitleObservation) -> bool {
        self.root.verify().is_ok()
            && self.parent.as_ref().is_none_or(|p| p.verify().is_ok())
            && self.target.verify().is_ok()
            && self.marker.still_current()
            && GalleryTitleObservation::read(&self.root.path, &self.target.path, title.stack).ok().as_ref()
                == Some(title)
    }
}

pub(crate) struct ReviewedCardTitle {
    dir: String,
    observation: std::sync::Arc<GalleryTitleObservation>,
    pins: TitlePins,
}

impl ReviewedCardTitle {
    pub(crate) fn capture(
        root: &Path,
        dir: String,
        stack: bool,
        observation: std::sync::Arc<GalleryTitleObservation>,
    ) -> Option<Self> {
        let pins = observation.pin(root, Path::new(&dir), stack)?;
        Some(Self { dir, observation, pins })
    }

    pub(crate) fn path(&self) -> &str {
        &self.dir
    }

    pub(crate) fn still_current(&self) -> bool {
        self.pins.still_current(&self.observation)
    }

    pub(crate) fn member_still_current(&self, path: &Path) -> bool {
        !self.observation.stack && Path::new(&self.dir) == path && self.still_current()
    }

    /// Acquire only actual moved-artwork locks. The receiving existing
    /// stack does not need all its unrelated children closed.
    fn lease_rows(&self, target: Option<&Self>, locks: &Path) -> Result<Vec<std::fs::File>, Blocked> {
        let current = || !self.observation.stack && self.still_current() && target.is_none_or(Self::still_current);
        if !current() {
            return Err(Blocked::Changed);
        }
        let dirs =
            std::iter::once(self.path()).chain(target.filter(|target| !target.observation.stack).map(Self::path));
        let lease = crate::held_artwork::hold_for_delete(dirs, locks).map_err(|why| match why {
            crate::held_artwork::DeleteLockFailure::Busy => Blocked::Busy,
            crate::held_artwork::DeleteLockFailure::Unavailable => Blocked::Changed,
        })?;
        if !current() {
            return Err(Blocked::Changed);
        }
        Ok(lease)
    }

    pub(crate) fn lease_onto(&self, target: &Self, locks: &Path) -> Result<Vec<std::fs::File>, Blocked> {
        self.lease_rows(Some(target), locks)
    }

    pub(crate) fn lease(&self, locks: &Path) -> Result<Vec<std::fs::File>, Blocked> {
        self.lease_rows(None, locks)
    }
}

impl GalleryRowObservation {
    /// Both purposes are captured together around the actual native header
    /// read. An unavailable child inventory cannot authorize deletion or
    /// copying, but does not discard an independently valid stack title.
    pub(crate) fn capture(root: &Path, dir: &Path, stack: bool) -> Option<Self> {
        let title = std::sync::Arc::new(GalleryTitleObservation::read(root, dir, stack).ok()?);
        let deletion = DeleteObservation::read(dir, std::sync::Arc::clone(&title)).ok();
        Some(Self { title, deletion })
    }
}

impl DeleteObservation {
    pub(crate) fn capture(root: &Path, dir: &Path, stack: bool) -> Option<Self> {
        GalleryRowObservation::capture(root, dir, stack)?.deletion
    }

    fn read(dir: &Path, title: std::sync::Arc<GalleryTitleObservation>) -> std::io::Result<Self> {
        let (dirs, stack_files) = if title.stack { stack_entries(dir)? } else { (Vec::new(), Vec::new()) };
        let mut members = Vec::with_capacity(dirs.len());
        for path in dirs {
            let key = observed_directory(&path)?;
            let stamp = observed_marker(&path.join("artwork.json"))?;
            members.push((path, key, stamp));
        }
        Ok(Self { title, members, stack_files })
    }

    fn matches(&self, owner: &DeleteOwner) -> bool {
        self.title.matches_location(&owner.root, owner.parent.as_ref(), &owner.target, owner.stack)
            && self.stack_files == owner.stack_files
            && self.members.iter().map(|(path, key, _)| (path, *key)).eq(owner.members.iter().map(|p| (&p.path, p.key)))
            && Self::capture(&owner.root.path, &owner.target.path, owner.stack).as_ref() == Some(self)
            && owner.verify().is_ok()
    }
}

impl DeleteOwner {
    fn capture(root: &Path, dir: &Path, stack: bool) -> std::io::Result<Self> {
        let (root, parent, target) = deletion_location(root, dir, stack)?;
        let (dirs, stack_files) = if stack { stack_entries(dir)? } else { (Vec::new(), Vec::new()) };
        let members = dirs.iter().map(|p| DirectoryPin::capture(p)).collect::<std::io::Result<Vec<_>>>()?;
        let owner = Self { root, parent, target, stack, members, stack_files };
        owner.verify()?;
        Ok(owner)
    }

    fn verify(&self) -> std::io::Result<()> {
        self.root.verify()?;
        if let Some(parent) = &self.parent {
            parent.verify()?;
            item_kind(&parent.path, true)?;
        }
        self.target.verify()?;
        item_kind(&self.target.path, self.stack)?;
        if self.stack {
            let (dirs, files) = stack_entries(&self.target.path)?;
            if files != self.stack_files
                || dirs.iter().map(PathBuf::as_path).ne(self.members.iter().map(|p| p.path.as_path()))
            {
                return Err(std::io::Error::other("deletion stack membership changed"));
            }
            for member in &self.members {
                member.verify()?;
            }
        }
        Ok(())
    }

    fn hold_members(&self, locks: &Path) -> Result<Vec<std::fs::File>, Blocked> {
        let dirs = std::iter::once(self.target.path.to_str())
            .chain(self.members.iter().map(|p| p.path.to_str()))
            .collect::<Option<Vec<_>>>()
            .ok_or(Blocked::Changed)?;
        crate::held_artwork::hold_for_delete(dirs.into_iter(), locks).map_err(|why| match why {
            crate::held_artwork::DeleteLockFailure::Busy => Blocked::Busy,
            crate::held_artwork::DeleteLockFailure::Unavailable => Blocked::Changed,
        })
    }
}

/// Pin the actual saved marker while a non-destructive Duplicate queues.
/// The original metadata witness was compact; once deliberately reviewed,
/// retaining the open file prevents its identity from being recycled.
struct ReviewedMarker {
    file: std::fs::File,
    stamp: crate::gallery::ThumbnailFileStamp,
}

impl ReviewedMarker {
    fn capture(path: &Path, stamp: &crate::gallery::ThumbnailFileStamp) -> Option<Self> {
        let file = crate::gallery::open_preview_source(path, false)?;
        (crate::gallery::ThumbnailFileStamp::opened(&file).as_ref() == Some(stamp))
            .then(|| Self { file, stamp: stamp.clone() })
    }

    fn still_current(&self) -> bool {
        crate::gallery::ThumbnailFileStamp::opened(&self.file).as_ref() == Some(&self.stamp)
    }
}

/// Exact listing review upgraded at a deliberate queued Duplicate action.
/// Share the directory custody and compact displayed evidence with Delete,
/// but pin the original saved marker(s) through the actual non-destructive copy.
pub(crate) struct ReviewedGallerySource {
    dir: String,
    owner: std::sync::Arc<DeleteOwner>,
    review: std::sync::Arc<DeleteObservation>,
    markers: std::collections::HashMap<PathBuf, ReviewedMarker>,
}

impl ReviewedGallerySource {
    pub(crate) fn capture(
        root: &Path,
        dir: String,
        stack: bool,
        review: std::sync::Arc<DeleteObservation>,
    ) -> Option<Self> {
        let owner = DeleteOwner::capture(root, Path::new(&dir), stack).ok()?;
        if !review.matches(&owner) {
            return None;
        }
        let marker_path = owner.target.path.join(if stack { "stack.json" } else { "artwork.json" });
        let marker = ReviewedMarker::capture(&marker_path, &review.title.marker)?;
        let mut markers = std::collections::HashMap::from([(marker_path, marker)]);
        for (path, _, expected) in &review.members {
            if let Some(expected) = expected {
                let path = path.join("artwork.json");
                let marker = ReviewedMarker::capture(&path, expected)?;
                markers.insert(path, marker);
            }
        }
        let source = Self { dir, owner: std::sync::Arc::new(owner), review, markers };
        source.still_current().then_some(source)
    }

    pub(crate) fn path(&self) -> &str {
        &self.dir
    }

    pub(crate) fn still_current(&self) -> bool {
        Path::new(&self.dir) == self.owner.target.path
            && self.markers.values().all(ReviewedMarker::still_current)
            && self.review.matches(&self.owner)
    }

    /// During a reviewed merge a destination stack can gain members, and a
    /// source stack can lose them, without becoming another title owner.
    /// Keep verifying its actual held descriptor and directory independently.
    pub(crate) fn title_still_current(&self) -> bool {
        let owner = &self.owner;
        let path = owner.target.path.join(if owner.stack { "stack.json" } else { "artwork.json" });
        Path::new(&self.dir) == owner.target.path
            && owner.root.verify().is_ok()
            && owner.parent.as_ref().is_none_or(|p| p.verify().is_ok())
            && owner.target.verify().is_ok()
            && self.markers.get(&path).is_some_and(ReviewedMarker::still_current)
            && GalleryTitleObservation::read(&owner.root.path, &owner.target.path, owner.stack).ok().as_ref()
                == Some(self.review.title.as_ref())
    }

    /// Recheck an individual reviewed artwork at its actual move, after
    /// other approved stack children may already have moved. Do not scan
    /// the changing whole stack or silently admit a new member.
    pub(crate) fn member_still_current(&self, path: &Path) -> bool {
        let owner = &self.owner;
        if path == owner.target.path {
            return !owner.stack && self.still_current();
        }
        if !owner.stack || path.parent() != Some(owner.target.path.as_path()) || !self.title_still_current() {
            return false;
        }
        let Ok(index) = self.review.members.binary_search_by(|(member, _, _)| member.as_path().cmp(path)) else {
            return false;
        };
        let Some((_, key, Some(expected))) = self.review.members.get(index) else { return false };
        let Some(member) = owner.members.get(index) else { return false };
        let marker = path.join("artwork.json");
        member.path == path
            && member.key == *key
            && member.verify().is_ok()
            && self.markers.get(&marker).is_some_and(ReviewedMarker::still_current)
            && observed_marker(&marker).ok().flatten().as_ref() == Some(expected)
    }

    /// All rows in one deliberate selection share one deduplicated strict
    /// opener-lock acquisition. Never probe and release before moving.
    pub(crate) fn lease_all(sources: &[Self], locks: &Path) -> Result<Vec<std::fs::File>, Blocked> {
        if !sources.iter().all(Self::still_current) {
            return Err(Blocked::Changed);
        }
        let dirs = sources
            .iter()
            .flat_map(|source| {
                std::iter::once(Some(source.path())).chain(source.owner.members.iter().map(|p| p.path.to_str()))
            })
            .collect::<Option<Vec<_>>>()
            .ok_or(Blocked::Changed)?;
        let lease = crate::held_artwork::hold_for_delete(dirs.into_iter(), locks).map_err(|why| match why {
            crate::held_artwork::DeleteLockFailure::Busy => Blocked::Busy,
            crate::held_artwork::DeleteLockFailure::Unavailable => Blocked::Changed,
        })?;
        if !sources.iter().all(Self::still_current) {
            return Err(Blocked::Changed);
        }
        Ok(lease)
    }

    /// The exact strict desktop opener locks, not a test-and-release probe.
    /// Hold the result through actual native Duplicate publication.
    pub(crate) fn lease(&self, locks: &Path) -> Result<Vec<std::fs::File>, Blocked> {
        if !self.still_current() {
            return Err(Blocked::Changed);
        }
        let lease = self.owner.hold_members(locks)?;
        if !self.still_current() {
            return Err(Blocked::Changed);
        }
        Ok(lease)
    }
}

/// The exact artwork or stack named by the deletion question, not just its reusable pathname.
#[derive(Clone, Debug)]
pub struct Doomed {
    pub dir: String,
    pub name: String,
    owner: Option<std::sync::Arc<DeleteOwner>>,
    review: Option<std::sync::Arc<DeleteObservation>>,
}

impl PartialEq for Doomed {
    fn eq(&self, other: &Self) -> bool {
        self.dir == other.dir
            && self.name == other.name
            && match (&self.owner, &other.owner) {
                (Some(a), Some(b)) => std::sync::Arc::ptr_eq(a, b),
                (None, None) => true,
                _ => false,
            }
    }
}
impl Eq for Doomed {}

impl Doomed {
    #[cfg(test)]
    pub fn capture(root: &Path, dir: String, name: String, stack: bool) -> Self {
        let owner = DeleteOwner::capture(root, Path::new(&dir), stack)
            .inspect_err(|e| log::warn!("not authorizing Gallery deletion: {e}"))
            .ok()
            .map(std::sync::Arc::new);
        Self { dir, name, owner, review: None }
    }

    /// Upgrade only the row the user originally saw. A later directory or marker
    /// at the same path (even with identical title, size and millisecond time)
    /// must not become a new approval by being observed at Delete's button.
    pub(crate) fn capture_reviewed(
        root: &Path,
        dir: String,
        name: String,
        stack: bool,
        review: std::sync::Arc<DeleteObservation>,
    ) -> Option<Self> {
        let owner = DeleteOwner::capture(root, Path::new(&dir), stack).ok()?;
        review.matches(&owner).then_some(Self {
            dir,
            name,
            owner: Some(std::sync::Arc::new(owner)),
            review: Some(review),
        })
    }

    fn owner_current(&self, owner: &DeleteOwner) -> bool {
        Path::new(&self.dir) == owner.target.path
            && owner.verify().is_ok()
            && self.review.as_ref().is_none_or(|r| r.matches(owner))
    }

    /// Missing rather than a dangling link or unreadable path: there is nothing left to act on.
    fn gone(&self) -> bool {
        matches!(std::fs::symlink_metadata(&self.dir), Err(e) if e.kind() == std::io::ErrorKind::NotFound)
    }

    /// Hold the same exclusive lock names as actual artwork opens, including every approved
    /// direct stack member. Keep those leases alive across the actual platform call, and repeat
    /// this entire authorization on each asynchronous continuation and permanent-delete answer.
    fn lease(&self, locks: &Path) -> Result<Vec<std::fs::File>, Blocked> {
        let owner = self.owner.as_deref().ok_or(Blocked::Changed)?;
        if !self.owner_current(owner) {
            return Err(Blocked::Changed);
        }
        let lease = owner.hold_members(locks)?;
        if !self.owner_current(owner) {
            return Err(Blocked::Changed);
        }
        Ok(lease)
    }
}

/// Artworks and stacks on their way into the system's trash.
pub struct Deletes {
    to_trash: ToTrash,
    /// Those it hasn't taken yet, since when, when the app last had their files in hand, and when
    /// they were last tried.
    waiting: Vec<Doomed>,
    blocked: DeleteBlocks,
    began: Instant,
    held: Instant,
    tried: Instant,
}

impl Deletes {
    pub fn new(to_trash: ToTrash) -> Deletes {
        let now = Instant::now();
        Deletes { to_trash, waiting: Vec::new(), blocked: DeleteBlocks::default(), began: now, held: now, tried: now }
    }

    /// Puts `doomed` in the trash; what it doesn't take at once waits ([`Self::go_on`]).
    pub fn start(&mut self, doomed: Vec<Doomed>, now: Instant, locks: &Path) {
        self.waiting.extend(doomed);
        (self.began, self.held) = (now, now);
        self.try_again(now, locks);
    }

    /// These items were kept for lack of current deletion authority, not a trash refusal.
    pub fn take_blocked(&mut self) -> DeleteBlocks {
        std::mem::take(&mut self.blocked)
    }

    /// Whether some are still waiting to be taken.
    pub fn under_way(&self) -> bool {
        !self.waiting.is_empty()
    }

    /// Tries those waiting again when it is time, `held` while the app itself still works with
    /// artworks' files. Those the trash won't take, once it is given up: still where they were.
    pub fn go_on(&mut self, now: Instant, held: bool, locks: &Path) -> Vec<Doomed> {
        if self.waiting.is_empty() {
            return Vec::new();
        }
        if held {
            self.held = now;
        }
        let over =
            now.duration_since(self.began) >= HELD_AT_MOST || (!held && now.duration_since(self.held) >= TRY_FOR);
        if over || now.duration_since(self.tried) >= AGAIN {
            self.try_again(now, locks);
        }
        if over { std::mem::take(&mut self.waiting) } else { Vec::new() }
    }

    fn try_again(&mut self, now: Instant, locks: &Path) {
        self.tried = now;
        let Deletes { to_trash, waiting, blocked, .. } = self;
        waiting.retain(|d| {
            if d.gone() {
                return false;
            }
            let _lease = match d.lease(locks) {
                Ok(lease) => lease,
                Err(reason) => {
                    blocked.note(reason);
                    return false; // do not retry this old consent or ask to erase a different owner
                }
            };
            match to_trash(Path::new(&d.dir)) {
                Ok(()) => log::info!("an artwork's folder put in the system's trash"),
                Err(Refused::Kept) => log::info!("an artwork's folder kept: it wasn't to be erased for good"),
                Err(Refused::CantTake(e)) => {
                    log::warn!("the system's trash didn't take an artwork's folder: {e}");
                    return true;
                }
            }
            false
        });
    }
}

/// What is asked about `kept`, which the trash didn't take: the title and what it says.
pub fn for_good(kept: &[Doomed]) -> (String, String) {
    let message = match kept {
        [one] => trf(
            "\u{201c}{0}\u{201d} couldn't be put where you can get it back, so it was kept. Deleting it for good can't be undone.",
            &[("0", &one.name)],
        ),
        _ => trf(
            "{0} items couldn't be put where you can get them back, so they were kept. Deleting them for good can't be undone.",
            &[("0", &kept.len())],
        ),
    };
    (tr("Delete for good?").to_owned(), message)
}

/// Erases only the exact artwork or stack subsequently approved for good. Reacquire the same
/// lease and original identity after the alert; a new opener or replacement is not an erase failure
/// to bypass. The core's existing whole-folder delete is unchanged.
pub fn erase(store: &menrva_core::ArtworkStore, doomed: &Doomed, locks: &Path) -> Result<bool, Blocked> {
    if doomed.gone() {
        return Ok(true);
    }
    if doomed.owner.as_ref().is_none_or(|owner| owner.root.path != Path::new(&store.root())) {
        return Err(Blocked::Changed);
    }
    let _lease = doomed.lease(locks)?;
    let gone = store.delete(doomed.dir.clone());
    if gone {
        log::info!("an artwork's folder erased for good, as chosen");
    }
    Ok(gone)
}

/// What the shell's delete came to, by the code it gave, whether anything of it was called off, and
/// whether what was deleted is still `there`. Only a failure of the shell's own has the app ask:
/// a no comes back as a success called off, or as one of two codes.
#[cfg(any(test, windows))]
fn shell_said(code: i32, called_off: bool, there: bool) -> Result<(), Refused> {
    /// The shell's own code for a delete the user called off, and the system's.
    const CALLED_OFF: [i32; 2] = [0x75, 1223];
    if !there {
        Ok(())
    } else if code == 0 || called_off || CALLED_OFF.contains(&code) {
        Err(Refused::Kept)
    } else {
        Err(Refused::CantTake(format!("the shell said {code:#x}")))
    }
}

/// Moves the file or folder at `path` into the Recycle Bin, asking the system not to erase it for
/// good without saying so (one too big for the bin is asked about, over the app's window).
#[cfg(windows)]
#[allow(unsafe_code)]
pub fn to_trash(path: &Path) -> Result<(), Refused> {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::UI::Shell::{
        FO_DELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FOF_WANTNUKEWARNING, SHFILEOPSTRUCTW,
        SHFileOperationW,
    };
    use windows::core::PCWSTR;
    if !path.exists() {
        return Err("it isn't there".into());
    }
    // the path ended by two nulls (a list of one)
    let from: Vec<u16> = path.as_os_str().encode_wide().chain([0, 0]).collect();
    let flags = FOF_ALLOWUNDO.0 | FOF_NOCONFIRMATION.0 | FOF_NOERRORUI.0 | FOF_SILENT.0 | FOF_WANTNUKEWARNING.0;
    let mut op = SHFILEOPSTRUCTW {
        hwnd: crate::files::dialog_window().unwrap_or_default(),
        wFunc: FO_DELETE,
        pFrom: PCWSTR(from.as_ptr()),
        fFlags: u16::try_from(flags).unwrap_or(u16::MAX),
        ..Default::default()
    };
    // SAFETY: `op` names one path, null-ended twice, alive for the call; the window (if any) is the
    // app's own, on this thread
    let code = unsafe { SHFileOperationW(&mut op) };
    shell_said(code, op.fAnyOperationsAborted.as_bool(), path.exists())
}

/// Moves the file or folder at `path` into the Trash.
#[cfg(target_os = "macos")]
pub fn to_trash(path: &Path) -> Result<(), Refused> {
    use objc2_foundation::{NSFileManager, NSString, NSURL};
    let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
    NSFileManager::defaultManager()
        .trashItemAtURL_resultingItemURL_error(&url, None)
        .map_err(|e| Refused::CantTake(e.localizedDescription().to_string()))
}

/// Moves the file or folder at `path` into the desktop's trash, as the freedesktop.org trash
/// specification lays it out: its note in `info` (written first, a name of its own), then it into
/// `files` under the same name. Only within one file system (a move, never a copy).
#[cfg(all(unix, not(target_os = "macos")))]
pub fn to_trash(path: &Path) -> Result<(), Refused> {
    let data = std::env::var_os("XDG_DATA_HOME")
        .filter(|d| !d.is_empty())
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".local/share")))
        .ok_or("no home folder")?;
    trash_into(&data.join("Trash"), path, std::time::SystemTime::now()).map_err(Refused::CantTake)
}

/// [`to_trash`] into the trash folder `trash`, deleted at `now`.
#[cfg(any(test, all(unix, not(target_os = "macos"))))]
fn trash_into(trash: &Path, path: &Path, now: std::time::SystemTime) -> Result<(), String> {
    use std::io::Write;
    let (files, info) = (trash.join("files"), trash.join("info"));
    std::fs::create_dir_all(&files).and_then(|()| std::fs::create_dir_all(&info)).map_err(|e| e.to_string())?;
    let whole = std::path::absolute(path).map_err(|e| e.to_string())?;
    let base = whole.file_name().ok_or("no name")?.to_string_lossy().into_owned();
    for n in 1..1000 {
        let name = if n == 1 { base.clone() } else { format!("{base}.{n}") };
        if files.join(&name).exists() {
            continue;
        }
        // the note made new, so two deletes never take one name
        let note_path = info.join(format!("{name}.trashinfo"));
        let Ok(mut note) = std::fs::OpenOptions::new().write(true).create_new(true).open(&note_path) else {
            continue;
        };
        let text = format!(
            "[Trash Info]\nPath={}\nDeletionDate={}\n",
            percent_encoded(&whole.to_string_lossy()),
            deletion_date(now)
        );
        if let Err(e) = note.write_all(text.as_bytes()) {
            let _ = std::fs::remove_file(&note_path);
            return Err(e.to_string());
        }
        drop(note);
        return std::fs::rename(&whole, files.join(&name)).map_err(|e| {
            let _ = std::fs::remove_file(&note_path);
            e.to_string()
        });
    }
    Err("no name free in the trash".to_owned())
}

/// `path` as a trash note writes it: each byte but letters, digits, `-_.~` and `/` as `%XX`.
#[cfg(any(test, all(unix, not(target_os = "macos"))))]
fn percent_encoded(path: &str) -> String {
    path.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-_.~/".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

/// `at` as a trash note dates a deletion (`YYYY-MM-DDThh:mm:ss`, in UTC: the time zone isn't known
/// here).
#[cfg(any(test, all(unix, not(target_os = "macos"))))]
fn deletion_date(at: std::time::SystemTime) -> String {
    let secs = at.duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let (days, rest) = (secs / 86_400, secs % 86_400);
    // the civil date of a day count (Howard Hinnant's days_from_civil, reversed)
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}", rest / 3600, rest % 3600 / 60, rest % 60)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    /// A folder put in the desktop's trash as the specification lays it out: moved whole into
    /// `files`, its note in `info` saying where it was (percent-encoded) and when; a second of the
    /// same name takes a name of its own beside it.
    #[test]
    fn a_folder_goes_into_the_trash_whole_with_its_note() {
        let root = std::env::temp_dir().join(format!("procraft-trash-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let trash = root.join("Trash");
        let at = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_764_633_600 + 3 * 3600 + 4 * 60 + 5);
        for k in 0..2 {
            let artwork = root.join("art works").join("1f2e");
            std::fs::create_dir_all(artwork.join("layers")).unwrap();
            std::fs::write(artwork.join("artwork.json"), format!("doc {k}")).unwrap();
            trash_into(&trash, &artwork, at).unwrap();
            assert!(!artwork.exists(), "moved out");
        }
        assert_eq!(std::fs::read_to_string(trash.join("files/1f2e/artwork.json")).unwrap(), "doc 0");
        assert_eq!(std::fs::read_to_string(trash.join("files/1f2e.2/artwork.json")).unwrap(), "doc 1");
        let note = std::fs::read_to_string(trash.join("info/1f2e.trashinfo")).unwrap();
        assert!(note.starts_with("[Trash Info]\nPath="), "{note}");
        // (the folder's path as this system writes it, its separators encoded on Windows)
        let sep = percent_encoded(std::path::MAIN_SEPARATOR_STR);
        assert!(note.contains(&format!("art%20works{sep}1f2e\nDeletionDate=")), "{note}");
        assert!(note.ends_with("DeletionDate=2025-12-02T03:04:05\n"), "{note}");
        assert_eq!(deletion_date(at), "2025-12-02T03:04:05");
        assert_eq!(deletion_date(std::time::UNIX_EPOCH), "1970-01-01T00:00:00");
        assert_eq!(percent_encoded("/home/ä b/x"), "/home/%C3%A4%20b/x");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A gallery of its own on a temporary folder holding artworks named `names`.
    fn with_artworks(test: &str, names: &[&str]) -> (PathBuf, std::sync::Arc<menrva_core::ArtworkStore>, Vec<Doomed>) {
        let root = std::env::temp_dir().join(format!("procraft-trash-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let store = menrva_core::ArtworkStore::open(root.join("gallery").to_string_lossy().into_owned());
        let doomed = names.iter().map(|name| {
            let dir = root.join("gallery").join(name);
            std::fs::create_dir_all(dir.join("layers")).unwrap();
            std::fs::write(dir.join("artwork.json"), "doc").unwrap();
            std::fs::write(dir.join("layers/1"), "paint").unwrap();
            Doomed::capture(&root.join("gallery"), dir.to_string_lossy().into_owned(), (*name).to_owned(), false)
        });
        let doomed = doomed.collect();
        (root, store, doomed)
    }

    fn whole(d: &Doomed) -> bool {
        let read = |f: &str| std::fs::read_to_string(Path::new(&d.dir).join(f)).unwrap_or_default();
        read("artwork.json") == "doc" && read("layers/1") == "paint"
    }

    /// "No" to erasing an artwork for good, asked by the system, leaves it whole and isn't asked again.
    /// (None of these goes near the system's own trash.)
    #[test]
    fn an_artwork_the_user_said_no_to_erasing_stays() {
        let (root, _, art) = with_artworks("no", &["a"]);
        // each way the shell tells of a no: called off, or a code of its own
        for (code, called_off) in [(0, true), (0, false), (0x75, false), (1223, false), (1223, true)] {
            let mut deletes = Deletes::new(Box::new(move |path| shell_said(code, called_off, path.exists())));
            deletes.start(art.clone(), Instant::now(), &root.join("locks"));
            assert!(!deletes.under_way(), "{code:#x} {called_off}");
            assert!(whole(&art[0]), "{code:#x} {called_off}");
        }
        assert_eq!(shell_said(0, false, false), Ok(()));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// What the trash can't take stays whole and is handed back to be asked about, all at once; what
    /// it took, and what was gone already, isn't.
    #[test]
    fn what_the_trash_can_not_take_stays_and_is_asked_about_together() {
        let (root, _, art) = with_artworks("refused", &["a", "b", "c", "d"]);
        std::fs::remove_dir_all(&art[3].dir).unwrap();
        let mut deletes = Deletes::new(Box::new(|path| {
            if path.ends_with("b") {
                std::fs::remove_dir_all(path).unwrap();
            }
            shell_said(0x78, false, path.exists())
        }));
        let start = Instant::now();
        deletes.start(art.clone(), start, &root.join("locks"));
        assert!(deletes.under_way());
        let kept = deletes.go_on(start + TRY_FOR, false, &root.join("locks"));
        assert_eq!(kept, [art[0].clone(), art[2].clone()]);
        assert!(!deletes.under_way());
        assert!(whole(&art[0]) && whole(&art[2]));
        let (title, said) = for_good(&kept);
        assert_eq!(title, "Delete for good?");
        assert!(said.starts_with("2 items couldn't"), "{said}");
        assert!(for_good(&kept[..1]).1.starts_with("\u{201c}a\u{201d} couldn't"));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// One the app itself still has files of open is tried again, for as long as it does (but not for
    /// ever) and once more after, and goes without a question.
    #[test]
    fn an_artwork_in_use_is_tried_again_until_it_is_let_go_of() {
        let (root, _, art) = with_artworks("in-use", &["a"]);
        let in_use = std::rc::Rc::new(std::cell::Cell::new(true));
        let shell = std::rc::Rc::clone(&in_use);
        let mut deletes = Deletes::new(Box::new(move |path| {
            if !shell.get() {
                std::fs::remove_dir_all(path).unwrap();
            }
            shell_said(0x20, false, path.exists())
        }));
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        deletes.start(art.clone(), start, &root.join("locks"));
        for ms in (0..10_000).step_by(50) {
            assert!(deletes.go_on(at(ms), true, &root.join("locks")).is_empty());
        }
        assert!(deletes.under_way() && whole(&art[0]));
        in_use.set(false);
        assert!(deletes.go_on(at(10_150), false, &root.join("locks")).is_empty());
        assert!(!deletes.under_way() && !Path::new(&art[0].dir).exists());
        // never let go of: asked about in the end
        let (root2, _, art) = with_artworks("in-use-never-released", &["a"]);
        in_use.set(true);
        deletes.start(art.clone(), start, &root2.join("locks"));
        assert_eq!(deletes.go_on(start + HELD_AT_MOST, true, &root2.join("locks")), art);
        assert!(whole(&art[0]));
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&root2);
    }

    /// Erased for good when chosen; with a file of it open on Windows it stays whole, not half erased.
    #[test]
    fn erasing_for_good_takes_all_of_an_artwork_or_nothing() {
        let (root, store, art) = with_artworks("erase", &["a"]);
        #[cfg(windows)]
        {
            let open = std::fs::File::open(Path::new(&art[0].dir).join("layers/1")).unwrap();
            assert!(!erase(&store, &art[0], &root.join("locks")).unwrap());
            assert!(whole(&art[0]));
            drop(open);
        }
        assert!(erase(&store, &art[0], &root.join("locks")).unwrap());
        assert_eq!(
            std::fs::read_dir(root.join("gallery"))
                .unwrap()
                .filter(|e| { e.as_ref().unwrap().file_name().to_string_lossy().starts_with('a') })
                .count(),
            0
        );
        assert!(erase(&store, &art[0], &root.join("locks")).unwrap(), "gone already");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A cooperating new opener must be blocked while an actual trash attempt holds its lease,
    /// and may open between failed attempts. The old consent cannot pass that newly acquired lock.
    #[test]
    fn deferred_trash_retry_never_crosses_a_new_artwork_lock() {
        let (root, _, art) = with_artworks("new-lock", &["a"]);
        let locks = root.join("locks");
        let attempt_locks = locks.clone();
        let calls = std::rc::Rc::new(std::cell::Cell::new(0usize));
        let called = calls.clone();
        let mut deletes = Deletes::new(Box::new(move |path| {
            called.set(called.get() + 1);
            let mut other = crate::held_artwork::Held::default();
            assert!(
                !other.take(&path.to_string_lossy(), &attempt_locks),
                "actual Trash call has no exclusive open lock"
            );
            if called.get() == 1 {
                Err(Refused::CantTake("in use by a reader".into()))
            } else {
                std::fs::remove_dir_all(path).unwrap(); // fake trash, temporary fixture only
                Ok(())
            }
        }));
        let now = Instant::now();
        deletes.start(art.clone(), now, &locks);
        assert_eq!(calls.get(), 1);
        assert!(deletes.under_way());
        let mut other = crate::held_artwork::Held::default();
        assert!(other.take(&art[0].dir, &locks), "failed attempt did not retain a long-lived lock");
        assert!(deletes.go_on(now + AGAIN, true, &locks).is_empty());
        assert_eq!(calls.get(), 1);
        assert!(!deletes.under_way());
        let blocked = deletes.take_blocked();
        assert!(blocked.busy && !blocked.changed);
        assert!(whole(&art[0]));
        other.keep_only(&[]);
        assert!(deletes.go_on(now + HELD_AT_MOST, false, &locks).is_empty());
        assert_eq!(calls.get(), 1, "old consent silently resumed");

        // A fresh, explicit confirmation of the same now-closed artwork is still accepted.
        let fresh = Doomed::capture(&root.join("gallery"), art[0].dir.clone(), "a".into(), false);
        deletes.start(vec![fresh], now + HELD_AT_MOST, &locks);
        assert_eq!(calls.get(), 2);
        assert!(!deletes.under_way());
        assert!(!Path::new(&art[0].dir).exists());
        drop(art);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn deferred_trash_retry_refuses_same_name_replacement_even_when_it_is_unlocked() {
        let (root, _, art) = with_artworks("replacement", &["a"]);
        let locks = root.join("locks");
        let calls = std::rc::Rc::new(std::cell::Cell::new(0usize));
        let called = calls.clone();
        let mut deletes = Deletes::new(Box::new(move |path| {
            called.set(called.get() + 1);
            if called.get() == 1 {
                Err(Refused::CantTake("try later".into()))
            } else {
                std::fs::remove_dir_all(path).unwrap();
                Ok(())
            }
        }));
        let now = Instant::now();
        deletes.start(art.clone(), now, &locks);
        let offered = Path::new(&art[0].dir);
        let saved_original = root.join("original-moved");
        std::fs::rename(offered, &saved_original).unwrap();
        std::fs::create_dir_all(offered.join("layers")).unwrap();
        std::fs::write(offered.join("artwork.json"), "replacement").unwrap();
        std::fs::write(offered.join("layers/1"), "new paint").unwrap();
        let kept = deletes.go_on(now + HELD_AT_MOST, false, &locks);
        assert!(kept.is_empty(), "replacement was sent to permanent-delete consent");
        assert_eq!(calls.get(), 1);
        assert!(deletes.take_blocked().changed);
        assert!(!deletes.under_way());
        assert_eq!(std::fs::read_to_string(offered.join("artwork.json")).unwrap(), "replacement");
        assert_eq!(std::fs::read_to_string(saved_original.join("artwork.json")).unwrap(), "doc");
        assert_eq!(std::fs::read_to_string(saved_original.join("layers/1")).unwrap(), "paint");
        drop(art);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn stack_retry_locks_every_original_member_and_refuses_new_members() {
        for (case, add_member) in [("new-stack-lock", false), ("new-stack-member", true)] {
            let (root, store, art) = with_artworks(case, &["a", "b"]);
            let locks = root.join("locks");
            let offered: Vec<_> = art.iter().map(|a| a.dir.clone()).collect();
            drop(art); // these initial individual receipts are not the subsequent stack consent
            let stack = store.stack(offered);
            let inside: Vec<_> = ["a", "b"].into_iter().map(|n| Path::new(&stack).join(n)).collect();
            let watched = inside.clone();
            let check_locks = locks.clone();
            let calls = std::rc::Rc::new(std::cell::Cell::new(0usize));
            let called = calls.clone();
            let mut deletes = Deletes::new(Box::new(move |path| {
                called.set(called.get() + 1);
                let mut other = crate::held_artwork::Held::default();
                assert!(!other.take(&path.to_string_lossy(), &check_locks));
                for member in &watched {
                    assert!(!other.take(&member.to_string_lossy(), &check_locks), "stack member can open during Trash");
                }
                Err(Refused::CantTake("try later".into()))
            }));
            let stack_item = Doomed::capture(&root.join("gallery"), stack.clone(), "Pair".into(), true);
            let now = Instant::now();
            deletes.start(vec![stack_item.clone()], now, &locks);
            assert_eq!(calls.get(), 1);
            let mut other = crate::held_artwork::Held::default();
            if add_member {
                let new = Path::new(&stack).join("new");
                std::fs::create_dir_all(&new).unwrap();
                std::fs::write(new.join("artwork.json"), "new work").unwrap();
            } else {
                assert!(other.take(&inside[1].to_string_lossy(), &locks));
            }
            assert!(deletes.go_on(now + HELD_AT_MOST, false, &locks).is_empty());
            assert_eq!(calls.get(), 1);
            let blocked = deletes.take_blocked();
            assert_eq!(blocked.changed, add_member);
            assert_eq!(blocked.busy, !add_member);
            for p in &inside {
                assert_eq!(std::fs::read_to_string(p.join("layers/1")).unwrap(), "paint");
            }
            if add_member {
                assert_eq!(std::fs::read_to_string(Path::new(&stack).join("new/artwork.json")).unwrap(), "new work");
            }
            other.keep_only(&[]);
            drop(stack_item);
            let _ = std::fs::remove_dir_all(&root);
        }
    }

    #[test]
    fn permanent_delete_rechecks_the_original_owner_and_exclusive_lock() {
        for (case, replaced) in [("erase-owner", true), ("erase-reopened", false)] {
            let (root, store, art) = with_artworks(case, &["a"]);
            let locks = root.join("locks");
            let mut deletes = Deletes::new(Box::new(|_| Err(Refused::CantTake("test".into()))));
            let now = Instant::now();
            deletes.start(art.clone(), now, &locks);
            let kept = deletes.go_on(now + HELD_AT_MOST, false, &locks);
            assert_eq!(kept.len(), 1);
            assert!(!deletes.under_way());
            let mut other = crate::held_artwork::Held::default();
            let moved = root.join("saved-original");
            if replaced {
                std::fs::rename(&art[0].dir, &moved).unwrap();
                std::fs::create_dir_all(&art[0].dir).unwrap();
                std::fs::write(Path::new(&art[0].dir).join("artwork.json"), "replacement").unwrap();
                assert_eq!(erase(&store, &kept[0], &locks), Err(Blocked::Changed));
                assert_eq!(
                    std::fs::read_to_string(Path::new(&art[0].dir).join("artwork.json")).unwrap(),
                    "replacement"
                );
                assert_eq!(std::fs::read_to_string(moved.join("layers/1")).unwrap(), "paint");
            } else {
                assert!(other.take(&art[0].dir, &locks));
                assert_eq!(erase(&store, &kept[0], &locks), Err(Blocked::Busy));
                assert!(whole(&art[0]));
            }
            other.keep_only(&[]);
            drop((kept, art));
            let _ = std::fs::remove_dir_all(&root);
        }
    }

    #[test]
    fn no_available_lock_directory_is_not_permission_to_trash() {
        let (root, _, art) = with_artworks("lock-unavailable", &["a"]);
        let invalid = root.join("not-a-dir");
        std::fs::write(&invalid, "not a lock directory").unwrap();
        let mut deletes = Deletes::new(Box::new(|_| panic!("unguarded Trash")));
        deletes.start(art.clone(), Instant::now(), &invalid);
        assert!(deletes.take_blocked().changed);
        assert!(!deletes.under_way() && whole(&art[0]));
        drop(art);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A folder that isn't there is refused before the shell is asked.
    #[cfg(windows)]
    #[test]
    fn a_missing_folder_is_refused_by_the_trash() {
        let gone = std::env::temp_dir().join(format!("procraft-trash-missing-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&gone);
        assert!(to_trash(&gone).is_err());
    }
}
