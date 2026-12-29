//! Read-only Unix Gallery projection. The source of an ordinary open is a core Gallery
//! receipt, never a Finder row, preview, filename inferred from a title, or list offset.

use menrva_core::{ArtworkStore, GalleryArtwork, GalleryArtworkReceipt, GalleryEntry};
use std::{
    collections::HashSet,
    fs,
    os::unix::fs::MetadataExt,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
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

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
struct Directory(u64, u64);

fn directory(path: &Path) -> Option<Directory> {
    let m = fs::symlink_metadata(path).ok()?;
    (m.is_dir() && m.ino() != 0).then(|| Directory(m.dev(), m.ino()))
}

/// Logical identity survives changed titles/times, but not replacement of a directory.
/// It is never sufficient authority to open the artwork.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct ArtworkId {
    path: Arc<str>,
    root: Directory,
    member: Directory,
}

impl ArtworkId {
    /// Stable GPUI element key, independent of sorting and localized names.
    pub fn widget_key(&self) -> String {
        format!("gallery-{}-{}-{}-{}", self.root.0, self.root.1, self.member.0, self.member.1)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Stamp {
    device: u64,
    inode: u64,
    changed: (i64, i64),
    modified: (i64, i64),
    pub(crate) len: u64,
}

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
    id: ArtworkId,
    shown: GalleryArtwork,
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

    fn current(&self, root: &str) -> bool {
        let path = Path::new(&self.shown.dir);
        directory(Path::new(root)) == Some(self.id.root)
            && directory(path) == Some(self.id.member)
            && Stamp::document(path) == Some(self.stamp)
    }

    /// Worker-side review of the exact published Gallery entry. A changed name,
    /// same-path replacement or new document marker requires a new listing.
    pub(crate) fn review(self: &Arc<Self>, root: &str) -> Option<OpenRequest> {
        if !self.current(root) {
            return None;
        }
        let store = ArtworkStore::for_reading(root.to_owned());
        let receipt = store.capture_published_artwork_receipt(&self.shown.dir)?;
        if receipt.artwork(&store).as_ref() != Some(&self.shown) || !self.current(root) {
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
    receipt: GalleryArtworkReceipt,
    entry: Arc<Entry>,
}

impl OpenRequest {
    pub fn id(&self) -> &ArtworkId {
        self.entry.id()
    }

    pub fn reviewed_path(&self) -> Option<&str> {
        (self.receipt.still_current(&self.store) && self.entry.current(&self.store.root())).then(|| self.receipt.path())
    }
}

/// A single-use capture. Cancellation fences publication even while the core's
/// synchronous list call is running. Never call read on the UI thread.
pub struct Scan {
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
        let owner = directory(root).ok_or(Failure::Incomplete)?;
        let listing = ArtworkStore::for_reading(self.root.to_string()).list_with_status(None);
        active()?;
        if !listing.complete {
            return Err(Failure::Incomplete);
        }
        let mut entries = Vec::with_capacity(listing.entries.len());
        let mut seen = HashSet::new();
        let mut push = |shown: GalleryArtwork, stack: Option<Arc<Stack>>| {
            active()?;
            let dir = Path::new(&shown.dir);
            let id = ArtworkId {
                path: Arc::from(shown.dir.as_str()),
                root: owner,
                member: directory(dir).ok_or(Failure::Changed)?,
            };
            if !seen.insert(id.clone()) {
                return Err(Failure::Changed);
            }
            let stamp = Stamp::document(dir).ok_or(Failure::Changed)?;
            let title = shown.display_name();
            let folded = title.to_lowercase();
            let alias = (shown.name != title).then(|| shown.name.to_lowercase());
            entries.push(Arc::new(Entry { id, shown, stamp, title, folded, alias, stack }));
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
        if directory(root) != Some(owner) {
            return Err(Failure::Changed);
        }
        Ok(entries)
    }
}

pub struct GalleryModel {
    root: Arc<str>,
    pending: Option<Arc<AtomicBool>>,
    state: State,
    entries: Vec<Arc<Entry>>,
    visible: Vec<usize>,
    selected: Option<ArtworkId>,
    filter: Filter,
}

impl GalleryModel {
    pub fn new(root: String) -> Self {
        Self {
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

    pub fn select(&mut self, at: usize) -> bool {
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
        Scan { token, root: self.root.clone() }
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
        match listing.result {
            Ok(entries) => {
                self.entries = entries;
                if self.selected.as_ref().is_some_and(|id| !self.entries.iter().any(|row| row.id() == id)) {
                    self.selected = None;
                }
                self.rebuild();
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
