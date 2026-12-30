//! Read-only Gallery projection. The source of an ordinary open is a core Gallery
//! receipt, never a Finder row, preview, filename inferred from a title, or list offset.

use menrva_core::{ArtworkStore, GalleryArtwork, GalleryArtworkReceipt, GalleryEntry};
#[cfg(unix)]
use std::os::unix::fs::MetadataExt;
use std::{
    collections::HashSet,
    fs,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Sort {
    #[default]
    Gallery,
    Recent,
    Title,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Scope {
    #[default]
    All,
    Loose,
    Stacked,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Filter {
    pub query: String,
    pub scope: Scope,
    /// Minimum pixel dimensions in the saved orientation. This is a browsing
    /// filter, not a print-size or document integrity claim.
    pub minimum: Option<(u32, u32)>,
    pub sort: Sort,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Failure {
    #[cfg(unix)]
    FolderChanged,
    #[cfg(windows)]
    RootUnavailable,
    Incomplete,
    Changed,
    Cancelled,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum State {
    Idle,
    Loading,
    Empty,
    NoMatches,
    Ready,
    Failed(Failure),
}

/// A fresh display key cannot grant access to an artwork. Only a still-current
/// core receipt can retain a reviewed selection across cancellation or refresh.
fn next_key() -> Result<usize, Failure> {
    static KEY: AtomicUsize = AtomicUsize::new(1);
    let mut key = KEY.load(Ordering::Relaxed);
    loop {
        let next = key.checked_add(1).ok_or(Failure::Changed)?;
        match KEY.compare_exchange_weak(key, next, Ordering::Relaxed, Ordering::Relaxed) {
            Ok(_) => return Ok(key),
            Err(other) => key = other,
        }
    }
}

#[cfg(windows)]
fn hold_root(root: &Path) -> Option<fs::File> {
    use std::{
        os::windows::fs::{MetadataExt, OpenOptionsExt},
        path::{Component, Prefix},
    };
    // Drive syntax only. Reject device and UNC prefixes and ambiguous parent traversal.
    let Some(Component::Prefix(prefix)) = root.components().next() else { return None };
    if !matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_))
        || root.components().any(|part| matches!(part, Component::ParentDir))
    {
        return None;
    }
    // Match core OrderDirectory. Retain a no-delete handle only while enumerating.
    // FILE_LIST_DIRECTORY, SHARE_READ | SHARE_WRITE, BACKUP_SEMANTICS | OPEN_REPARSE_POINT.
    let file = fs::File::options().access_mode(1).share_mode(3).custom_flags(0x0220_0000).open(root).ok()?;
    let meta = file.metadata().ok()?;
    (meta.is_dir() && meta.file_attributes() & 0x400 == 0).then_some(file)
}

#[cfg(unix)]
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
struct Directory(u64, u64);

#[cfg(unix)]
fn directory(path: &Path) -> Option<Directory> {
    let m = fs::symlink_metadata(path).ok()?;
    (m.is_dir() && m.ino() != 0).then(|| Directory(m.dev(), m.ino()))
}

/// A single read-only Browse mount. Capture during application acceptance,
/// before the chooser returns an accepted selection to the shell. A path
/// received by a later mount cannot attest to an earlier directory.
#[cfg(unix)]
pub struct BrowseOrigin {
    path: String,
    identity: Directory,
    // Prevent inode reuse while the model, scan or an outstanding row lives.
    _held: fs::File,
}

#[cfg(unix)]
impl BrowseOrigin {
    pub fn accept(path: &Path) -> Result<Self, Failure> {
        use rustix::fs::{Mode, OFlags, open};
        if !path.is_absolute() {
            return Err(Failure::FolderChanged);
        }
        let name = path.to_str().ok_or(Failure::FolderChanged)?;
        let before = directory(path).ok_or(Failure::FolderChanged)?;
        let flags = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::NONBLOCK;
        let held = fs::File::from(open(path, flags, Mode::empty()).map_err(|_| Failure::FolderChanged)?);
        let meta = held.metadata().map_err(|_| Failure::FolderChanged)?;
        if !meta.is_dir() || Directory(meta.dev(), meta.ino()) != before {
            return Err(Failure::FolderChanged);
        }
        let origin = Self { path: name.to_owned(), identity: before, _held: held };
        origin.check()?;
        Ok(origin)
    }

    /// Compare the exact accepted spelling when transferring a chooser result.
    pub fn path(&self) -> &Path {
        Path::new(&self.path)
    }

    fn check(&self) -> Result<(), Failure> {
        let path = self.path();
        if !path.canonicalize().is_ok_and(|exact| exact.as_os_str() == path.as_os_str())
            || directory(path) != Some(self.identity)
        {
            return Err(Failure::FolderChanged);
        }
        Ok(())
    }
}

/// Unix tracks the directory through a rename of its displayed title. In
/// reviewed-only mode a fresh offer gets a new key unless its selected receipt survived.
/// It is never sufficient authority to open the artwork.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct ArtworkId {
    path: Arc<str>,
    offer: usize,
    #[cfg(unix)]
    root: Directory,
    #[cfg(unix)]
    member: Directory,
}

impl ArtworkId {
    /// Stable GPUI element key, independent of sorting and localized names.
    pub fn widget_key(&self) -> String {
        #[cfg(unix)]
        if self.offer == 0 {
            return format!("gallery-{}-{}-{}-{}", self.root.0, self.root.1, self.member.0, self.member.1);
        }
        format!("gallery-offer-{}", self.offer)
    }
}

#[cfg(unix)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Stamp {
    device: u64,
    inode: u64,
    changed: (i64, i64),
    modified: (i64, i64),
    pub(crate) len: u64,
}

#[cfg(unix)]
impl Stamp {
    pub(crate) fn file(m: fs::Metadata) -> Option<Self> {
        (m.is_file() && m.ino() != 0).then(|| Self {
            device: m.dev(),
            inode: m.ino(),
            changed: (m.ctime(), m.ctime_nsec()),
            modified: (m.mtime(), m.mtime_nsec()),
            len: m.len(),
        })
    }

    fn document(dir: &Path) -> Option<Self> {
        Self::file(fs::symlink_metadata(dir.join("artwork.json")).ok()?)
    }
}

pub struct Entry {
    #[cfg(unix)]
    origin: Option<Arc<BrowseOrigin>>,
    id: ArtworkId,
    shown: GalleryArtwork,
    #[cfg(unix)]
    stamp: Stamp,
    title: String,
    folded: String,
    alias: Option<String>,
    stack: Option<Arc<Stack>>,
}

struct Stack {
    name: String,
    folded: String,
}

impl Entry {
    pub fn id(&self) -> &ArtworkId {
        &self.id
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn stack(&self) -> Option<&str> {
        self.stack.as_ref().map(|s| s.name.as_str())
    }

    pub fn dimensions(&self) -> (u32, u32) {
        let a = &self.shown;
        if a.turns.is_multiple_of(2) { (a.width, a.height) } else { (a.height, a.width) }
    }

    pub fn modified_ms(&self) -> i64 {
        self.shown.modified_ms
    }

    fn matches(&self, terms: &[&str], filter: &Filter) -> bool {
        let (w, h) = self.dimensions();
        filter.minimum.is_none_or(|(x, y)| w >= x && h >= y)
            && match filter.scope {
                Scope::All => true,
                Scope::Loose => self.stack.is_none(),
                Scope::Stacked => self.stack.is_some(),
            }
            && terms.iter().all(|term| {
                self.folded.contains(term)
                    || self.alias.as_ref().is_some_and(|s| s.contains(term))
                    || self.stack.as_ref().is_some_and(|s| s.folded.contains(term))
            })
    }

    #[cfg(unix)]
    fn current(&self, root: &str) -> bool {
        let path = Path::new(&self.shown.dir);
        let same_root = match &self.origin {
            Some(origin) => {
                origin.path().as_os_str() == Path::new(root).as_os_str()
                    && origin.identity == self.id.root
                    && origin.check().is_ok()
            }
            None => directory(Path::new(root)) == Some(self.id.root),
        };
        same_root && directory(path) == Some(self.id.member) && Stamp::document(path) == Some(self.stamp)
    }

    /// Worker-side review of the exact published Gallery entry. A changed name,
    /// same-path replacement or new document marker requires a new listing.
    pub(crate) fn review(
        self: &Arc<Self>,
        root: &str,
        retained: Option<Arc<GalleryArtworkReceipt>>,
    ) -> Option<OpenRequest> {
        #[cfg(unix)]
        if !self.current(root) {
            return None;
        }
        let store = ArtworkStore::for_reading(root.to_owned());
        // A selected, hidden row must never acquire a different receipt when
        // the page is rebuilt. Keep the original even if all bytes match.
        let receipt = match retained {
            Some(held) => held,
            None => Arc::new(store.capture_published_artwork_receipt(&self.shown.dir)?),
        };
        if receipt.artwork(&store).as_ref() != Some(&self.shown) {
            return None;
        }
        #[cfg(unix)]
        if !self.current(root) {
            return None;
        }
        Some(OpenRequest { store, receipt, entry: self.clone() })
    }
}

/// One reviewed handoff for the existing ordinary document owner. Retain this
/// through any confirmation, strict opener lease and before/after core open checks.
/// This adapter never opens a CanvasSession or takes over history restoration.
pub struct OpenRequest {
    store: Arc<ArtworkStore>,
    receipt: Arc<GalleryArtworkReceipt>,
    entry: Arc<Entry>,
}

impl OpenRequest {
    pub fn id(&self) -> &ArtworkId {
        self.entry.id()
    }

    pub fn reviewed_path(&self) -> Option<&str> {
        if !self.receipt.still_current(&self.store) {
            return None;
        }
        #[cfg(unix)]
        if !self.entry.current(&self.store.root()) {
            return None;
        }
        Some(self.receipt.path())
    }
}

#[derive(Clone)]
struct Retained {
    id: ArtworkId,
    receipt: Arc<GalleryArtworkReceipt>,
}

/// Single-use worker scan. Cancellation fences publication during listing.
pub struct Scan {
    #[cfg(unix)]
    origin: Option<Arc<BrowseOrigin>>,
    reviewed_only: bool,
    selected: Option<Retained>,
    token: Arc<AtomicBool>,
    root: Arc<str>,
}

pub struct Listing {
    token: Arc<AtomicBool>,
    result: Result<Vec<Arc<Entry>>, Failure>,
}

impl Scan {
    pub fn read(self) -> Listing {
        let result = self.capture();
        Listing { token: self.token, result }
    }

    fn capture(&self) -> Result<Vec<Arc<Entry>>, Failure> {
        let active = || (!self.token.load(Ordering::Acquire)).then_some(()).ok_or(Failure::Cancelled);
        active()?;
        let root = Path::new(&*self.root);
        if !root.is_absolute() {
            return Err(Failure::Incomplete);
        }
        #[cfg(unix)]
        let owner = if let Some(origin) = &self.origin {
            origin.check()?;
            origin.identity
        } else {
            directory(root).ok_or(Failure::Incomplete)?
        };
        #[cfg(windows)]
        let _held_root = hold_root(root).ok_or(Failure::RootUnavailable)?;
        let store = ArtworkStore::for_reading(self.root.to_string());
        let listing = store.list_with_status(None);
        active()?;
        if !listing.complete {
            return Err(Failure::Incomplete);
        }
        let mut entries = Vec::with_capacity(listing.entries.len());
        let mut seen = HashSet::new();
        let mut push = |shown: GalleryArtwork, stack: Option<Arc<Stack>>| {
            active()?;
            let path: Arc<str> = Arc::from(shown.dir.as_str());
            if !seen.insert(path.clone()) {
                return Err(Failure::Changed);
            }
            let offer =
                if let Some(pin) = self.selected.as_ref().filter(|pin| {
                    pin.receipt.path() == shown.dir && pin.receipt.artwork(&store).as_ref() == Some(&shown)
                }) {
                    pin.id.offer
                } else if self.reviewed_only {
                    next_key()?
                } else {
                    0
                };
            #[cfg(unix)]
            let dir = Path::new(&shown.dir);
            let id = ArtworkId {
                path,
                offer,
                #[cfg(unix)]
                root: owner,
                #[cfg(unix)]
                member: directory(dir).ok_or(Failure::Changed)?,
            };
            #[cfg(unix)]
            let stamp = Stamp::document(dir).ok_or(Failure::Changed)?;
            let title = shown.display_name();
            let folded = title.to_lowercase();
            let alias = (shown.name != title).then(|| shown.name.to_lowercase());
            entries.push(Arc::new(Entry {
                #[cfg(unix)]
                origin: self.origin.clone(),
                id,
                shown,
                #[cfg(unix)]
                stamp,
                title,
                folded,
                alias,
                stack,
            }));
            Ok(())
        };
        for row in listing.entries {
            match row {
                GalleryEntry::Artwork { artwork } => push(artwork, None)?,
                GalleryEntry::Stack { name, artworks, .. } => {
                    let stack = Arc::new(Stack { folded: name.to_lowercase(), name });
                    for artwork in artworks {
                        push(artwork, Some(stack.clone()))?;
                    }
                }
            }
        }
        active()?;
        #[cfg(unix)]
        if let Some(origin) = &self.origin {
            origin.check()?;
        } else if directory(root) != Some(owner) {
            return Err(Failure::Changed);
        }
        Ok(entries)
    }
}

pub struct GalleryModel {
    #[cfg(unix)]
    origin: Option<Arc<BrowseOrigin>>,
    reviewed_only: bool,
    retained: Option<Retained>,
    root: Arc<str>,
    pending: Option<Arc<AtomicBool>>,
    state: State,
    entries: Vec<Arc<Entry>>,
    visible: Vec<usize>,
    selected: Option<ArtworkId>,
    filter: Filter,
}

impl GalleryModel {
    #[cfg(unix)]
    pub(crate) fn browse(origin: BrowseOrigin) -> Self {
        let mut model = Self::new(origin.path.clone());
        model.origin = Some(Arc::new(origin));
        model
    }

    pub fn new(root: String) -> Self {
        Self::with_policy(root, false)
    }

    /// Windows always requires an admitted receipt before a row is visible.
    /// Unix can also use this mode to skip optional previews.
    pub(crate) fn with_policy(root: String, reviewed_only: bool) -> Self {
        Self {
            #[cfg(unix)]
            origin: None,
            reviewed_only: reviewed_only || cfg!(windows),
            retained: None,
            root: root.into(),
            pending: None,
            state: State::Idle,
            entries: Vec::new(),
            visible: Vec::new(),
            selected: None,
            filter: Filter::default(),
        }
    }

    pub fn state(&self) -> State {
        self.state
    }
    pub fn count(&self) -> usize {
        self.visible.len()
    }
    pub fn filter(&self) -> &Filter {
        &self.filter
    }
    pub fn selected(&self) -> Option<&ArtworkId> {
        self.selected.as_ref()
    }
    pub(crate) fn root(&self) -> Arc<str> {
        self.root.clone()
    }

    pub fn entry(&self, at: usize) -> Option<&Arc<Entry>> {
        self.entries.get(*self.visible.get(at)?)
    }

    pub fn requires_review(&self) -> bool {
        self.reviewed_only
    }

    pub(crate) fn retained(&self, id: &ArtworkId) -> Option<Arc<GalleryArtworkReceipt>> {
        self.retained.as_ref().filter(|p| &p.id == id).map(|p| p.receipt.clone())
    }

    pub(crate) fn select_row(&mut self, at: usize, review: Option<&OpenRequest>) -> bool {
        if !self.reviewed_only {
            return self.select(at);
        }
        let Some(request) = review else { return false };
        if self.entry(at).is_none_or(|entry| entry.id() != request.id()) || request.reviewed_path().is_none() {
            return false;
        }
        let id = request.id().clone();
        self.retained = Some(Retained { id: id.clone(), receipt: request.receipt.clone() });
        self.selected = Some(id);
        true
    }

    /// A transferred receipt must not re-arm Open on a later filter change.
    pub(crate) fn release_review(&mut self) {
        if self.retained.take().is_some() {
            self.selected = None;
        }
    }

    /// An index alone cannot select a row in reviewed-only mode.
    pub fn select(&mut self, at: usize) -> bool {
        if self.reviewed_only {
            return false;
        }
        let Some(entry) = self.entry(at) else { return false };
        self.selected = Some(entry.id.clone());
        true
    }

    pub fn refresh(&mut self) -> Scan {
        self.cancel();
        self.state = State::Loading;
        self.visible.clear();
        self.entries.clear();
        let token = Arc::new(AtomicBool::new(false));
        self.pending = Some(token.clone());
        Scan {
            #[cfg(unix)]
            origin: self.origin.clone(),
            token,
            root: self.root.clone(),
            reviewed_only: self.reviewed_only,
            selected: self.retained.clone(),
        }
    }

    pub fn cancel(&mut self) {
        if let Some(token) = self.pending.take() {
            token.store(true, Ordering::Release);
            self.state = State::Failed(Failure::Cancelled);
        }
    }

    pub fn publish(&mut self, listing: Listing) -> bool {
        if !self.pending.as_ref().is_some_and(|token| Arc::ptr_eq(token, &listing.token)) {
            return false;
        }
        self.pending = None;
        // A successful scan may have waited in the UI queue. Verify the
        // accepted identity again before exposing even the first title.
        let result = listing.result;
        #[cfg(unix)]
        let result = match &self.origin {
            Some(origin) => origin.check().and(result),
            None => result,
        };
        match result {
            Ok(entries) => {
                self.entries = entries;
                if self.selected.as_ref().is_some_and(|id| !self.entries.iter().any(|row| row.id() == id)) {
                    self.selected = None;
                    self.retained = None;
                }
                self.rebuild();
            }
            #[cfg(unix)]
            Err(Failure::FolderChanged) => {
                self.selected = None;
                self.retained = None;
                self.state = State::Failed(Failure::FolderChanged);
            }
            Err(error) => self.state = State::Failed(error),
        }
        true
    }

    pub fn set_filter(&mut self, filter: Filter) -> bool {
        if self.filter == filter {
            return false;
        }
        self.filter = filter;
        if matches!(self.state, State::Ready | State::Empty | State::NoMatches) {
            self.rebuild();
        }
        true
    }

    fn rebuild(&mut self) {
        self.visible.clear();
        let query = self.filter.query.to_lowercase();
        let terms: Vec<_> = query.split_whitespace().collect();
        let entries = &self.entries;
        self.visible
            .extend(entries.iter().enumerate().filter_map(|(i, row)| row.matches(&terms, &self.filter).then_some(i)));
        // Stable sort keeps the core order for equal times and equal display titles.
        match self.filter.sort {
            Sort::Gallery => {}
            Sort::Recent => self.visible.sort_by_key(|&i| entries.get(i).map(|e| std::cmp::Reverse(e.modified_ms()))),
            Sort::Title => self.visible.sort_by_key(|&i| entries.get(i).map(|e| &e.folded)),
        }
        self.state = if entries.is_empty() {
            State::Empty
        } else if self.visible.is_empty() {
            State::NoMatches
        } else {
            State::Ready
        };
    }
}

impl Drop for GalleryModel {
    fn drop(&mut self) {
        self.cancel();
    }
}
