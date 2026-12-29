//! Declarative Gallery entity state for GPUI. UI events carry a page token;
//! capture and PNG decoding run on background workers, admission on the entity.
//! No disk cache or canvas session is owned here.

use crate::gallery_model::{ArtworkId, Entry, Failure, Filter, GalleryModel, Listing, OpenRequest, Scan, State};
#[cfg(unix)]
use crate::gallery_model::{BrowseOrigin, Stamp};
use menrva_core::GalleryArtworkReceipt;
use std::sync::{
    Arc, Weak,
    atomic::{AtomicBool, Ordering},
};
#[cfg(unix)]
use std::{
    fs,
    io::{self, Read},
    path::Path,
};

pub const PAGE_ROWS: usize = 8;
#[cfg(unix)]
const MAX_ENCODED: u64 = 8 << 20;
#[cfg(unix)]
const MAX_SIDE: u32 = 1024;
#[cfg(unix)]
const MAX_DECODED: usize = 4 << 20;

#[derive(Clone, Debug)]
pub struct RowToken {
    page: Arc<AtomicBool>,
    index: usize,
}

impl PartialEq for RowToken {
    fn eq(&self, other: &Self) -> bool {
        self.index == other.index && Arc::ptr_eq(&self.page, &other.page)
    }
}
impl Eq for RowToken {}

/// Straight RGBA from the existing, already oriented saved Gallery thumbnail.
/// Never substitute private layer pixels or generate a replacement here.
pub struct Pixels {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

pub enum Preview {
    Pending,
    Ready(Pixels),
    Missing,
    Unreadable,
    /// The saved preview cannot be pinned independently on this backend.
    Unavailable,
    Changed,
    HandedOff,
}

struct Cell {
    row: Arc<Entry>,
    preview: Preview,
    review: Option<OpenRequest>,
}

/// Immutable visible data plus the exact interaction identity for this frame.
pub struct Row<'a> {
    pub token: RowToken,
    pub artwork: &'a Entry,
    pub preview: &'a Preview,
    pub selected: bool,
    pub can_open: bool,
}

pub struct GalleryView {
    model: GalleryModel,
    first: usize,
    page: Arc<AtomicBool>,
    cells: Vec<Cell>,
    // An abandoned task or completion releases its permit. Even an old page
    // still decoding counts toward the global one-in-flight limit for this view.
    busy: Weak<()>,
    #[cfg(target_os = "linux")]
    epoch: Option<Arc<()>>,
}

impl GalleryView {
    #[cfg(unix)]
    pub(crate) fn browse(origin: BrowseOrigin) -> Self {
        Self::from_model(GalleryModel::browse(origin), true)
    }

    pub fn new(root: String) -> Self {
        Self::from_model(GalleryModel::new(root), false)
    }

    /// Use core-held document receipts without opening optional preview files.
    pub fn reviewed_rows(root: String) -> Self {
        Self::from_model(GalleryModel::with_policy(root, true), false)
    }

    fn from_model(model: GalleryModel, _scoped: bool) -> Self {
        Self {
            model,
            first: 0,
            page: Arc::new(AtomicBool::new(false)),
            cells: Vec::new(),
            busy: Weak::new(),
            #[cfg(target_os = "linux")]
            epoch: _scoped.then(|| Arc::new(())),
        }
    }

    pub fn state(&self) -> State {
        self.model.state()
    }
    pub fn count(&self) -> usize {
        self.model.count()
    }
    pub fn first(&self) -> usize {
        self.first
    }
    pub fn selected(&self) -> Option<&ArtworkId> {
        self.model.selected()
    }
    pub fn filter(&self) -> &Filter {
        self.model.filter()
    }

    pub fn requires_review(&self) -> bool {
        self.model.requires_review()
    }

    /// In reviewed-only mode even the first actionable label must come from
    /// a pinned publication. Never display or select an unchecked header.
    pub fn rows(&self) -> impl Iterator<Item = Row<'_>> {
        self.cells.iter().enumerate().filter_map(|(index, cell)| {
            if self.requires_review() && cell.review.is_none() {
                return None;
            }
            let selected = Some(cell.row.id()) == self.selected();
            Some(Row {
                token: RowToken { page: self.page.clone(), index },
                artwork: &cell.row,
                preview: &cell.preview,
                selected,
                can_open: selected && cell.review.is_some(),
            })
        })
    }

    pub fn refresh(&mut self) -> Scan {
        let scan = self.model.refresh();
        self.replace_page(0);
        scan
    }

    pub fn cancel_refresh(&mut self) {
        self.model.cancel();
    }

    pub fn publish(&mut self, listing: Listing) -> bool {
        if !self.model.publish(listing) {
            return false;
        }
        self.reveal_selection();
        true
    }

    /// Only committed search text enters the projection.
    pub fn set_filter(&mut self, filter: Filter) -> bool {
        if !self.model.set_filter(filter) {
            return false;
        }
        self.reveal_selection();
        true
    }

    fn reveal_selection(&mut self) {
        let selected = self
            .selected()
            .and_then(|id| (0..self.count()).find(|&i| self.model.entry(i).is_some_and(|e| e.id() == id)));
        self.replace_page(selected.unwrap_or_default() / PAGE_ROWS * PAGE_ROWS);
    }

    pub fn show_page(&mut self, number: usize) -> bool {
        let Some(first) = number.checked_mul(PAGE_ROWS) else { return false };
        if first >= self.count() || first == self.first {
            return false;
        }
        self.replace_page(first);
        true
    }

    fn replace_page(&mut self, first: usize) {
        #[cfg(target_os = "linux")]
        if let Some(epoch) = self.epoch.as_mut() {
            *epoch = Arc::new(());
        }
        self.page.store(true, Ordering::Release);
        self.page = Arc::new(AtomicBool::new(false));
        self.first = first;
        self.cells.clear();
        for i in first..first.saturating_add(PAGE_ROWS).min(self.count()) {
            if let Some(row) = self.model.entry(i) {
                self.cells.push(Cell { row: row.clone(), preview: Preview::Pending, review: None });
            }
        }
    }

    pub fn select(&mut self, token: &RowToken) -> bool {
        if !Arc::ptr_eq(&self.page, &token.page) {
            return false;
        }
        let Some(cell) = self.cells.get_mut(token.index) else { return false };
        let Some(at) = self.first.checked_add(token.index) else { return false };
        #[cfg(target_os = "linux")]
        let changed = self.model.selected() != Some(cell.row.id());
        let selected = self.model.select_row(at, cell.review.as_ref());
        #[cfg(target_os = "linux")]
        if selected
            && changed
            && let Some(epoch) = self.epoch.as_mut()
        {
            *epoch = Arc::new(());
        }
        if !selected && self.model.requires_review() && cell.review.take().is_some() {
            cell.preview = Preview::Changed;
        }
        selected
    }

    /// Transfer the receipt once. The ordinary desktop owner still has to
    /// take the strict opener lease, handle recovery and recheck after opening.
    pub fn take_open(&mut self, token: &RowToken) -> Result<OpenRequest, Failure> {
        if !Arc::ptr_eq(&self.page, &token.page) {
            return Err(Failure::Changed);
        }
        let cell = self.cells.get_mut(token.index).ok_or(Failure::Changed)?;
        if self.model.selected() != Some(cell.row.id()) {
            return Err(Failure::Changed);
        }
        let request = cell.review.take().ok_or(Failure::Changed)?;
        self.model.release_review();
        if request.reviewed_path().is_none() {
            cell.preview = Preview::Changed;
            return Err(Failure::Changed);
        }
        cell.preview = Preview::HandedOff;
        Ok(request)
    }

    pub fn next_thumbnail(&mut self) -> Option<ThumbnailJob> {
        if self.busy.upgrade().is_some() {
            return None;
        }
        let (index, cell) = self.cells.iter().enumerate().find(|(_, c)| matches!(c.preview, Preview::Pending))?;
        let permit = Arc::new(());
        self.busy = Arc::downgrade(&permit);
        Some(ThumbnailJob {
            permit,
            token: RowToken { page: self.page.clone(), index },
            row: cell.row.clone(),
            retained: self.model.retained(cell.row.id()),
            reviewed_only: self.requires_review(),
            root: self.model.root(),
        })
    }

    /// Reject late results including a same-name replacement while the
    /// completed message was waiting. A stale cell needs an explicit refresh.
    pub fn publish_thumbnail(&mut self, reply: ThumbnailReply) -> bool {
        if !Arc::ptr_eq(&self.page, &reply.token.page) || !self.busy.ptr_eq(&Arc::downgrade(&reply.permit)) {
            return false;
        }
        let Some(cell) = self.cells.get_mut(reply.token.index) else { return false };
        let Some((review, stamp, preview)) = reply.content else {
            cell.preview = Preview::Changed;
            return false;
        };
        let Some(_path) = review.reviewed_path() else {
            cell.preview = Preview::Changed;
            return false;
        };
        cell.preview = match stamp {
            Observation::NotRequested => preview,
            #[cfg(unix)]
            other => {
                if observe(Path::new(_path)) == other {
                    preview
                } else {
                    Preview::Changed
                }
            }
        };
        // An unusable or missing optional thumbnail cannot veto a valid open.
        cell.review = Some(review);
        !matches!(cell.preview, Preview::Changed)
    }
}

/// Separate from row activation. A roster may compare visually equal
/// after A -> B -> A. Only the pane holds a strong selection epoch.
#[cfg(all(target_os = "linux", any(feature = "core-adapter", test)))]
pub(crate) struct BrowsePick {
    row: RowToken,
    epoch: Weak<()>,
    artwork: ArtworkId,
}

#[cfg(all(target_os = "linux", any(feature = "core-adapter", test)))]
impl GalleryView {
    fn mounted_at(&self, root: &Path) -> bool {
        self.epoch.is_some() && Path::new(&*self.model.root()).as_os_str() == root.as_os_str()
    }

    fn browse_pick(&self, root: &Path) -> Option<BrowsePick> {
        if !self.mounted_at(root) {
            return None;
        }
        let row = self.rows().find(|row| row.can_open)?;
        Some(BrowsePick {
            row: row.token,
            epoch: Arc::downgrade(self.epoch.as_ref()?),
            artwork: row.artwork.id().clone(),
        })
    }

    fn take_browse(
        &mut self,
        pick: BrowsePick,
        root: &Path,
    ) -> io::Result<(OpenRequest, crate::gallery_open_bridge::selected::Source)> {
        let stale = || io::Error::other("Gallery selection changed");
        if !self.mounted_at(root)
            || !Arc::ptr_eq(&self.page, &pick.row.page)
            || pick.epoch.strong_count() == 0
            || self.selected() != Some(&pick.artwork)
        {
            return Err(stale());
        }
        let review = self.cells.get(pick.row.index).and_then(|cell| cell.review.as_ref()).ok_or_else(stale)?;
        if review.id() != &pick.artwork {
            return Err(stale());
        }
        let path = Path::new(review.reviewed_path().ok_or_else(stale)?);
        let source = crate::gallery_open_bridge::selected::Source::arm(root, path, pick.epoch)?;
        // Transfer the exact original review once, checking it again
        // after installing the watches. Never acquire a fresh review here.
        let request = self.take_open(&pick.row).map_err(|_| stale())?;
        if !source.current() {
            return Err(stale());
        }
        Ok((request, source))
    }
}

/// A one-shot scroll request. No child ordinal or Open permission crosses renders.
#[cfg(any(feature = "core-adapter", test))]
struct SelectionReveal {
    page: Arc<AtomicBool>,
    id: ArtworkId,
}

#[cfg(any(feature = "core-adapter", test))]
impl SelectionReveal {
    fn capture(view: &GalleryView) -> Option<Self> {
        let id = view.selected()?;
        let cell = view.cells.iter().find(|cell| cell.row.id() == id)?;
        if view.requires_review() && cell.review.is_none() && !matches!(cell.preview, Preview::Pending) {
            return None;
        }
        Some(Self { page: view.page.clone(), id: id.clone() })
    }

    fn resolve(&self, view: &GalleryView) -> Option<usize> {
        if !Arc::ptr_eq(&self.page, &view.page) {
            return None;
        }
        // A refused review can leave gaps in the underlying page slots.
        view.rows().position(|row| row.selected && row.artwork.id() == &self.id)
    }

    /// Wait only for this page's still-selected pending review. Rejection,
    /// handoff, page retirement and selection changes retire the request.
    fn poll(slot: &mut Option<Self>, view: &GalleryView) -> Option<usize> {
        let request = slot.take()?;
        if !Arc::ptr_eq(&request.page, &view.page) || view.selected() != Some(&request.id) {
            return None;
        }
        let position = request.resolve(view);
        if position.is_none()
            && view.cells.iter().any(|cell| cell.row.id() == &request.id && matches!(cell.preview, Preview::Pending))
        {
            *slot = Some(request);
        }
        position
    }
}

#[cfg(any(feature = "core-adapter", test))]
impl GalleryView {
    fn page_label(&self) -> Option<String> {
        let count = self.count();
        if count == 0 {
            return None;
        }
        // Reviewed pages may hide every slot while checks are pending or
        // after a refusal. Inventory still controls Previous and Next.
        if self.requires_review() {
            let page = self.first() / PAGE_ROWS + 1;
            let pages = count.div_ceil(PAGE_ROWS);
            let shown = self.rows().count();
            return Some(format!("Page {page} of {pages} · {shown} shown"));
        }
        Some(format!("{}–{} of {count}", self.first() + 1, (self.first() + PAGE_ROWS).min(count)))
    }

    fn status_message(&self, reading: bool) -> String {
        match self.state() {
            State::Loading => "Reading saved artwork…",
            State::Idle => "Refresh to load saved artwork.",
            State::Empty => "No saved artwork to show.",
            State::NoMatches => "No matching artwork. Reset the filters to see all artwork.",
            #[cfg(unix)]
            State::Failed(Failure::FolderChanged) => {
                "The Gallery folder changed or is unavailable. Go Back, then choose Browse Gallery again."
            }
            State::Failed(Failure::Cancelled) if reading => "Cancelling the gallery scan…",
            State::Failed(Failure::Cancelled) => "Gallery scan cancelled. Refresh to try again.",
            #[cfg(windows)]
            State::Failed(Failure::RootUnavailable) => {
                "Gallery unavailable. Choose an accessible drive folder without redirection."
            }
            State::Failed(_) => "Couldn’t read the complete gallery. Check the folder and refresh.",
            State::Ready => {
                let mut messages = Vec::new();
                if self.requires_review() {
                    messages.push("Saved previews are unavailable. Only verified artwork is shown.");
                    if self.cells.iter().any(|c| matches!(c.preview, Preview::Pending)) {
                        messages.push("Checking saved artwork…");
                    }
                }
                // A changed optional thumbnail can still have a valid
                // document receipt. Never describe it as a failed review.
                if self.cells.iter().any(|c| c.review.is_none() && matches!(c.preview, Preview::Changed)) {
                    messages.push("Some artwork changed or couldn’t be verified. Refresh to review it again.");
                }
                if self.cells.iter().any(|c| matches!(c.preview, Preview::HandedOff)) {
                    messages.push("Open requested. Refresh to review the artwork again.");
                }
                return messages.join(" ");
            }
        }
        .to_owned()
    }
}

impl Drop for GalleryView {
    fn drop(&mut self) {
        self.page.store(true, Ordering::Release);
    }
}

pub struct ThumbnailJob {
    retained: Option<Arc<GalleryArtworkReceipt>>,
    reviewed_only: bool,
    permit: Arc<()>,
    token: RowToken,
    row: Arc<Entry>,
    root: Arc<str>,
}

pub struct ThumbnailReply {
    permit: Arc<()>,
    token: RowToken,
    content: Option<(OpenRequest, Observation, Preview)>,
}

impl ThumbnailJob {
    pub fn cancelled(&self) -> bool {
        self.token.page.load(Ordering::Acquire)
    }

    pub fn read(mut self) -> ThumbnailReply {
        let content = self.read_current();
        ThumbnailReply { permit: self.permit, token: self.token, content }
    }

    fn read_current(&mut self) -> Option<(OpenRequest, Observation, Preview)> {
        if self.cancelled() {
            return None;
        }
        let review = self.row.review(&self.root, self.retained.take())?;
        if self.cancelled() {
            return None;
        }
        #[cfg(unix)]
        if !self.reviewed_only {
            return self.saved_thumbnail(review);
        }
        self.reviewed_only.then_some((review, Observation::NotRequested, Preview::Unavailable))
    }

    #[cfg(unix)]
    fn saved_thumbnail(&self, review: OpenRequest) -> Option<(OpenRequest, Observation, Preview)> {
        let dir = Path::new(review.reviewed_path()?);
        let before = observe(dir);
        let preview = match before {
            Observation::NotRequested => return None,
            Observation::Missing => Preview::Missing,
            Observation::Rejected => Preview::Unreadable,
            Observation::File(stamp) => match decode(dir, stamp, &self.token.page) {
                Some(image) => Preview::Ready(image),
                None => Preview::Unreadable,
            },
        };
        if self.cancelled() || review.reviewed_path().is_none() {
            return None;
        }
        let preview = if observe(dir) == before { preview } else { Preview::Changed };
        Some((review, before, preview))
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Observation {
    NotRequested,
    #[cfg(unix)]
    Missing,
    #[cfg(unix)]
    Rejected,
    #[cfg(unix)]
    File(Stamp),
}

#[cfg(unix)]
fn observe(dir: &Path) -> Observation {
    match fs::symlink_metadata(dir.join("thumbnail.png")) {
        Ok(meta) => Stamp::file(meta).map_or(Observation::Rejected, Observation::File),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Observation::Missing,
        Err(_) => Observation::Rejected,
    }
}

#[cfg(unix)]
fn decode(dir: &Path, stamp: Stamp, cancelled: &AtomicBool) -> Option<Pixels> {
    use rustix::fs::{Mode, OFlags, open, openat};
    if !(33..=MAX_ENCODED).contains(&stamp.len) || cancelled.load(Ordering::Acquire) {
        return None;
    }
    let flags = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK;
    let parent = open(dir, flags | OFlags::DIRECTORY, Mode::empty()).ok()?;
    let mut file = fs::File::from(openat(&parent, "thumbnail.png", flags, Mode::empty()).ok()?);
    if Stamp::file(file.metadata().ok()?) != Some(stamp) {
        return None;
    }
    let mut bytes = vec![0; usize::try_from(stamp.len).ok()?];
    for piece in bytes.chunks_mut(64 * 1024) {
        if cancelled.load(Ordering::Acquire) {
            return None;
        }
        file.read_exact(piece).ok()?;
    }
    if Stamp::file(file.metadata().ok()?) != Some(stamp) || cancelled.load(Ordering::Acquire) {
        return None;
    }
    // Reject oversized IHDR before decoder allocations, just as the supported
    // Gallery does. No input-controlled growth, metadata expansion or animation.
    let width = u32::from_be_bytes(bytes.get(16..20)?.try_into().ok()?);
    let height = u32::from_be_bytes(bytes.get(20..24)?.try_into().ok()?);
    if !(1..=MAX_SIDE).contains(&width) || !(1..=MAX_SIDE).contains(&height) {
        return None;
    }
    let mut decoder = png::Decoder::new(io::Cursor::new(bytes));
    decoder.set_ignore_iccp_chunk(true);
    decoder.set_ignore_text_chunk(true);
    decoder.set_limits(png::Limits { bytes: 16 << 20 });
    decoder.set_transformations(png::Transformations::normalize_to_color8() | png::Transformations::ALPHA);
    let mut reader = decoder.read_info().ok()?;
    let info = reader.info();
    if (info.width, info.height) != (width, height) || info.animation_control.is_some() {
        return None;
    }
    let len = reader.output_buffer_size()?;
    if len > MAX_DECODED || cancelled.load(Ordering::Acquire) {
        return None;
    }
    let mut rgba = vec![0; len];
    let frame = reader.next_frame(&mut rgba).ok()?;
    if (frame.width, frame.height) != (width, height) || frame.buffer_size() != len {
        return None;
    }
    let count = usize::try_from(width.checked_mul(height)?).ok()?;
    let rgba = match frame.color_type {
        png::ColorType::Rgba if len == count.checked_mul(4)? => rgba,
        png::ColorType::GrayscaleAlpha if len == count.checked_mul(2)? => {
            rgba.as_chunks::<2>().0.iter().flat_map(|&[g, a]| [g, g, g, a]).collect()
        }
        _ => return None,
    };
    Some(Pixels { width, height, rgba })
}

// This adapter is separately reviewable from the declarative projection.
// At 440 points the split layout leaves at least 96 for a complete
// artwork row even with two capped strips and a half-height notice.
#[cfg(any(feature = "core-adapter", test))]
fn single_flow(width: f32, height: f32, rem: f32) -> bool {
    let scale = (rem / 16.).max(1.);
    width < 480. * scale || height < 440. * scale
}

#[cfg(any(feature = "core-adapter", test))]
fn reveal_delta(top: f32, bottom: f32, row_top: f32, row_bottom: f32) -> f32 {
    if row_top < top || row_bottom - row_top > bottom - top {
        top - row_top
    } else if row_bottom > bottom {
        bottom - row_bottom
    } else {
        0.
    }
}

/// Semantic Browse controls for Studio's single focus registry. No native
/// focus handles, thumbnail buffers or document-open permissions are retained.
#[cfg(any(feature = "core-adapter", test))]
pub mod browse {
    use super::*;
    use crate::gallery_model::{Scope, Sort};

    #[derive(Clone, Debug, Eq, PartialEq, Hash)]
    pub enum BrowseKey {
        Control(&'static str),
        Artwork(ArtworkId),
    }

    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    pub(super) enum Action {
        Cancel,
        Refresh,
        Sort(Sort),
        Scope(Scope),
        Reset,
        Page(usize),
    }

    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    pub struct BrowseButton {
        pub id: &'static str,
        pub label: &'static str,
        pub hint: Option<&'static str>,
        pub(super) action: Action,
    }

    #[derive(Clone, Debug, Eq, PartialEq)]
    pub struct BrowseRow {
        pub id: ArtworkId,
        pub title: String,
        pub description: String,
        pub selected: bool,
        token: RowToken,
    }

    /// The toolbar title precedes the buttons. The footer's count, when
    /// present, precedes the pager. The ListBox contains only these rows.
    #[derive(Clone)]
    pub struct BrowseRoster {
        flow: bool,
        page: Arc<AtomicBool>,
        tools: Vec<BrowseButton>,
        rows: Vec<BrowseRow>,
        status: String,
        count: Option<String>,
        pager: Vec<BrowseButton>,
    }

    impl PartialEq for BrowseRoster {
        fn eq(&self, other: &Self) -> bool {
            Arc::ptr_eq(&self.page, &other.page)
                && self.flow == other.flow
                && self.tools == other.tools
                && self.rows == other.rows
                && self.status == other.status
                && self.count == other.count
                && self.pager == other.pager
        }
    }
    impl Eq for BrowseRoster {}

    pub(super) enum Request {
        Button(Action),
        Select(RowToken),
    }

    impl BrowseRoster {
        /// Continuity is sufficient only to reuse list handles. All commands
        /// still need the entire live roster and the exact entity.
        pub fn same_live_page(&self, other: &Self) -> bool {
            Arc::ptr_eq(&self.page, &other.page) && !self.page.load(Ordering::Acquire)
        }

        /// A single outer scroll owns the viewport in short/narrow panes.
        /// Do not use direct-row reveal on the outer controls/list/footer.
        pub fn single_flow(&self) -> bool {
            self.flow
        }
        pub fn tools(&self) -> &[BrowseButton] {
            &self.tools
        }
        pub fn rows(&self) -> &[BrowseRow] {
            &self.rows
        }
        pub fn status_label(&self) -> Option<&str> {
            (!self.status.is_empty()).then_some(self.status.as_str())
        }
        pub fn count_label(&self) -> Option<&str> {
            self.count.as_deref()
        }
        pub fn pager(&self) -> &[BrowseButton] {
            &self.pager
        }

        pub(super) fn capture(view: &GalleryView, reading: bool, has_opener: bool, flow: bool) -> Option<Self> {
            if has_opener {
                return None;
            }
            let rows = view
                .rows()
                .map(|row| BrowseRow {
                    id: row.artwork.id().clone(),
                    title: row.artwork.title().to_owned(),
                    description: details(row.artwork),
                    selected: row.selected,
                    token: row.token,
                })
                .collect();
            Some(Self {
                page: view.page.clone(),
                flow,
                tools: tools(view, reading).collect(),
                rows,
                status: view.status_message(reading),
                count: view.page_label(),
                pager: pager(view).collect(),
            })
        }

        /// Validate the entire visible snapshot and resolve to the real current
        /// row token. The display ordinal is never an underlying cell index.
        pub(super) fn resolve(&self, current: &Self, key: &BrowseKey) -> Option<Request> {
            if self != current || self.page.load(Ordering::Acquire) {
                return None;
            }
            match key {
                BrowseKey::Control(id) => current
                    .tools
                    .iter()
                    .chain(&current.pager)
                    .find(|button| button.id == *id)
                    .map(|button| Request::Button(button.action)),
                BrowseKey::Artwork(id) => {
                    let row = current.rows.iter().find(|row| &row.id == id)?;
                    Some(Request::Select(row.token.clone()))
                }
            }
        }
    }

    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    pub(super) enum Group {
        Tools,
        Rows,
        Pager,
    }

    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    pub(super) struct Target {
        pub group: Group,
        pub index: usize,
        pub children: usize,
    }

    /// One bounded sequence shared by decoration and measured Flow reveal.
    /// Decorations consume it in order, including through review gaps.
    pub(super) struct Plan {
        keys: std::vec::IntoIter<BrowseKey>,
        pub target: Option<Target>,
    }

    impl Plan {
        pub fn prepare(
            expected: &BrowseRoster,
            current: &BrowseRoster,
            flow: bool,
            reveal: Option<&BrowseKey>,
        ) -> Option<Self> {
            if !expected.same_live_page(current)
                || expected != current
                || flow != current.flow
                || (!flow && reveal.is_some())
            {
                return None;
            }
            let mut keys = Vec::new();
            let mut target = None;
            let mut push = |key, group, index, children| {
                if keys.contains(&key) {
                    return None;
                }
                if reveal == Some(&key) {
                    target = Some(Target { group, index, children });
                }
                keys.push(key);
                Some(())
            };
            for (i, button) in current.tools.iter().enumerate() {
                push(BrowseKey::Control(button.id), Group::Tools, i + 1, current.tools.len() + 1)?;
            }
            for (i, row) in current.rows.iter().enumerate() {
                push(BrowseKey::Artwork(row.id.clone()), Group::Rows, i, current.rows.len())?;
            }
            let count = usize::from(current.count.is_some());
            for (i, button) in current.pager.iter().enumerate() {
                push(BrowseKey::Control(button.id), Group::Pager, i + count, current.pager.len() + count)?;
            }
            if reveal.is_some() && target.is_none() {
                return None;
            }
            Some(Self { keys: keys.into_iter(), target })
        }

        pub fn decorate<T, U>(
            &mut self,
            key: BrowseKey,
            base: T,
            decorate: &dyn Fn(T, &BrowseKey) -> Option<U>,
        ) -> Option<U> {
            if self.keys.next()? != key {
                return None;
            }
            decorate(base, &key)
        }

        pub fn finished(self) -> bool {
            self.keys.len() == 0
        }
    }

    /// GPUI measures these nested children with the outer offset applied.
    pub(super) fn flow_y(top: f32, bottom: f32, start: f32, end: f32, offset: f32, max: f32) -> Option<f32> {
        if ![top, bottom, start, end, offset, max].into_iter().all(f32::is_finite)
            || top >= bottom
            || start >= end
            || max <= 0.
            || offset > 0.
            || offset < -max
        {
            return None;
        }
        let next = (offset + reveal_delta(top, bottom, start, end)).clamp(-max, 0.);
        (next != offset).then_some(next)
    }

    pub(super) fn details(artwork: &Entry) -> String {
        let (width, height) = artwork.dimensions();
        let mut details = format!("{width} × {height}");
        if let Some(stack) = artwork.stack() {
            details.push_str("  ·  ");
            details.push_str(stack);
        }
        details
    }

    fn button(id: &'static str, label: &'static str, action: Action) -> BrowseButton {
        BrowseButton { id, label, hint: None, action }
    }

    pub(super) fn tools(view: &GalleryView, reading: bool) -> impl Iterator<Item = BrowseButton> + use<> {
        let filter = view.filter();
        let scan = if view.state() == State::Loading {
            Some(button("gallery-cancel", "Cancel loading", Action::Cancel))
        } else if !reading {
            Some(button("gallery-refresh", "Refresh gallery", Action::Refresh))
        } else {
            None
        };
        let (sort_label, sort_hint, next_sort) = match filter.sort {
            Sort::Gallery => ("Sort · Gallery order", "Activate to sort by most recent.", Sort::Recent),
            Sort::Recent => ("Sort · Most recent", "Activate to sort by title.", Sort::Title),
            Sort::Title => ("Sort · Title", "Activate to restore Gallery order.", Sort::Gallery),
        };
        let (scope_label, scope_hint, next_scope) = match filter.scope {
            Scope::All => ("Show · All artwork", "Activate to show artwork outside stacks.", Scope::Loose),
            Scope::Loose => ("Show · Outside stacks", "Activate to show artwork in stacks.", Scope::Stacked),
            Scope::Stacked => ("Show · In stacks", "Activate to show all artwork.", Scope::All),
        };

        let sort = BrowseButton {
            id: "gallery-sort",
            label: sort_label,
            hint: Some(sort_hint),
            action: Action::Sort(next_sort),
        };
        let scope = BrowseButton {
            id: "gallery-scope",
            label: scope_label,
            hint: Some(scope_hint),
            action: Action::Scope(next_scope),
        };
        let reset = (filter != &Filter::default()).then_some(button("gallery-clear", "Reset filters", Action::Reset));
        let buttons = [scan, Some(sort), Some(scope), reset];
        #[cfg(unix)]
        let buttons = if view.state() == State::Failed(Failure::FolderChanged) { [None; 4] } else { buttons };
        buttons.into_iter().flatten()
    }

    pub(super) fn pager(view: &GalleryView) -> impl Iterator<Item = BrowseButton> + use<> {
        let page = view.first() / PAGE_ROWS;
        let previous = page.checked_sub(1).map(|n| button("gallery-prev", "Previous page", Action::Page(n)));
        let next = (view.first() + PAGE_ROWS < view.count()).then_some(button(
            "gallery-next",
            "Next page",
            Action::Page(page + 1),
        ));
        [previous, next].into_iter().flatten()
    }
}

#[cfg(feature = "core-adapter")]
pub mod native {
    use super::browse::{Action, BrowseButton, BrowseKey, BrowseRoster, Request};
    use super::browse::{Group, Plan, Target};
    use super::*;
    use crate::studio_theme::{ChromeMetrics, ChromeTokens, EdgeRole, SurfaceRole, TextRole, Theme, native::colour};
    use gpui::{App, ObjectFit, RenderImage, Role, ScrollHandle, Window, div, img, prelude::*, px};
    use std::{collections::HashMap, rc::Rc};

    /// The host supplies its ordinary reviewed opener, including busy/confirmation
    /// policy. Without it this entity deliberately has no clickable Open control.
    pub type OpenHandoff = Box<dyn FnMut(OpenRequest, &mut Window, &mut App)>;

    // Keep the original opaque backing under artwork. A themed surface
    // would change the appearance of partially transparent pixels.
    const THUMBNAIL_BACKING: u32 = 0x111113;

    pub struct GalleryPane {
        theme: Theme,
        view: GalleryView,
        flow: bool,
        list_scroll: ScrollHandle,
        reveal: Option<SelectionReveal>,
        images: HashMap<ArtworkId, Arc<RenderImage>>,
        open: Option<OpenHandoff>,
        reading: bool,
    }

    /// Retain this subscription with the mounted entity. The host checks
    /// the source entity against its active mount before replacing bindings.
    /// Ordinary image completion and theme-only repaints keep the same roster.
    pub fn observe_browse<T: 'static>(
        pane: &gpui::Entity<GalleryPane>,
        cx: &mut Context<T>,
        mut changed: impl FnMut(&mut T, gpui::Entity<GalleryPane>, &mut Context<T>) + 'static,
    ) -> gpui::Subscription {
        let mut last = pane.read(cx).browse_roster();
        cx.observe(pane, move |owner, source, cx| {
            let next = source.read(cx).browse_roster();
            if last != next {
                last = next;
                changed(owner, source, cx);
            }
        })
    }

    fn display_image(reply: &ThumbnailReply) -> Option<(ArtworkId, Arc<RenderImage>)> {
        let (request, _, Preview::Ready(pixels)) = reply.content.as_ref()? else { return None };
        // GPUI 0.3 expects BGRA, as in its static image decoder. Do this once,
        // off the render thread. Pages cap both the straight and display buffers.
        let mut bgra = pixels.rgba.clone();
        for [r, _, b, _] in bgra.as_chunks_mut::<4>().0 {
            std::mem::swap(r, b);
        }
        let buffer = image::RgbaImage::from_raw(pixels.width, pixels.height, bgra)?;
        let image = RenderImage::new([image::Frame::new(buffer)]);
        Some((request.id().clone(), Arc::new(image)))
    }

    impl GalleryPane {
        /// Consume the original chooser receipt. This route has no native opener.
        #[cfg(unix)]
        pub fn browse(origin: BrowseOrigin, cx: &mut Context<Self>) -> Self {
            Self::mount(GalleryView::browse(origin), None, cx)
        }

        pub fn new(root: String, open: Option<OpenHandoff>, cx: &mut Context<Self>) -> Self {
            Self::mount(GalleryView::new(root), open, cx)
        }

        fn mount(view: GalleryView, open: Option<OpenHandoff>, cx: &mut Context<Self>) -> Self {
            cx.on_release(|pane, app| pane.release_images(app)).detach();
            let mut pane = Self {
                theme: Theme::NeutralDark,
                view,
                flow: true,
                list_scroll: ScrollHandle::new(),
                reveal: None,
                images: HashMap::new(),
                open,
                reading: false,
            };
            pane.refresh(cx);
            pane
        }

        /// Apply the window's theme on mount and when it changes. Leave the
        /// current review, thumbnail requests and decoded images in place.
        pub fn set_theme(&mut self, theme: Theme, cx: &mut Context<Self>) {
            if self.theme != theme {
                self.theme = theme;
                cx.notify();
            }
        }

        fn release_images(&mut self, app: &mut App) {
            for image in self.images.drain().map(|(_, image)| image) {
                app.drop_image(image, None);
            }
        }

        pub fn refresh(&mut self, cx: &mut Context<Self>) {
            #[cfg(unix)]
            if self.view.state() == State::Failed(Failure::FolderChanged) {
                return;
            }
            if self.reading {
                return;
            }
            self.reading = true;
            self.reveal = None;
            self.list_scroll = ScrollHandle::new();
            self.release_images(cx);
            let scan = self.view.refresh();
            let task = cx.background_spawn(async move { scan.read() });
            cx.spawn(async move |this, cx| {
                let result = task.await;
                let _ = this.update(cx, |pane, cx| {
                    pane.reading = false;
                    if pane.view.publish(result) {
                        pane.reveal = SelectionReveal::capture(&pane.view);
                        pane.schedule(cx);
                    }
                    cx.notify();
                });
            })
            .detach();
            cx.notify();
        }

        /// Connect to the shell's committed-text event, never IME preedit.
        pub fn filter(&mut self, filter: Filter, cx: &mut Context<Self>) {
            if self.view.set_filter(filter) {
                // Retire a queued item from the old ordering, keeping the user's
                // offset when the selected row is already in view.
                let offset = self.list_scroll.offset();
                self.list_scroll = ScrollHandle::new();
                self.list_scroll.set_offset(offset);
                self.reveal = SelectionReveal::capture(&self.view);
                self.release_images(cx);
                self.schedule(cx);
                cx.notify();
            }
        }

        fn page(&mut self, number: usize, cx: &mut Context<Self>) {
            if self.view.show_page(number) {
                self.reveal = None;
                // A short viewport may be scrolled to the last rows. Start the
                // new page at the top, independent of the old frame's scroll.
                self.list_scroll = ScrollHandle::new();
                self.release_images(cx);
                self.schedule(cx);
                cx.notify();
            }
        }

        fn schedule(&mut self, cx: &mut Context<Self>) {
            let Some(job) = self.view.next_thumbnail() else { return };
            let task = cx.background_spawn(async move {
                let reply = job.read();
                let image = if reply.token.page.load(Ordering::Acquire) { None } else { display_image(&reply) };
                (reply, image)
            });
            cx.spawn(async move |this, cx| {
                let (reply, image) = task.await;
                let _ = this.update(cx, |pane, cx| {
                    if pane.view.publish_thumbnail(reply)
                        && let Some((id, image)) = image
                        && let Some(old) = pane.images.insert(id, image)
                    {
                        cx.drop_image(old, None);
                    }
                    // A cancelled task also releases the permit for the new page.
                    pane.schedule(cx);
                    cx.notify();
                });
            })
            .detach();
        }

        #[cfg(target_os = "linux")]
        pub(crate) fn mounted_at(&self, root: &Path) -> bool {
            self.open.is_none() && self.view.mounted_at(root)
        }

        #[cfg(target_os = "linux")]
        pub(crate) fn browse_pick(&self, root: &Path) -> Option<(BrowseRoster, BrowsePick)> {
            Some((self.browse_roster()?, self.view.browse_pick(root)?))
        }

        #[cfg(target_os = "linux")]
        pub(crate) fn take_browse(
            &mut self,
            expected: &BrowseRoster,
            pick: BrowsePick,
            root: &Path,
            window: &mut Window,
            cx: &mut Context<Self>,
        ) -> io::Result<(OpenRequest, crate::gallery_open_bridge::selected::Source)> {
            if self.browse_roster().as_ref() != Some(expected) {
                return Err(io::Error::other("Gallery controls changed"));
            }
            let id = pick.artwork.clone();
            let result = self.view.take_browse(pick, root);
            if self
                .view
                .cells
                .iter()
                .any(|cell| cell.row.id() == &id && matches!(cell.preview, Preview::Changed | Preview::HandedOff))
                && let Some(image) = self.images.remove(&id)
            {
                cx.drop_image(image, Some(window));
            }
            cx.notify();
            result
        }

        /// Only the ordinary read-only pane can contribute this route.
        pub fn browse_roster(&self) -> Option<BrowseRoster> {
            BrowseRoster::capture(&self.view, self.reading, self.open.is_some(), self.flow)
        }

        /// Studio must first admit its own entity, frame, scope and focus
        /// ticket. This second check rejects retired pages and hidden rows.
        pub fn activate_browse(&mut self, expected: &BrowseRoster, key: &BrowseKey, cx: &mut Context<Self>) -> bool {
            let Some(current) = self.browse_roster() else { return false };
            match expected.resolve(&current, key) {
                Some(Request::Button(action)) => {
                    self.run_button(action, cx);
                    true
                }
                Some(Request::Select(token)) => self.select(&token, cx),
                None => false,
            }
        }

        fn select(&mut self, token: &RowToken, cx: &mut Context<Self>) -> bool {
            let accepted = self.view.select(token);
            if accepted {
                self.reveal = None;
            }
            if accepted || self.view.requires_review() {
                cx.notify();
            }
            accepted
        }

        fn run_button(&mut self, action: Action, cx: &mut Context<Self>) {
            match action {
                Action::Cancel => {
                    self.view.cancel_refresh();
                    cx.notify();
                }
                Action::Refresh => self.refresh(cx),
                Action::Sort(sort) => self.filter(Filter { sort, ..self.view.filter().clone() }, cx),
                Action::Scope(scope) => self.filter(Filter { scope, ..self.view.filter().clone() }, cx),
                Action::Reset => self.filter(Filter::default(), cx),
                Action::Page(number) => self.page(number, cx),
            }
        }

        fn browse_button(t: ChromeTokens, button: BrowseButton, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
            let base =
                Self::button(t, button.id, button.label, move |pane, _, cx| pane.run_button(button.action, cx), cx);
            if let Some(hint) = button.hint { base.aria_description(hint) } else { base }
        }

        fn button(
            t: ChromeTokens,
            id: &'static str,
            label: &'static str,
            action: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
            cx: &mut Context<Self>,
        ) -> gpui::Stateful<gpui::Div> {
            button_body(t, label)
                .id(id)
                .role(Role::Button)
                .aria_label(label)
                .on_click(cx.listener(move |pane, _, window, cx| action(pane, window, cx)))
        }
    }

    // The pane already excludes the host's title, footer and insets. In a
    // short or narrow destination use one viewport, even for wrapped actions.
    fn controls(base: gpui::Div, id: &'static str, flow: bool) -> gpui::Stateful<gpui::Div> {
        let strip = base.id(id).flex().flex_wrap().items_center().gap_2().flex_shrink_0();
        if flow { strip } else { strip.min_h_0().max_h(gpui::relative(0.25)).overflow_y_scroll() }
    }

    // In a flow the ListBox is nested. Its untracked direct child bounds
    // already include the outer offset. Apply the admitted row's vertical
    // overflow in the same prepaint, never an outer child index.
    fn flow_options(handle: &ScrollHandle, target: Option<usize>) -> gpui::Div {
        let Some(index) = target else { return div() };
        let handle = handle.clone();
        div().on_children_prepainted(move |rows, window, _| {
            let Some(row) = rows.get(index) else { return };
            let viewport = handle.bounds();
            let delta = reveal_delta(
                f32::from(viewport.top()),
                f32::from(viewport.bottom()),
                f32::from(row.top()),
                f32::from(row.bottom()),
            );
            let mut offset = handle.offset();
            let next = (offset.y + px(delta)).clamp(-handle.max_offset().y, px(0.));
            if offset.y != next {
                offset.y = next;
                handle.set_offset(offset);
                window.request_animation_frame();
            }
        })
    }

    fn button_body(t: ChromeTokens, label: &'static str) -> gpui::Div {
        let target = px(ChromeMetrics::STANDARD.target_min as f32);
        div()
            .min_w(target)
            .min_h(target)
            .flex()
            .items_center()
            .justify_center()
            .px_3()
            .py_2()
            .rounded_md()
            .border_1()
            .border_color(colour(t.edge(EdgeRole::Control)))
            .bg(colour(t.surface(SurfaceRole::Recessed)))
            .hover(move |style| style.bg(colour(t.hover_surface(false))))
            .cursor_pointer()
            .child(label)
    }
    impl GalleryPane {
        fn artwork_body(&self, t: ChromeTokens, row: &Row<'_>, details: String) -> gpui::Div {
            let preview = div().w(px(84.)).h(px(64.)).flex_shrink_0().flex().items_center().justify_center();
            let preview = if matches!(row.preview, Preview::Ready(_))
                && let Some(image) = self.images.get(row.artwork.id())
            {
                preview
                    .bg(gpui::rgb(THUMBNAIL_BACKING))
                    .child(img(image.clone()).size_full().object_fit(ObjectFit::Contain))
            } else {
                preview
                    .bg(colour(t.surface(SurfaceRole::Recessed)))
                    .text_color(colour(t.text(TextRole::Secondary)))
                    .text_xs()
                    .child(match row.preview {
                        Preview::Pending => "Loading…",
                        Preview::Changed => "Refresh",
                        Preview::HandedOff => "Requested",
                        Preview::Missing | Preview::Unreadable | Preview::Unavailable | Preview::Ready(_) => {
                            "No preview"
                        }
                    })
            };
            let is_selected = row.selected;
            let bg = if is_selected { SurfaceRole::Selected } else { SurfaceRole::Panel };
            let edge = if is_selected { EdgeRole::Selected } else { EdgeRole::Control };
            div()
                .flex()
                .items_center()
                .gap_3()
                .p_2()
                .border_l_2()
                .border_color(colour(t.edge(edge)))
                .bg(colour(t.surface(bg)))
                .hover(move |style| style.bg(colour(t.hover_surface(is_selected))))
                .cursor_pointer()
                .child(preview)
                .child(
                    div().flex_1().min_w_0().child(div().truncate().child(row.artwork.title().to_owned())).child(
                        div().truncate().text_xs().text_color(colour(t.text(TextRole::Secondary))).child(details),
                    ),
                )
        }
        fn list_body(&self) -> gpui::Stateful<gpui::Div> {
            let flow = self.flow;
            let group = div().id("gallery-list").flex().flex_col();
            let mut list = if flow { group.flex_shrink_0() } else { group.flex_1().min_h_0() };
            let status = self.view.status_message(self.reading);
            if !status.is_empty() {
                let notice =
                    div().id("gallery-status").role(Role::Status).aria_label(status.clone()).py_2().child(status);
                let notice = if flow {
                    notice.flex_shrink_0()
                } else {
                    let notice = notice.min_h_0().overflow_y_scroll();
                    if self.view.rows().next().is_some() { notice.max_h(gpui::relative(0.5)) } else { notice }
                };
                list = list.child(notice);
            }
            list
        }
    }
    fn header(base: gpui::Div, flow: bool, title: &'static str) -> gpui::Stateful<gpui::Div> {
        controls(base, "gallery-controls", flow).child(div().text_xl().child(title))
    }

    fn row_group(base: gpui::Div) -> gpui::Stateful<gpui::Div> {
        base.id("gallery-rows").role(Role::ListBox).aria_label("Saved artwork")
    }

    fn pagination(base: gpui::Div, flow: bool, count: Option<String>) -> gpui::Stateful<gpui::Div> {
        let mut footer = controls(base, "gallery-pagination", flow);
        if let Some(label) = count {
            footer = footer.child(div().id("gallery-count").role(Role::Status).aria_label(label.clone()).child(label));
        }

        footer
    }

    fn container(
        t: ChromeTokens,
        title: &'static str,
        bar: gpui::Stateful<gpui::Div>,
        list: gpui::Stateful<gpui::Div>,
        footer: gpui::Stateful<gpui::Div>,
        track: Option<&ScrollHandle>,
    ) -> gpui::Stateful<gpui::Div> {
        let pane = div()
            .id("gallery-pane")
            .role(Role::Group)
            .aria_label(title)
            .size_full()
            .flex()
            .flex_col()
            .gap_2()
            .bg(colour(t.surface(SurfaceRole::Chrome)))
            .text_color(colour(t.text(TextRole::Primary)))
            .text_sm()
            .child(bar)
            .child(list)
            .child(footer);
        if let Some(handle) = track { pane.px_2().overflow_y_scroll().track_scroll(handle) } else { pane.p_3() }
    }
    /// Split handles belong to three distinct direct lists. In Flow the
    /// outer pane alone scrolls. Only supply a key for a new reveal request.
    #[derive(Clone, Copy)]
    pub enum BrowseScroll<'a> {
        Split { tools: &'a ScrollHandle, rows: &'a ScrollHandle, pager: &'a ScrollHandle },
        Flow { pane: &'a ScrollHandle, reveal: Option<&'a BrowseKey> },
    }

    pub type BrowseDecorator<'a> = dyn Fn(gpui::Div, &BrowseKey) -> Option<gpui::Stateful<gpui::Div>> + 'a;
    pub type BrowseCurrent = dyn Fn(&Window, &App) -> bool;

    /// The root owns all identity, focus, description, pointer and assistive
    /// routing. Its weak guard covers publication, scope, geometry and mount.
    pub struct BrowseHost<'a> {
        pub expected: &'a BrowseRoster,
        pub decorate: &'a BrowseDecorator<'a>,
        pub scroll: BrowseScroll<'a>,
        pub current: Rc<BrowseCurrent>,
    }

    #[derive(Clone)]
    struct HostedFrame {
        pane: gpui::WeakEntity<GalleryPane>,
        roster: Rc<BrowseRoster>,
        current: Rc<BrowseCurrent>,
    }

    impl HostedFrame {
        fn matches(&self, pane: &GalleryPane) -> bool {
            pane.browse_roster().is_some_and(|now| self.roster.same_live_page(&now) && *self.roster == now)
        }

        // Called after Studio's synchronous render borrow has ended.
        fn admitted(&self, window: &Window, app: &App) -> bool {
            (self.current)(window, app) && self.pane.upgrade().is_some_and(|pane| self.matches(pane.read(app)))
        }

        fn group(&self, scroll: BrowseScroll<'_>, target: Option<Target>, group: Group) -> gpui::Div {
            let BrowseScroll::Flow { pane, .. } = scroll else { return div() };
            let Some(target) = target.filter(|t| t.group == group) else { return div() };
            let frame = self.clone();
            let handle = pane.clone();
            // This inner group must be untracked or GPUI won't populate its
            // children vector. Never turn the child index into a pane index.
            div().on_children_prepainted(move |children, window, app| {
                if !frame.admitted(window, app) || children.len() != target.children {
                    return;
                }
                let Some(item) = children.get(target.index) else { return };
                let bounds = handle.bounds();
                let offset = handle.offset();
                let max = handle.max_offset();
                let rem = window.rem_size();
                let size = window.viewport_size();
                if !single_flow(bounds.size.width.into(), bounds.size.height.into(), rem.into()) {
                    return;
                }
                let Some(y) = browse::flow_y(
                    bounds.top().into(),
                    bounds.bottom().into(),
                    item.top().into(),
                    item.bottom().into(),
                    offset.y.into(),
                    max.y.into(),
                ) else {
                    return;
                };
                let frame = frame.clone();
                let handle = handle.clone();
                window.on_next_frame(move |window, app| {
                    if frame.admitted(window, app)
                        && (window.viewport_size(), window.rem_size()) == (size, rem)
                        && (handle.bounds(), handle.offset(), handle.max_offset()) == (bounds, offset, max)
                    {
                        let mut next = offset;
                        next.y = px(y);
                        handle.set_offset(next);
                        window.refresh();
                    }
                });
            })
        }

        fn wrap(self, body: gpui::Stateful<gpui::Div>) -> gpui::AnyElement {
            div()
                .size_full()
                .min_h_0()
                .min_w_0()
                .on_children_prepainted(move |children, window, app| {
                    let [bounds] = children.as_slice() else { return };
                    let size = window.viewport_size();
                    let rem = window.rem_size();
                    let next = single_flow(bounds.size.width.into(), bounds.size.height.into(), rem.into());
                    if next == self.roster.single_flow() || !self.admitted(window, app) {
                        return;
                    }
                    let frame = self.clone();
                    window.on_next_frame(move |window, app| {
                        if !(frame.current)(window, app) || (window.viewport_size(), window.rem_size()) != (size, rem) {
                            return;
                        }
                        let _ = frame.pane.update(app, |pane, cx| {
                            if frame.matches(pane) {
                                pane.flow = next;
                                cx.notify();
                            }
                        });
                    });
                })
                .child(body)
                .into_any_element()
        }
    }

    /// Project the original entity. None retires this entire presentation.
    /// Do not substitute the standalone pane or keep a partial binding set.
    pub fn render_browse(
        pane: &gpui::Entity<GalleryPane>,
        host: BrowseHost<'_>,
        app: &App,
    ) -> Option<gpui::AnyElement> {
        let gallery = pane.read(app);
        let roster = gallery.browse_roster()?;
        let (flow, reveal) = match host.scroll {
            BrowseScroll::Split { tools, rows, pager } => {
                if std::ptr::eq(tools, rows) || std::ptr::eq(tools, pager) || std::ptr::eq(rows, pager) {
                    return None;
                }
                (false, None)
            }
            BrowseScroll::Flow { reveal, .. } => (true, reveal),
        };
        let mut plan = Plan::prepare(host.expected, &roster, flow, reveal)?;
        let frame = HostedFrame { pane: pane.downgrade(), roster: Rc::new(roster), current: host.current };
        let t = gallery.theme.tokens();
        let title = "Gallery · read only";
        let group = |which| frame.group(host.scroll, plan.target, which);
        let mut bar = header(group(Group::Tools), flow, title);
        let mut options = row_group(group(Group::Rows));
        let mut footer = pagination(group(Group::Pager), flow, gallery.view.page_label());
        for button in browse::tools(&gallery.view, gallery.reading) {
            bar =
                bar.child(plan.decorate(BrowseKey::Control(button.id), button_body(t, button.label), host.decorate)?);
        }
        for row in gallery.view.rows() {
            let key = BrowseKey::Artwork(row.artwork.id().clone());
            options = options.child(plan.decorate(
                key,
                gallery.artwork_body(t, &row, browse::details(row.artwork)),
                host.decorate,
            )?);
        }
        for button in browse::pager(&gallery.view) {
            footer = footer.child(plan.decorate(
                BrowseKey::Control(button.id),
                button_body(t, button.label),
                host.decorate,
            )?);
        }
        if !plan.finished() {
            return None;
        }
        let track = match host.scroll {
            BrowseScroll::Split { tools, rows, pager } => {
                bar = bar.track_scroll(tools);
                options = options.flex_1().min_h_0().overflow_y_scroll().track_scroll(rows);
                footer = footer.track_scroll(pager);
                None
            }
            BrowseScroll::Flow { pane, .. } => {
                options = options.flex_shrink_0();
                Some(pane)
            }
        };
        let body = container(t, title, bar, gallery.list_body().child(options), footer, track);
        Some(frame.wrap(body))
    }

    impl Render for GalleryPane {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let t = self.theme.tokens();
            let title = if self.open.is_some() { "Gallery" } else { "Gallery · read only" };
            let flow = self.flow;
            let mut bar = header(div(), flow, title);
            for button in browse::tools(&self.view, self.reading) {
                bar = bar.child(Self::browse_button(t, button, cx));
            }
            let list = self.list_body();
            let target = SelectionReveal::poll(&mut self.reveal, &self.view);
            let rows = if flow { flow_options(&self.list_scroll, target) } else { div() };
            let options = row_group(rows);
            let mut options = if flow {
                options.flex_shrink_0()
            } else {
                if let Some(index) = target {
                    self.list_scroll.scroll_to_item(index);
                }
                options.flex_1().min_h_0().overflow_y_scroll().track_scroll(&self.list_scroll)
            };
            let mut selected = None;
            for row in self.view.rows() {
                let details = browse::details(row.artwork);
                if row.can_open {
                    selected = Some(row.token.clone());
                }
                let body = self.artwork_body(t, &row, details.clone());
                let token = row.token;
                options = options.child(
                    body.id(row.artwork.id().widget_key())
                        .role(Role::ListBoxOption)
                        .aria_selected(row.selected)
                        .aria_label(row.artwork.title().to_owned())
                        .aria_description(details)
                        .on_click(cx.listener(move |pane, _, _, cx| {
                            pane.select(&token, cx);
                        })),
                );
            }
            let mut footer = pagination(div(), flow, self.view.page_label());
            for button in browse::pager(&self.view) {
                footer = footer.child(Self::browse_button(t, button, cx));
            }
            if self.open.is_some()
                && let Some(token) = selected
            {
                footer = footer.child(Self::button(
                    t,
                    "gallery-open",
                    "Open native artwork",
                    move |p, win, cx| {
                        if let Some(open) = &mut p.open {
                            let result = p.view.take_open(&token);
                            if let Some(cell) = p.view.cells.get(token.index)
                                && matches!(cell.preview, Preview::Changed | Preview::HandedOff)
                                && let Some(image) = p.images.remove(cell.row.id())
                            {
                                cx.drop_image(image, Some(win));
                            }
                            if let Ok(request) = result {
                                open(request, win, cx);
                            }
                            cx.notify();
                        }
                    },
                    cx,
                ));
            }
            let pane = container(t, title, bar, list.child(options), footer, flow.then_some(&self.list_scroll));
            // Measure the allocated frame, never the scroll content. Keep
            // the safe flow until the host has actually laid out this pane.
            let entity = cx.weak_entity();
            div()
                .size_full()
                .min_h_0()
                .min_w_0()
                .on_children_prepainted(move |children, window, _| {
                    let Some(bounds) = children.first() else { return };
                    let next = single_flow(
                        f32::from(bounds.size.width),
                        f32::from(bounds.size.height),
                        f32::from(window.rem_size()),
                    );
                    if next != flow {
                        let entity = entity.clone();
                        window.on_next_frame(move |_, app| {
                            let _ = entity.update(app, |pane, cx| {
                                if pane.flow != next {
                                    pane.flow = next;
                                    pane.list_scroll = ScrollHandle::new();
                                    pane.reveal = SelectionReveal::capture(&pane.view);
                                    cx.notify();
                                }
                            });
                        });
                    }
                })
                .child(pane)
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::gallery_model::{Scope, Sort};
    use std::{os::unix::fs::symlink, path::PathBuf, sync::atomic::AtomicUsize};

    struct Root(PathBuf);
    impl Root {
        fn new() -> io::Result<Self> {
            static SERIAL: AtomicUsize = AtomicUsize::new(0);
            let dir = std::env::temp_dir().join(format!(
                "menrva-gpui-gallery-{}-{}",
                std::process::id(),
                SERIAL.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&dir)?;
            Ok(Self(dir))
        }
        fn view(&self) -> GalleryView {
            GalleryView::new(self.0.to_string_lossy().into_owned())
        }
        fn art(&self, name: &str, title: &str) -> io::Result<PathBuf> {
            let path = self.0.join(name);
            fs::create_dir_all(&path)?;
            fs::write(
                path.join("artwork.json"),
                format!(r#"{{"name":"{title}","document":{{"width":24,"height":12}},"turns":1}}"#),
            )?;
            Ok(path)
        }
    }
    impl Drop for Root {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    fn refresh(view: &mut GalleryView) {
        let result = view.refresh().read();
        assert!(view.publish(result));
    }
    fn token(view: &GalleryView, n: usize) -> io::Result<RowToken> {
        view.rows().nth(n).map(|r| r.token).ok_or_else(|| io::Error::other("missing row"))
    }
    fn next(view: &mut GalleryView) -> io::Result<ThumbnailJob> {
        view.next_thumbnail().ok_or_else(|| io::Error::other("missing thumbnail request"))
    }
    fn preview(path: &Path, r: u8) -> io::Result<()> {
        let mut bytes = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut bytes, 1, 1);
            enc.set_color(png::ColorType::Rgba);
            let mut writer = enc.write_header()?;
            writer.write_image_data(&[r, 45, 67, 255])?;
        }
        fs::write(path.join("thumbnail.png"), bytes)
    }

    #[cfg(target_os = "linux")]
    fn armed() -> io::Result<(Root, GalleryView, PathBuf, RowToken, RowToken)> {
        let root = Root::new()?;
        let gallery = root.0.canonicalize()?.join("gallery");
        root.art("gallery/a", "Same name")?;
        root.art("gallery/b", "Same name")?;
        let origin = BrowseOrigin::accept(&gallery).map_err(|_| io::Error::other("original Browse choice"))?;
        let mut view = GalleryView::browse(origin);
        refresh(&mut view);
        let a = token(&view, 0)?;
        let b = token(&view, 1)?;
        assert!(view.select(&a));
        assert!(view.browse_pick(&gallery).is_none());
        while let Some(job) = view.next_thumbnail() {
            assert!(view.publish_thumbnail(job.read()));
        }
        Ok((root, view, gallery, a, b))
    }

    #[cfg(target_os = "linux")]
    fn pick(view: &GalleryView, path: &Path) -> io::Result<BrowsePick> {
        view.browse_pick(path).ok_or_else(|| io::Error::other("expected original selected review"))
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn open_requires_the_original_scoped_view_and_same_selection_even_when_rows_compare_equal() -> io::Result<()> {
        let (_root, mut view, gallery, a, b) = armed()?;
        let mut unscoped = GalleryView::new(gallery.to_string_lossy().into_owned());
        refresh(&mut unscoped);
        assert!(unscoped.select(&token(&unscoped, 0)?));
        while let Some(job) = unscoped.next_thumbnail() {
            assert!(unscoped.publish_thumbnail(job.read()));
        }
        assert!(unscoped.browse_pick(&gallery).is_none());
        assert!(view.browse_pick(&gallery.with_file_name("other")).is_none());
        let old = pick(&view, &gallery)?;
        assert!(view.select(&b));
        assert!(view.select(&a));
        assert!(view.take_browse(old, &gallery).is_err());
        let first = pick(&view, &gallery)?;
        let second = pick(&view, &gallery)?;
        let selected = first.artwork.clone();
        let (original, source) = view.take_browse(first, &gallery)?;
        assert_eq!(original.id(), &selected);
        assert!(original.reviewed_path().is_some() && source.current());
        assert!(view.take_browse(second, &gallery).is_err());
        assert!(view.select(&b));
        assert!(view.select(&a));
        assert!(original.reviewed_path().is_some());
        assert!(!source.current());
        Ok(())
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_reply_cannot_survive_view_replacement_refresh_or_dismissal() -> io::Result<()> {
        for refresh_first in [true, false] {
            let (_root, mut view, gallery, _, _) = armed()?;
            let origin = BrowseOrigin::accept(&gallery).map_err(|_| io::Error::other("second view"))?;
            let mut replacement = GalleryView::browse(origin);
            refresh(&mut replacement);
            assert!(replacement.select(&token(&replacement, 0)?));
            while let Some(job) = replacement.next_thumbnail() {
                assert!(replacement.publish_thumbnail(job.read()));
            }
            assert!(replacement.take_browse(pick(&view, &gallery)?, &gallery).is_err());
            let (row, source) = view.take_browse(pick(&view, &gallery)?, &gallery)?;
            if refresh_first {
                let _scan = view.refresh();
                view.cancel_refresh();
                assert!(!source.current());
            }
            drop(view);
            assert!(row.reviewed_path().is_some());
            assert!(!source.current());
        }
        Ok(())
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_returned_directory_or_marker_does_not_restore_the_in_flight_open() -> io::Result<()> {
        for which in 0..3 {
            let (_root, mut view, gallery, _, _) = armed()?;
            let (row, source) = view.take_browse(pick(&view, &gallery)?, &gallery)?;
            let member = Path::new(row.reviewed_path().ok_or_else(|| io::Error::other("original"))?);
            let marker = member.join("artwork.json");
            let original = match which {
                0 => &gallery,
                1 => member,
                _ => &marker,
            };
            let aside = original.with_file_name("aside");
            fs::rename(original, &aside)?;
            if which == 2 {
                fs::copy(&aside, original)?;
                fs::remove_file(original)?;
            } else {
                fs::create_dir(original)?;
                fs::remove_dir(original)?;
            }
            fs::rename(&aside, original)?;
            assert!(!source.current());
            assert!(!source.current(), "draining an event must not rearm the source");
        }
        Ok(())
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn removing_an_import_marker_does_not_renew_an_earlier_open() -> io::Result<()> {
        let (_root, mut view, gallery, _, _) = armed()?;
        let (row, source) = view.take_browse(pick(&view, &gallery)?, &gallery)?;
        let member = Path::new(row.reviewed_path().ok_or_else(|| io::Error::other("original"))?);
        fs::write(member.join("unrelated"), b"")?;
        assert!(source.current());
        let importing = member.join("import.run");
        fs::write(&importing, b"")?;
        assert!(row.reviewed_path().is_none());
        fs::remove_file(importing)?;
        assert!(row.reviewed_path().is_some());
        assert!(!source.unchanged());
        assert!(!source.current());
        Ok(())
    }

    #[test]
    fn browse_rejects_aliases_and_missing_or_non_directory_choices() -> io::Result<()> {
        let root = Root::new()?;
        let gallery = root.0.canonicalize()?.join("gallery");
        let alias = root.0.join("alias");
        let member = root.art("gallery/item", "Sketch")?;
        symlink(&gallery, &alias)?;
        for path in [
            alias.clone(),
            alias.join("item"),
            member.join("artwork.json"),
            root.0.join("missing"),
            PathBuf::from("relative"),
        ] {
            assert!(matches!(BrowseOrigin::accept(&path), Err(Failure::FolderChanged)));
        }
        assert!(!root.0.join("missing").exists());
        Ok(())
    }

    #[test]
    fn browse_identity_survives_cancel_and_refresh_without_rebinding() -> io::Result<()> {
        let root = Root::new()?;
        let gallery = root.0.canonicalize()?.join("gallery");
        root.art("gallery/item", "Sketch")?;
        let origin = BrowseOrigin::accept(&gallery).map_err(|_| io::Error::other("choice"))?;
        let mut view = GalleryView::browse(origin);
        let cancelled = view.refresh();
        view.cancel_refresh();
        assert!(!view.publish(cancelled.read()));
        assert_eq!(view.state(), State::Failed(Failure::Cancelled));
        // Ordinary changes inside the accepted directory remain visible.
        root.art("gallery/new", "Sketch")?;
        refresh(&mut view);
        assert_eq!(view.count(), 2);
        let stale = token(&view, 0)?;
        assert!(view.select(&stale));
        let pending = next(&mut view)?;
        fs::rename(&gallery, root.0.join("original"))?;
        root.art("gallery/item", "Sketch")?;
        root.art("gallery/new", "Sketch")?;
        assert!(!view.publish_thumbnail(pending.read()));
        assert!(view.take_open(&stale).is_err());
        refresh(&mut view);
        assert_eq!(view.state(), State::Failed(Failure::FolderChanged));
        assert!(view.rows().next().is_none() && !view.select(&stale));
        assert!(view.status_message(false).contains("Browse Gallery again"));
        // An independently accepted choice may browse the new directory.
        let fresh = BrowseOrigin::accept(&gallery).map_err(|_| io::Error::other("fresh choice"))?;
        let mut other = GalleryView::browse(fresh);
        refresh(&mut other);
        assert_eq!(other.count(), 2);
        assert!(!other.select(&stale));
        Ok(())
    }

    #[test]
    fn browse_rechecks_even_an_empty_scan_at_publication() -> io::Result<()> {
        let root = Root::new()?;
        let gallery = root.0.canonicalize()?.join("gallery");
        fs::create_dir(&gallery)?;
        let origin = BrowseOrigin::accept(&gallery).map_err(|_| io::Error::other("choice"))?;
        let mut view = GalleryView::browse(origin);
        let listing = view.refresh().read();
        fs::rename(&gallery, root.0.join("original"))?;
        fs::create_dir(&gallery)?;
        assert!(view.publish(listing));
        assert_eq!(view.state(), State::Failed(Failure::FolderChanged));
        assert_eq!(view.count(), 0);
        assert!(view.next_thumbnail().is_none());
        Ok(())
    }

    #[test]
    fn browse_rejects_ancestor_alias_to_the_same_held_directory() -> io::Result<()> {
        use std::os::unix::fs::MetadataExt;
        let root = Root::new()?;
        root.art("parent/gallery/drawing", "Ink")?;
        let parent = root.0.canonicalize()?.join("parent");
        let moved = parent.with_file_name("moved");
        let gallery = parent.join("gallery");
        let original = fs::metadata(&gallery)?;
        let browse = || BrowseOrigin::accept(&gallery).map(GalleryView::browse).map_err(|_| io::Error::other("choice"));
        let mut queued = browse()?;
        let listing = queued.refresh().read();
        let mut reviewing = browse()?;
        refresh(&mut reviewing);
        let pending = next(&mut reviewing)?;
        let mut ready = browse()?;
        refresh(&mut ready);
        let reply = next(&mut ready)?.read();
        assert!(ready.publish_thumbnail(reply));
        let row = token(&ready, 0)?;
        assert!(ready.select(&row));
        fs::rename(&parent, &moved)?;
        symlink(&moved, &parent)?;
        let now = fs::metadata(&gallery)?;
        assert_eq!((original.dev(), original.ino()), (now.dev(), now.ino()));
        assert!(queued.publish(listing));
        let visible = queued.count();
        let reviewed = pending.read().content.is_some();
        let open = ready.take_open(&row).is_ok();
        assert_eq!((visible, reviewed, open), (0, false, false));
        assert_eq!(queued.state(), State::Failed(Failure::FolderChanged));
        assert!(!ready.rows().any(|current| current.can_open));
        Ok(())
    }

    #[test]
    fn browse_revokes_selection_and_tools_for_both_folder_failure_paths() -> io::Result<()> {
        use super::browse::{BrowseKey, BrowseRoster};
        for error_at_scan in [false, true] {
            let root = Root::new()?;
            root.art("gallery/item", "Ink")?;
            let gallery = root.0.canonicalize()?.join("gallery");
            let old = gallery.with_file_name("old");
            let mut view =
                BrowseOrigin::accept(&gallery).map(GalleryView::browse).map_err(|_| io::Error::other("choice"))?;
            let roster = |v: &GalleryView| {
                BrowseRoster::capture(v, false, false, false).ok_or_else(|| io::Error::other("roster"))
            };
            refresh(&mut view);
            assert!(view.select(&token(&view, 0)?));
            let id = view.selected().cloned().ok_or_else(|| io::Error::other("selection"))?;
            let cancelled = view.refresh();
            view.cancel_refresh();
            assert!(!view.publish(cancelled.read()));
            assert_eq!(view.selected(), Some(&id));
            assert!(!roster(&view)?.tools().is_empty());
            refresh(&mut view);
            assert_eq!(view.selected(), Some(&id));
            let old_roster = roster(&view)?;
            let token = token(&view, 0)?;
            let scan = view.refresh();
            let listing = if error_at_scan {
                fs::rename(&gallery, &old)?;
                let listing = scan.read();
                fs::rename(&old, &gallery)?;
                listing
            } else {
                let listing = scan.read();
                fs::rename(&gallery, &old)?;
                listing
            };
            assert!(view.publish(listing));
            assert_eq!(view.state(), State::Failed(Failure::FolderChanged));
            assert!(view.selected().is_none() && view.model.retained(&id).is_none());
            let revoked = roster(&view)?;
            assert!(revoked.rows().is_empty() && revoked.tools().is_empty() && revoked.pager().is_empty());
            assert!(revoked.status_label().is_some_and(|s| s.contains("Back") && s.contains("Browse Gallery again")));
            assert!(old_roster.resolve(&revoked, &BrowseKey::Artwork(id)).is_none());
            assert!(!view.select(&token) && view.take_open(&token).is_err());
        }
        Ok(())
    }

    #[test]
    fn selected_reveal_follows_identity_after_sort_and_expires_with_the_page() -> io::Result<()> {
        let root = Root::new()?;
        for i in 0..=PAGE_ROWS {
            root.art(
                &i.to_string(),
                if i == 0 {
                    "Yarrow"
                } else if i == PAGE_ROWS {
                    "Zebra"
                } else {
                    "Ink"
                },
            )?;
        }
        fs::write(root.0.join("order.txt"), "0\n1\n2\n3\n4\n5\n6\n7\n8\n")?;
        let mut view = root.view();
        refresh(&mut view);
        assert!(SelectionReveal::capture(&view).is_none());
        assert!(view.select(&token(&view, 0)?));
        let target = view.selected().cloned();
        let capture = |v: &GalleryView| SelectionReveal::capture(v).ok_or_else(|| io::Error::other("selection"));
        let prior = capture(&view)?;
        assert!(view.set_filter(Filter { sort: Sort::Title, ..Filter::default() }));
        assert_eq!(prior.resolve(&view), None);
        assert_eq!(capture(&view)?.resolve(&view), Some(PAGE_ROWS - 1));
        assert_eq!(view.selected(), target.as_ref());
        let old = capture(&view)?;
        assert!(view.select(&token(&view, 1)?));
        assert_eq!(old.resolve(&view), None);
        let same_id = capture(&view)?;
        assert!(view.show_page(1));
        assert!(SelectionReveal::capture(&view).is_none());
        assert!(view.show_page(0));
        assert!(view.rows().any(|row| row.selected));
        assert_eq!(same_id.resolve(&view), None);
        refresh(&mut view);
        let mut restored = SelectionReveal::capture(&view);
        assert_eq!(SelectionReveal::poll(&mut restored, &view), Some(1));
        assert!(restored.is_none());
        let cancelled = view.refresh();
        view.cancel_refresh();
        assert!(!view.publish(cancelled.read()));
        assert!(SelectionReveal::capture(&view).is_none());
        Ok(())
    }

    #[test]
    fn hosted_browse_requires_the_complete_current_page_and_one_decoration_per_key() -> io::Result<()> {
        use super::browse::{BrowseKey, BrowseRoster, Group, Plan, Target};
        use std::cell::RefCell;
        let root = Root::new()?;
        for i in 0..=2 * PAGE_ROWS {
            root.art(&i.to_string(), "Same title")?;
        }
        let mut view = root.view();
        refresh(&mut view);
        assert!(view.show_page(1));
        let snapshot =
            |v: &GalleryView| BrowseRoster::capture(v, false, false, true).ok_or_else(|| io::Error::other("roster"));
        let page = snapshot(&view)?;
        let plan = |reveal: Option<&BrowseKey>| {
            Plan::prepare(&page, &page, true, reveal).ok_or_else(|| io::Error::other("plan"))
        };
        assert!(Plan::prepare(&page, &page, false, None).is_none());
        assert!(plan(Some(&BrowseKey::Control("gallery-open"))).is_err());
        let button = |b: &browse::BrowseButton| BrowseKey::Control(b.id);
        let keys: Vec<_> = page
            .tools()
            .iter()
            .map(button)
            .chain(page.rows().iter().map(|r| BrowseKey::Artwork(r.id.clone())))
            .chain(page.pager().iter().map(button))
            .collect();
        let expected = (1..=3)
            .map(|index| Target { group: Group::Tools, index, children: 4 })
            .chain((0..PAGE_ROWS).map(|index| Target { group: Group::Rows, index, children: PAGE_ROWS }))
            .chain((1..=2).map(|index| Target { group: Group::Pager, index, children: 3 }));
        let called = RefCell::new(Vec::new());
        let mut render = plan(None)?;
        assert!(render.target.is_none());
        assert_eq!(keys.len(), PAGE_ROWS + 5);
        for (i, (key, target)) in keys.iter().zip(expected).enumerate() {
            assert_eq!(plan(Some(key))?.target, Some(target));
            assert_eq!(
                render.decorate(key.clone(), i, &|j, k| {
                    called.borrow_mut().push(k.clone());
                    Some(j)
                }),
                Some(i)
            );
        }
        assert!(render.finished());
        assert_eq!(called.into_inner(), keys);

        let mut rejected = plan(None)?;
        let reload = BrowseKey::Control("gallery-refresh");
        assert!(rejected.decorate(reload.clone(), (), &|_, _| None::<()>).is_none());
        assert!(!rejected.finished());
        let mut duplicate = plan(None)?;
        assert_eq!(duplicate.decorate(reload.clone(), (), &|_, _| Some(())), Some(()));
        assert!(duplicate.decorate(reload, (), &|_, _| Some(())).is_none());
        assert!(!duplicate.finished());
        assert!(view.select(&token(&view, 0)?));
        let selected = snapshot(&view)?;
        assert!(page.same_live_page(&selected));
        assert!(Plan::prepare(&page, &selected, true, None).is_none());
        let mut foreign = root.view();
        refresh(&mut foreign);
        assert!(foreign.show_page(1));
        assert!(foreign.select(&token(&foreign, 0)?));
        let other = snapshot(&foreign)?;
        assert!(!selected.same_live_page(&other));
        assert!(Plan::prepare(&selected, &other, true, None).is_none());
        let scan = view.refresh();
        assert!(!page.same_live_page(&page));
        assert!(plan(None).is_err());
        view.cancel_refresh();
        assert!(!view.publish(scan.read()));
        Ok(())
    }

    #[test]
    fn hosted_flow_respects_manual_scroll_clipping_and_bounded_geometry() {
        use super::browse::flow_y;
        // The visible area is 60..162, already including the pane offset.
        let measure = |a, b| flow_y(60., 162., a, b, -80., 200.);
        assert_eq!(measure(60., 162.), None);
        assert_eq!(measure(30., 110.), Some(-50.));
        assert_eq!(measure(97., 177.), Some(-95.));
        assert_eq!(measure(-200., -120.), Some(0.));
        assert_eq!(measure(400., 480.), Some(-200.));
        assert_eq!(measure(66., 198.), Some(-86.));
        assert_eq!(measure(60., 192.), None);
        assert_eq!(measure(62., 62.), None);
        assert_eq!(measure(f32::NAN, 120.), None);
        assert_eq!(flow_y(60., 60., 1., 2., -80., 200.), None);
        assert_eq!(flow_y(60., 162., 1., 2., -220., 200.), None);
    }

    #[test]
    fn browse_uses_current_page_and_actions_without_open_or_bitmap_churn() -> io::Result<()> {
        use super::browse::{Action, BrowseKey, BrowseRoster, Request};
        let root = Root::new()?;
        for i in 0..=PAGE_ROWS * 2 {
            let path = root.art(&i.to_string(), "Repeat")?;
            preview(&path, 29)?;
        }
        let mut view = root.view();
        let snapshot = |v: &GalleryView, reading| {
            BrowseRoster::capture(v, reading, false, false).ok_or_else(|| io::Error::other("missing roster"))
        };
        let control = BrowseKey::Control;
        let scan = view.refresh();
        let pending = snapshot(&view, true)?;
        assert_eq!(pending.status_label(), Some("Reading saved artwork…"));
        assert!(pending.rows().is_empty() && pending.count_label().is_none());
        assert!(matches!(pending.resolve(&pending, &control("gallery-cancel")), Some(Request::Button(Action::Cancel))));
        view.cancel_refresh();
        let draining = snapshot(&view, true)?;
        assert!(pending.resolve(&draining, &control("gallery-cancel")).is_none());
        assert!(draining.resolve(&draining, &control("gallery-refresh")).is_none());
        assert!(!view.publish(scan.read()));
        let idle = snapshot(&view, false)?;
        assert!(matches!(idle.resolve(&idle, &control("gallery-refresh")), Some(Request::Button(Action::Refresh))));
        refresh(&mut view);
        assert!(view.set_filter(Filter { sort: Sort::Title, ..Filter::default() }));
        assert!(view.show_page(1));
        let page = snapshot(&view, false)?;
        let narrow =
            BrowseRoster::capture(&view, false, false, true).ok_or_else(|| io::Error::other("narrow roster"))?;
        assert!(narrow.single_flow() && !page.single_flow());
        assert!(page.resolve(&narrow, &control("gallery-next")).is_none());
        assert!(BrowseRoster::capture(&view, false, true, false).is_none());
        assert_eq!((page.tools().len(), page.rows().len(), page.pager().len()), (4, PAGE_ROWS, 2));
        assert_eq!(page.count_label(), Some("9–16 of 17"));
        assert!(matches!(page.resolve(&page, &control("gallery-next")), Some(Request::Button(Action::Page(2)))));
        assert!(matches!(page.resolve(&page, &control("gallery-prev")), Some(Request::Button(Action::Page(0)))));
        assert!(matches!(
            page.resolve(&page, &control("gallery-sort")),
            Some(Request::Button(Action::Sort(Sort::Gallery)))
        ));
        assert!(page.resolve(&page, &control("gallery-open")).is_none());
        let key = BrowseKey::Artwork(page.rows().last().ok_or_else(|| io::Error::other("row"))?.id.clone());
        let reply = next(&mut view)?.read();
        assert!(view.publish_thumbnail(reply));
        assert!(page == snapshot(&view, false)?);
        let Some(Request::Select(receipt)) = page.resolve(&page, &key) else {
            return Err(io::Error::other("selection"));
        };
        assert_eq!(receipt, token(&view, PAGE_ROWS - 1)?);
        assert!(view.select(&receipt));
        let updated = snapshot(&view, false)?;
        assert!(updated.rows().last().is_some_and(|row| row.selected));
        assert!(page.resolve(&updated, &key).is_none());
        let mut foreign = root.view();
        refresh(&mut foreign);
        assert!(foreign.set_filter(view.filter().clone()) && foreign.show_page(1));
        assert!(foreign.select(&token(&foreign, PAGE_ROWS - 1)?));
        assert!(updated.resolve(&snapshot(&foreign, false)?, &key).is_none());
        assert!(view.show_page(0) && view.show_page(1));
        assert!(updated.resolve(&updated, &key).is_none());
        assert!(updated.resolve(&snapshot(&view, false)?, &key).is_none());
        assert!(!view.select(&receipt));

        let rejected = Root::new()?;
        let file = rejected.art("only", "Only")?.join("artwork.json");
        let mut changed = rejected.view();
        refresh(&mut changed);
        let before = snapshot(&changed, false)?;
        let reply = next(&mut changed)?.read();
        fs::rename(&file, file.with_extension("held"))?;
        assert!(!changed.publish_thumbnail(reply));
        let after = snapshot(&changed, false)?;
        assert_eq!(before.rows(), after.rows());
        assert!(before.status_label().is_none() && after.status_label().is_some());
        assert!(before != after);
        Ok(())
    }

    #[test]
    fn saved_order_stack_search_and_hidden_selection_survive_reprojection() -> io::Result<()> {
        let root = Root::new()?;
        let first = root.art("a", "Zebra")?;
        root.art("s/b", "Éclair")?;
        root.art("s/c", "Éclair")?;
        fs::write(root.0.join("s/stack.json"), br#"{"name":"Sketches"}"#)?;
        fs::write(root.0.join("s/order.txt"), "c\nb\n")?;
        fs::write(root.0.join("order.txt"), "s\na\n")?;
        let mut view = root.view();
        refresh(&mut view);
        assert_eq!(view.rows().map(|r| r.artwork.title()).collect::<Vec<_>>(), ["Éclair", "Éclair", "Zebra"]);
        let old = token(&view, 0)?;
        assert!(view.select(&old));
        let chosen = view.selected().cloned();
        assert!(view.set_filter(Filter { sort: Sort::Title, ..Default::default() }));
        assert!(!view.select(&old));
        assert_eq!(view.rows().position(|r| r.selected), Some(1));
        assert!(view.set_filter(Filter { scope: Scope::Loose, ..Default::default() }));
        assert_eq!(view.count(), 1);
        assert!(!view.rows().any(|r| r.selected || r.can_open));
        assert_eq!(view.selected(), chosen.as_ref());
        assert!(view.set_filter(Filter {
            scope: Scope::Stacked,
            query: "SKETCHES éCl".into(),
            minimum: Some((12, 24)),
            sort: Sort::Recent
        }));
        assert_eq!(view.count(), 2);
        assert_eq!(view.rows().filter(|r| r.selected).count(), 1);
        assert!(view.set_filter(Filter { minimum: Some((24, 12)), ..Default::default() }));
        assert_eq!(view.state(), State::NoMatches);
        assert!(view.status_message(false).starts_with("No matching artwork."));
        assert!(view.page_label().is_none());
        view.set_filter(Filter::default());
        let notice = view.refresh();
        assert_eq!(view.state(), State::Loading);
        assert_eq!(view.status_message(true), "Reading saved artwork…");
        assert!(view.publish(notice.read()));
        assert_eq!(view.selected(), chosen.as_ref());
        assert_eq!(view.rows().position(|r| r.selected), Some(0));
        let result = next(&mut view)?.read();
        assert!(view.publish_thumbnail(result));
        let offer = view.take_open(&token(&view, 0)?).map_err(|_| io::Error::other("expected approval"))?;
        assert_eq!(offer.reviewed_path().map(Path::new), Some(root.0.join("s/c").as_path()));
        assert!(view.take_open(&token(&view, 0)?).is_err());
        assert!(view.status_message(false).starts_with("Open requested."));
        assert!(first.exists());
        Ok(())
    }

    #[test]
    fn recent_sort_keeps_saved_ties_selection_and_preview_identity() -> io::Result<()> {
        use browse::{Action, BrowseKey, BrowseRoster, Request};
        use std::time::{Duration, UNIX_EPOCH};

        const OLD: u32 = 1_700_000_000;
        const NEW: u32 = OLD + 60;
        let root = Root::new()?;
        let artwork = [("a", "Amber", NEW, 91), ("b", "Blue", NEW, 143), ("old", "Ochre", OLD, 17)];
        for (leaf, title, seconds, red) in artwork {
            let member = root.art(leaf, title)?;
            preview(&member, red)?;
            let file = fs::File::options().write(true).open(member.join("artwork.json"))?;
            file.set_modified(UNIX_EPOCH + Duration::from_secs(seconds.into()))?;
        }
        // Saved order breaks the timestamp tie in the opposite direction to title and filename.
        fs::write(root.0.join("order.txt"), "old\nb\na\n")?;
        let origin = BrowseOrigin::accept(&root.0.canonicalize()?).map_err(|_| io::Error::other("choice"))?;
        let mut view = GalleryView::browse(origin);
        refresh(&mut view);
        let roster =
            |v: &GalleryView| BrowseRoster::capture(v, false, false, false).ok_or_else(|| io::Error::other("roster"));
        let saved = roster(&view)?;
        let [old, blue, amber] = saved.rows() else { return Err(io::Error::other("saved order")) };
        assert_eq!([old, blue, amber].map(|r| r.title.as_str()), ["Ochre", "Blue", "Amber"]);
        assert_eq!(
            view.rows().map(|r| r.artwork.modified_ms()).collect::<Vec<_>>(),
            [OLD, NEW, NEW].map(|s| i64::from(s) * 1000)
        );
        let Some(Request::Select(token)) = saved.resolve(&saved, &BrowseKey::Artwork(blue.id.clone())) else {
            return Err(io::Error::other("select Blue"));
        };
        assert!(view.select(&token));
        assert_eq!(view.selected(), Some(&blue.id));
        let selected = roster(&view)?;
        let Some(Request::Button(Action::Sort(sort))) =
            selected.resolve(&selected, &BrowseKey::Control("gallery-sort"))
        else {
            return Err(io::Error::other("sort control"));
        };
        assert_eq!(sort, Sort::Recent);
        assert!(view.set_filter(Filter { sort, ..view.filter().clone() }));
        assert_eq!(view.rows().map(|r| r.artwork.title()).collect::<Vec<_>>(), ["Blue", "Amber", "Ochre"]);
        assert_eq!(view.rows().position(|row| row.selected), Some(0));
        for (at, (id, red)) in [(&blue.id, 143), (&amber.id, 91), (&old.id, 17)].into_iter().enumerate() {
            let job = next(&mut view)?;
            assert_eq!(job.row.id(), id);
            assert!(view.publish_thumbnail(job.read()));
            let row = view.rows().nth(at).ok_or_else(|| io::Error::other("missing row"))?;
            assert_eq!(row.artwork.id(), id);
            assert_eq!(row.selected, id == &blue.id);
            assert!(matches!(row.preview, Preview::Ready(p) if p.rgba == [red, 45, 67, 255]));
        }
        assert!(view.next_thumbnail().is_none());
        assert_eq!(view.selected(), Some(&blue.id));
        let current = roster(&view)?;
        assert!(current.resolve(&current, &BrowseKey::Control("gallery-open")).is_none());
        Ok(())
    }

    #[test]
    fn same_folder_browse_rejects_foreign_readback_without_spending_its_permit() -> io::Result<()> {
        use browse::{BrowseKey, BrowseRoster};

        let root = Root::new()?;
        let dir = root.0.canonicalize()?;
        let member = root.art("ink", "Ink")?;
        preview(&member, 135)?;
        let browse = || BrowseOrigin::accept(&dir).map(GalleryView::browse).map_err(|_| io::Error::other("choice"));
        let snapshot = |name: &str| -> io::Result<_> {
            let path = member.join(name);
            Ok((Stamp::file(fs::symlink_metadata(&path)?), fs::read(path)?))
        };
        let marker = snapshot("artwork.json")?;
        let png = snapshot("thumbnail.png")?;

        for retire_first in [false, true] {
            let mut original = browse()?;
            let mut replacement = browse()?;
            // Both scans finished against the same folder. The foreign result
            // must leave the original pending scan on the replacement intact.
            let foreign = original.refresh().read();
            let local = replacement.refresh().read();
            assert!(!replacement.publish(foreign));
            assert_eq!(replacement.state(), State::Loading);
            assert_eq!(replacement.count(), 0);
            assert!(replacement.publish(local));
            assert_eq!(replacement.state(), State::Ready);
            assert_eq!(replacement.count(), 1);
            refresh(&mut original);

            let stale = next(&mut original)?.read();
            let current = next(&mut replacement)?;
            assert_ne!(stale.token, current.token);
            assert!(matches!(
                &stale.content,
                Some((review, Observation::File(_), Preview::Ready(pixels)))
                    if review.id() == current.row.id() && pixels.rgba == [135, 45, 67, 255]
            ));
            let old_permit = original.busy.clone();
            let permit = Arc::downgrade(&current.permit);
            assert!(!stale.token.page.load(Ordering::Acquire));
            if retire_first {
                drop(original);
            }
            assert_eq!(stale.token.page.load(Ordering::Acquire), retire_first);
            assert!(!replacement.publish_thumbnail(stale));
            assert!(old_permit.upgrade().is_none());
            assert!(!current.cancelled());
            assert!(replacement.busy.ptr_eq(&permit));
            assert!(replacement.next_thumbnail().is_none());
            assert!(
                replacement.cells.first().is_some_and(|c| matches!(c.preview, Preview::Pending) && c.review.is_none())
            );

            let reply = current.read();
            assert!(replacement.next_thumbnail().is_none());
            assert!(replacement.publish_thumbnail(reply));
            assert!(permit.upgrade().is_none());
            assert!(replacement.next_thumbnail().is_none());
            let row = replacement.rows().next().ok_or_else(|| io::Error::other("row missing"))?;
            assert!(matches!(row.preview, Preview::Ready(p)
                if (p.width, p.height) == (1, 1) && p.rgba == [135, 45, 67, 255]));
            assert!(!row.selected && !row.can_open);
            let roster =
                BrowseRoster::capture(&replacement, false, false, false).ok_or_else(|| io::Error::other("roster"))?;
            assert!(roster.resolve(&roster, &BrowseKey::Control("gallery-open")).is_none());
        }

        assert_eq!(snapshot("artwork.json")?, marker);
        assert_eq!(snapshot("thumbnail.png")?, png);
        assert_eq!(fs::read_dir(&dir)?.count(), 1);
        assert_eq!(fs::read_dir(&member)?.count(), 2);
        Ok(())
    }

    #[test]
    fn scan_generation_cancel_failure_and_read_only_source() -> io::Result<()> {
        let root = Root::new()?;
        let mut view = root.view();
        assert_eq!(view.status_message(false), "Refresh to load saved artwork.");
        refresh(&mut view);
        assert_eq!(view.state(), State::Empty);
        assert_eq!(view.status_message(false), "No saved artwork to show.");
        assert!(view.page_label().is_none());
        let old = view.refresh().read();
        let a = root.art("art", "First")?;
        let importing = root.art("incoming", "Hidden")?;
        fs::write(importing.join("making.run"), b"held")?;
        let marker = a.join("artwork.json");
        let original = fs::read(&marker)?;
        let stamp = Stamp::file(fs::symlink_metadata(&marker)?);
        let cancelled = view.refresh();
        view.cancel_refresh();
        assert_eq!(view.status_message(true), "Cancelling the gallery scan…");
        assert!(!view.publish(cancelled.read()));
        assert!(view.status_message(false).starts_with("Gallery scan cancelled."));
        assert_eq!(view.state(), State::Failed(Failure::Cancelled));
        refresh(&mut view);
        assert!(!view.publish(old));
        assert_eq!(view.state(), State::Ready);
        assert_eq!(view.count(), 1);
        let request = next(&mut view)?.read();
        assert!(view.publish_thumbnail(request));
        assert!(view.rows().all(|r| matches!(r.preview, Preview::Missing)));
        assert_eq!(fs::read(&marker)?, original);
        assert_eq!(Stamp::file(fs::symlink_metadata(&marker)?), stamp);
        assert!(importing.join("making.run").is_file());
        assert!(!root.0.join("order.txt").exists());
        assert_eq!(fs::read_dir(&a)?.count(), 1);
        symlink(&marker, root.0.join("order.txt"))?;
        refresh(&mut view);
        assert_eq!(view.state(), State::Failed(Failure::Incomplete));
        assert_eq!(view.count(), 0);
        assert!(root.0.join("order.txt").is_symlink());
        assert_eq!(fs::read(&marker)?, original);
        let absent = root.0.join("not-created");
        let mut missing = GalleryView::new(absent.to_string_lossy().into_owned());
        refresh(&mut missing);
        assert_eq!(missing.state(), State::Failed(Failure::Incomplete));
        assert!(missing.status_message(false).starts_with("Couldn’t read the complete gallery."));
        assert!(missing.page_label().is_none());
        assert!(!absent.exists());
        Ok(())
    }

    #[test]
    fn reordering_and_renaming_preserve_identity_but_replacement_revokes_it() -> io::Result<()> {
        let root = Root::new()?;
        let path = root.art("a", "Alpha")?;
        root.art("b", "Beta")?;
        fs::write(root.0.join("order.txt"), "a\nb\n")?;
        let mut view = root.view();
        refresh(&mut view);
        assert!(view.select(&token(&view, 0)?));
        let identity = view.selected().cloned();
        let ready = next(&mut view)?.read();
        assert!(view.publish_thumbnail(ready));
        let token_a = token(&view, 0)?;
        let request = view.take_open(&token_a).map_err(|_| io::Error::other("open missing"))?;
        root.art("a", "Updated")?;
        assert!(request.reviewed_path().is_none());
        fs::write(root.0.join("order.txt"), "b\na\n")?;
        refresh(&mut view);
        assert_eq!(view.selected(), identity.as_ref());
        assert_eq!(view.rows().find(|r| r.selected).map(|r| r.artwork.title()), Some("Updated"));
        assert!(!view.select(&token_a));
        fs::rename(&path, root.0.join("retired"))?;
        fs::write(root.0.join("retired/making.run"), b"hidden")?;
        root.art("a", "Updated")?;
        refresh(&mut view);
        assert!(view.selected().is_none());
        Ok(())
    }

    #[test]
    fn completed_preview_cannot_follow_a_reordered_or_restored_browse_row() -> io::Result<()> {
        use browse::{BrowseKey, BrowseRoster};

        let root = Root::new()?;
        let dir = root.0.canonicalize()?;
        let zebra = root.art("z", "Zebra")?;
        let apple = root.art("a", "Apple")?;
        preview(&zebra, 17)?;
        preview(&apple, 201)?;
        let order = dir.join("order.txt");
        fs::write(&order, "z\na\n")?;
        let files = [
            order,
            zebra.join("artwork.json"),
            zebra.join("thumbnail.png"),
            apple.join("artwork.json"),
            apple.join("thumbnail.png"),
        ];
        let snapshot = || {
            files
                .iter()
                .map(|p| Ok((Stamp::file(fs::symlink_metadata(p)?), fs::read(p)?)))
                .collect::<io::Result<Vec<_>>>()
        };
        let before = snapshot()?;

        for restore in [false, true] {
            let origin = BrowseOrigin::accept(&dir).map_err(|_| io::Error::other("choice"))?;
            let mut view = GalleryView::browse(origin);
            refresh(&mut view);
            let id = |at| view.rows().nth(at).map(|r| r.artwork.id().clone()).ok_or_else(|| io::Error::other("row"));
            let z = id(0)?;
            let a = id(1)?;
            assert_ne!(z, a);
            let stale = next(&mut view)?.read();
            let held = Arc::downgrade(&stale.permit);
            assert_eq!(stale.token, token(&view, 0)?);
            assert!(view.set_filter(Filter { sort: Sort::Title, ..Filter::default() }));
            assert_eq!(view.rows().map(|r| r.artwork.title()).collect::<Vec<_>>(), ["Apple", "Zebra"]);
            let expected = if restore {
                assert!(view.set_filter(Filter { query: "zebra".into(), ..Filter::default() }));
                assert_eq!(view.count(), 1);
                assert!(view.set_filter(Filter::default()));
                [(&z, 17), (&a, 201)]
            } else {
                [(&a, 201), (&z, 17)]
            };

            // Even a current receipt, the original permit and a matching
            // artwork at the original index cannot revive the retired page.
            assert!(matches!(&stale.content, Some((review, Observation::File(_), Preview::Ready(p)))
                if review.id() == &z && review.reviewed_path().is_some() && p.rgba == [17, 45, 67, 255]));
            assert_eq!(view.rows().map(|r| r.artwork.id()).collect::<Vec<_>>(), expected.map(|(id, _)| id));
            assert_ne!(stale.token, token(&view, 0)?);
            assert!(stale.token.page.load(Ordering::Acquire));
            assert!(view.busy.ptr_eq(&held) && view.next_thumbnail().is_none());
            assert!(!view.publish_thumbnail(stale), "restored order = {restore}");
            assert!(held.upgrade().is_none());
            assert!(view.cells.iter().all(|c| matches!(c.preview, Preview::Pending) && c.review.is_none()));

            for (at, (id, red)) in expected.into_iter().enumerate() {
                let job = next(&mut view)?;
                assert_eq!(job.row.id(), id);
                assert_eq!(job.token, token(&view, at)?);
                assert!(view.publish_thumbnail(job.read()));
                let cell = view.cells.get(at).ok_or_else(|| io::Error::other("cell"))?;
                assert_eq!(cell.review.as_ref().map(OpenRequest::id), Some(id));
                assert!(matches!(&cell.preview, Preview::Ready(p) if p.rgba == [red, 45, 67, 255]));
            }
            assert!(view.next_thumbnail().is_none());
            assert!(!view.rows().any(|row| row.selected || row.can_open));
            let roster = BrowseRoster::capture(&view, false, false, false).ok_or_else(|| io::Error::other("roster"))?;
            assert!(roster.resolve(&roster, &BrowseKey::Control("gallery-open")).is_none());
        }

        assert_eq!(snapshot()?, before);
        assert_eq!(fs::read_dir(dir)?.count(), 3);
        assert_eq!(fs::read_dir(zebra)?.count(), 2);
        assert_eq!(fs::read_dir(apple)?.count(), 2);
        Ok(())
    }

    #[test]
    fn paging_releases_ready_rows_and_reads_each_thumbnail_again() -> io::Result<()> {
        use browse::{Action, BrowseKey, BrowseRoster, Request};

        let root = Root::new()?;
        let order = (0..=PAGE_ROWS).map(|i| i.to_string()).collect::<Vec<_>>();
        for (at, leaf) in order.iter().enumerate() {
            preview(&root.art(leaf, "Ink")?, u8::try_from(at).map_err(io::Error::other)?)?;
        }
        fs::write(root.0.join("order.txt"), order.join("\n"))?;
        let origin = BrowseOrigin::accept(&root.0.canonicalize()?).map_err(|_| io::Error::other("choice"))?;
        let mut view = GalleryView::browse(origin);
        refresh(&mut view);
        let ids = (0..view.count()).filter_map(|at| view.model.entry(at).map(|e| e.id().clone())).collect::<Vec<_>>();
        assert_eq!(ids.len(), PAGE_ROWS + 1);
        assert_ne!(ids.first(), ids.last());

        for (turn, page) in [0, 1, 0, 1].into_iter().enumerate() {
            if turn == 2 {
                // Replace only the offscreen fixture PNG. All artwork markers remain current.
                let dir = root.0.join("0");
                fs::rename(dir.join("thumbnail.png"), dir.join("previous.png"))?;
                preview(&dir, 173)?;
            }
            if turn > 0 {
                let roster =
                    BrowseRoster::capture(&view, false, false, false).ok_or_else(|| io::Error::other("roster"))?;
                let key = BrowseKey::Control(if page == 1 { "gallery-next" } else { "gallery-prev" });
                let Some(Request::Button(Action::Page(target))) = roster.resolve(&roster, &key) else {
                    return Err(io::Error::other("page unavailable"));
                };
                assert_eq!(target, page);
                assert!(view.show_page(target));
            }
            assert_eq!(view.first(), page * PAGE_ROWS);
            assert_eq!(view.cells.len(), if page == 0 { PAGE_ROWS } else { 1 });
            assert!(view.cells.iter().all(|c| matches!(c.preview, Preview::Pending) && c.review.is_none()));
            for (at, id) in ids.iter().enumerate() {
                if at / PAGE_ROWS != page {
                    // With no job outstanding only the listing may still own this entry.
                    let entry = view.model.entry(at).ok_or_else(|| io::Error::other("lost entry"))?;
                    assert_eq!(Arc::strong_count(entry), 1, "offscreen row {at}");
                    continue;
                }
                let job = next(&mut view)?;
                assert_eq!(job.row.id(), id);
                assert!(view.publish_thumbnail(job.read()));
                let cell = view.cells.get(at % PAGE_ROWS).ok_or_else(|| io::Error::other("missing cell"))?;
                assert_eq!(cell.review.as_ref().map(OpenRequest::id), Some(id));
                let red = if turn == 2 && at == 0 { 173 } else { u8::try_from(at).map_err(io::Error::other)? };
                assert!(matches!(&cell.preview, Preview::Ready(p) if p.rgba == [red, 45, 67, 255]));
            }
            assert!(view.next_thumbnail().is_none());
        }
        Ok(())
    }

    #[test]
    fn page_limit_abandoned_work_and_stale_messages() -> io::Result<()> {
        let root = Root::new()?;
        for n in 0..PAGE_ROWS + 2 {
            root.art(&n.to_string(), "Sketch")?;
        }
        let mut view = root.view();
        refresh(&mut view);
        assert_eq!(view.rows().count(), PAGE_ROWS);
        let first = token(&view, 0)?;
        let job = next(&mut view)?;
        assert!(view.next_thumbnail().is_none());
        assert!(!view.show_page(usize::MAX));
        assert!(view.show_page(1));
        assert_eq!(view.rows().count(), 2);
        assert!(job.cancelled());
        assert!(view.next_thumbnail().is_none());
        assert!(!view.publish_thumbnail(job.read()));
        assert!(!view.select(&first));
        drop(next(&mut view)?);
        let waiting = next(&mut view)?.read();
        assert!(view.next_thumbnail().is_none());
        assert!(view.set_filter(Filter { sort: Sort::Recent, ..Default::default() }));
        assert!(!view.publish_thumbnail(waiting));
        let fresh = next(&mut view)?;
        let scan = view.refresh();
        assert!(fresh.cancelled());
        assert!(view.publish(scan.read()));
        assert!(!view.publish_thumbnail(fresh.read()));
        for _ in 0..PAGE_ROWS {
            let r = next(&mut view)?.read();
            assert!(view.publish_thumbnail(r));
        }
        assert!(view.next_thumbnail().is_none());
        assert!(view.show_page(1));
        let last = next(&mut view)?;
        drop(view);
        assert!(last.cancelled());
        Ok(())
    }

    #[test]
    fn thumbnail_and_document_replacements_are_independently_rechecked() -> io::Result<()> {
        let root = Root::new()?;
        let a = root.art("a", "Paint")?;
        preview(&a, 12)?;
        let mut view = root.view();
        refresh(&mut view);
        let offer = next(&mut view)?.read();
        let p = a.join("thumbnail.png");
        fs::rename(&p, a.join("first.png"))?;
        preview(&a, 29)?;
        assert!(!view.publish_thumbnail(offer));
        assert!(view.rows().all(|r| matches!(r.preview, Preview::Changed)));
        assert!(view.select(&token(&view, 0)?));
        assert!(view.rows().any(|r| r.can_open));
        assert!(view.status_message(false).is_empty());
        assert_eq!(view.page_label().as_deref(), Some("1–1 of 1"));
        refresh(&mut view);
        let fresh = next(&mut view)?.read();
        assert!(view.publish_thumbnail(fresh));
        assert!(view.rows().all(|r| matches!(r.preview, Preview::Ready(i) if i.rgba==[29,45,67,255])));
        let selected = token(&view, 0)?;
        assert!(view.select(&selected));
        let doc = a.join("artwork.json");
        let bytes = fs::read(&doc)?;
        fs::rename(&doc, a.join("old.json"))?;
        fs::write(&doc, &bytes)?;
        assert!(view.take_open(&selected).is_err());
        assert!(view.status_message(false).contains("Refresh to review"));
        assert!(!view.rows().any(|r| r.can_open));
        refresh(&mut view);
        let stale = next(&mut view)?.read();
        fs::rename(&doc, a.join("second.json"))?;
        fs::write(&doc, &bytes)?;
        assert!(!view.publish_thumbnail(stale));
        assert!(!view.rows().any(|r| r.can_open));
        Ok(())
    }

    #[test]
    fn rejected_previews_do_not_authorize_writes_or_block_valid_open() -> io::Result<()> {
        let root = Root::new()?;
        let a = root.art("a", "Keep")?;
        let p = a.join("thumbnail.png");
        let doc = a.join("artwork.json");
        let marker = fs::read(&doc)?;
        let mut view = root.view();
        for i in 0..4 {
            match i {
                0 => fs::write(&p, b"bad")?,
                1 => fs::File::create(&p)?.set_len(MAX_ENCODED + 1)?,
                2 => {
                    preview(&a, 9)?;
                    let mut b = fs::read(&p)?;
                    b.get_mut(16..20)
                        .ok_or_else(|| io::Error::other("bad fixture"))?
                        .copy_from_slice(&u32::MAX.to_be_bytes());
                    fs::write(&p, b)?;
                }
                _ => {
                    fs::remove_file(&p)?;
                    symlink(&doc, &p)?;
                }
            }
            refresh(&mut view);
            let ready = next(&mut view)?.read();
            assert!(view.publish_thumbnail(ready));
            assert!(view.rows().all(|r| matches!(r.preview, Preview::Unreadable)));
            let t = token(&view, 0)?;
            if i == 0 {
                assert!(view.take_open(&t).is_err());
            } else {
                assert!(view.selected().is_some());
            }
            assert!(view.select(&t));
            assert!(view.take_open(&t).is_ok());
            assert_eq!(fs::read(&doc)?, marker);
        }
        assert!(p.is_symlink());
        Ok(())
    }
}

#[cfg(test)]
mod reviewed_tests {
    use super::*;
    use crate::gallery_model::Sort;
    use menrva_core::ArtworkStore;
    use std::{
        fs, io,
        path::{Path, PathBuf},
        sync::atomic::AtomicUsize,
    };

    struct Library(PathBuf);

    impl Library {
        fn new() -> io::Result<Self> {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let root = std::env::temp_dir().join(format!(
                "menrva-gpui-reviews-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&root)?;
            Ok(Self(root))
        }
        fn root(&self) -> String {
            self.0.to_string_lossy().into_owned()
        }
        fn add(&self, name: &str) -> io::Result<PathBuf> {
            let path = self.0.join(name);
            fs::create_dir_all(&path)?;
            fs::write(path.join("artwork.json"), br#"{"name":"Ink","document":{"width":16,"height":24}}"#)?;
            Ok(path)
        }
        fn view(&self) -> GalleryView {
            let mut view = GalleryView::reviewed_rows(self.root());
            refresh(&mut view);
            view
        }
    }

    impl Drop for Library {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn refresh(view: &mut GalleryView) {
        let listing = view.refresh().read();
        assert!(view.publish(listing));
    }

    fn job(view: &mut GalleryView) -> io::Result<ThumbnailJob> {
        view.next_thumbnail().ok_or_else(|| io::Error::other("missing document review"))
    }

    fn admit(view: &mut GalleryView) -> io::Result<RowToken> {
        let reply = job(view)?.read();
        let token = reply.token.clone();
        assert!(view.publish_thumbnail(reply));
        Ok(token)
    }

    fn replace_marker(member: &Path) -> io::Result<()> {
        let marker = member.join("artwork.json");
        let bytes = fs::read(&marker)?;
        let modified = fs::metadata(&marker)?.modified()?;
        fs::rename(&marker, member.join("old.json"))?;
        fs::write(&marker, &bytes)?;
        fs::File::options().write(true).open(&marker)?.set_modified(modified)?;
        assert_eq!(fs::read(&marker)?, bytes);
        assert_eq!(fs::metadata(&marker)?.modified()?, modified);
        Ok(())
    }

    #[cfg(windows)]
    #[test]
    fn windows_defaults_to_reviewed_rows_and_rejects_a_file_as_the_root() -> io::Result<()> {
        let root = Library::new()?;
        let member = root.add("art")?;
        let mut view = GalleryView::new(root.root());
        assert!(view.requires_review());
        refresh(&mut view);
        assert_eq!(view.state(), State::Ready);
        assert_eq!(view.rows().count(), 0);
        admit(&mut view)?;
        assert!(view.rows().any(|row| matches!(row.preview, Preview::Unavailable)));
        let mut bad = GalleryView::new(member.join("artwork.json").to_string_lossy().into_owned());
        refresh(&mut bad);
        assert_eq!(bad.state(), State::Failed(Failure::RootUnavailable));
        assert!(bad.next_thumbnail().is_none());
        Ok(())
    }

    #[test]
    fn browse_resolves_only_visible_receipts_across_review_gaps() -> io::Result<()> {
        use super::browse::{BrowseKey, BrowseRoster, Request};
        let root = Library::new()?;
        let a = root.add("a")?;
        let b = root.add("b")?;
        fs::write(root.0.join("order.txt"), "a\nb\n")?;
        let mut view = root.view();
        let snapshot =
            |v: &GalleryView| BrowseRoster::capture(v, false, false, false).ok_or_else(|| io::Error::other("roster"));
        let pending = snapshot(&view)?;
        assert!(pending.rows().is_empty());
        let first = admit(&mut view)?;
        let second = admit(&mut view)?;
        let full = snapshot(&view)?;
        let key = BrowseKey::Artwork(full.rows().last().ok_or_else(|| io::Error::other("missing row"))?.id.clone());
        assert!(pending.resolve(&full, &key).is_none());
        replace_marker(&a)?;
        assert!(!view.select(&first));
        let current = snapshot(&view)?;
        let flow = BrowseRoster::capture(&view, false, false, true).ok_or_else(|| io::Error::other("flow"))?;
        let plan = browse::Plan::prepare(&flow, &flow, true, Some(&key)).ok_or_else(|| io::Error::other("target"))?;
        assert_eq!(plan.target, Some(browse::Target { group: browse::Group::Rows, index: 0, children: 1 }));
        assert!(browse::Plan::prepare(&full, &current, false, None).is_none());
        assert_eq!(current.count_label(), Some("Page 1 of 1 · 1 shown"));
        assert!(full.resolve(&current, &key).is_none());
        let Some(Request::Select(token)) = current.resolve(&current, &key) else { return Err(io::Error::other("row")) };
        assert_eq!(token, second);
        replace_marker(&b)?;
        assert!(!view.select(&token));
        assert!(snapshot(&view)?.rows().is_empty());
        assert!(current.resolve(&snapshot(&view)?, &key).is_none());
        assert!(view.take_open(&token).is_err());
        Ok(())
    }

    #[test]
    fn short_panes_use_the_whole_height_and_move_only_as_far_as_needed() {
        assert!(single_flow(304., 102., 16.));
        assert!(single_flow(320., 750., 16.));
        assert!(single_flow(920., 439., 16.));
        assert!(single_flow(920., 500., 20.));
        assert!(!single_flow(480., 440., 16.));
        // The parent has a nonzero origin and a 102-point viewport.
        for (start, end, expected) in
            [(62., 142., 0.), (30., 110., 30.), (97., 177., -15.), (400., 480., -318.), (66., 198., -6.)]
        {
            assert!((reveal_delta(60., 162., start, end) - expected).abs() < f32::EPSILON);
        }
    }

    #[test]
    fn reviewed_reveal_waits_for_the_matching_publication_once() -> io::Result<()> {
        let root = Library::new()?;
        root.add("a")?;
        root.add("b")?;
        fs::write(root.0.join("order.txt"), "a\nb\n")?;
        let mut view = root.view();
        let _ = admit(&mut view)?;
        let token = admit(&mut view)?;
        assert!(view.select(&token));
        let selected = view.selected().cloned();
        assert!(view.set_filter(Filter { sort: Sort::Title, ..Filter::default() }));
        let mut reveal = SelectionReveal::capture(&view);
        assert!(reveal.is_some() && view.rows().next().is_none());
        assert_eq!(SelectionReveal::poll(&mut reveal, &view), None);
        let _ = admit(&mut view)?;
        assert_eq!(SelectionReveal::poll(&mut reveal, &view), None);
        assert!(reveal.is_some());
        let _ = admit(&mut view)?;
        assert_eq!(SelectionReveal::poll(&mut reveal, &view), Some(1));
        assert_eq!(SelectionReveal::poll(&mut reveal, &view), None);
        assert_eq!(view.selected(), selected.as_ref());

        let mut retired = SelectionReveal::capture(&view);
        refresh(&mut view);
        assert_eq!(SelectionReveal::poll(&mut retired, &view), None);
        assert!(retired.is_none());
        let mut refreshed = SelectionReveal::capture(&view);
        assert!(refreshed.is_some());
        let _ = admit(&mut view)?;
        let _ = admit(&mut view)?;
        assert_eq!(SelectionReveal::poll(&mut refreshed, &view), Some(1));
        assert_eq!(view.selected(), selected.as_ref());
        assert!(view.rows().any(|row| row.can_open));
        Ok(())
    }

    #[test]
    fn reviewed_reveal_retires_on_new_selection_or_failed_review() -> io::Result<()> {
        let root = Library::new()?;
        root.add("a")?;
        let member = root.add("b")?;
        fs::write(root.0.join("order.txt"), "a\nb\n")?;
        let mut view = root.view();
        let _ = admit(&mut view)?;
        let token = admit(&mut view)?;
        assert!(view.select(&token));
        refresh(&mut view);
        let mut pending = SelectionReveal::capture(&view);
        assert!(pending.is_some());
        let first = admit(&mut view)?;
        assert!(view.select(&first));
        assert_eq!(SelectionReveal::poll(&mut pending, &view), None);
        assert!(pending.is_none());
        let second = admit(&mut view)?;
        assert!(view.select(&second));
        assert_eq!(SelectionReveal::poll(&mut pending, &view), None);
        refresh(&mut view);
        let mut failed = SelectionReveal::capture(&view);
        let _ = admit(&mut view)?;
        let late = job(&mut view)?.read();
        assert!(failed.is_some());
        replace_marker(&member)?;
        assert!(!view.publish_thumbnail(late));
        assert_eq!(SelectionReveal::poll(&mut failed, &view), None);
        assert!(failed.is_none() && SelectionReveal::capture(&view).is_none());
        assert!(!view.rows().any(|row| row.selected));
        Ok(())
    }

    #[test]
    fn reveal_counts_only_currently_admitted_options() -> io::Result<()> {
        let root = Library::new()?;
        let member = root.add("a")?;
        root.add("b")?;
        fs::write(root.0.join("order.txt"), "a\nb\n")?;
        let mut view = root.view();
        let first = admit(&mut view)?;
        let second = admit(&mut view)?;
        assert!(view.select(&second));
        let reveal = SelectionReveal::capture(&view).ok_or_else(|| io::Error::other("selection"))?;
        assert_eq!(second.index, 1);
        // The first row loses its review before the next render.
        replace_marker(&member)?;
        assert!(!view.select(&first));
        assert_eq!(view.rows().count(), 1);
        assert_eq!(reveal.resolve(&view), Some(0));
        let pending = SelectionReveal::capture(&view).ok_or_else(|| io::Error::other("selection"))?;
        let _request = view.take_open(&second).map_err(|_| io::Error::other("handoff"))?;
        assert_eq!(pending.resolve(&view), None);
        assert!(SelectionReveal::capture(&view).is_none());
        Ok(())
    }

    #[test]
    fn reviewed_page_counts_only_displayed_rows_and_keeps_navigation() -> io::Result<()> {
        let root = Library::new()?;
        for n in 0..=PAGE_ROWS {
            root.add(&n.to_string())?;
        }
        fs::write(root.0.join("order.txt"), "0\n1\n2\n3\n4\n5\n6\n7\n8\n")?;
        let mut view = root.view();
        assert_eq!(view.page_label().as_deref(), Some("Page 1 of 2 · 0 shown"));
        assert!(view.status_message(false).contains("Checking saved artwork"));
        let first = admit(&mut view)?;
        assert!(view.select(&first));
        assert_eq!(view.page_label().as_deref(), Some("Page 1 of 2 · 1 shown"));
        let _held = view.take_open(&first).map_err(|_| io::Error::other("handoff"))?;
        assert_eq!(view.rows().count(), 0);
        assert!(view.status_message(false).contains("Open requested."));
        assert_eq!(view.page_label().as_deref(), Some("Page 1 of 2 · 0 shown"));
        assert!(view.show_page(1));
        let late = job(&mut view)?.read();
        replace_marker(&root.0.join("8"))?;
        assert!(!view.publish_thumbnail(late));
        assert_eq!(view.state(), State::Ready);
        assert_eq!(view.rows().count(), 0);
        assert_eq!(view.page_label().as_deref(), Some("Page 2 of 2 · 0 shown"));
        assert!(view.status_message(false).contains("Refresh to review"));
        assert!(!view.status_message(false).contains("Checking saved artwork"));
        assert!(view.show_page(0));
        Ok(())
    }

    #[test]
    fn reviewed_page_pins_only_admitted_rows_and_preserves_the_actual_selection() -> io::Result<()> {
        let root = Library::new()?;
        for n in 0..=PAGE_ROWS {
            root.add(&n.to_string())?;
        }
        fs::write(root.0.join("order.txt"), "0\n1\n2\n3\n4\n5\n6\n7\n8\n")?;
        let mut view = root.view();
        assert!(view.requires_review());
        assert_eq!(view.count(), PAGE_ROWS + 1);
        assert_eq!(view.rows().count(), 0);
        assert!(!view.model.select(0));
        let cancelled = job(&mut view)?;
        assert!(view.next_thumbnail().is_none());
        assert!(view.show_page(1));
        assert!(cancelled.cancelled());
        assert!(!view.publish_thumbnail(cancelled.read()));
        let last = admit(&mut view)?;
        assert!(view.select(&last));
        let id = view.selected().cloned().ok_or_else(|| io::Error::other("lost selection"))?;
        let pin = view.model.retained(&id).ok_or_else(|| io::Error::other("no retained receipt"))?;
        assert_eq!(Path::new(pin.path()), root.0.join("8"));
        assert!(view.show_page(0));
        assert!(!view.select(&last));
        for _ in 0..PAGE_ROWS {
            admit(&mut view)?;
        }
        assert_eq!(view.rows().count(), PAGE_ROWS);
        assert!(view.next_thumbnail().is_none());
        assert!(view.rows().all(|r| !r.selected && !r.can_open && matches!(r.preview, Preview::Unavailable)));
        assert!(view.set_filter(Filter { query: "absent".into(), ..Filter::default() }));
        assert_eq!(view.state(), State::NoMatches);
        assert_eq!(view.selected(), Some(&id));
        assert!(view.set_filter(Filter { query: "INK".into(), sort: Sort::Title, ..Filter::default() }));
        let pending = job(&mut view)?;
        refresh(&mut view);
        assert!(!view.publish_thumbnail(pending.read()));
        assert_eq!(view.first(), PAGE_ROWS);
        let current = admit(&mut view)?;
        assert_eq!(view.selected(), Some(&id));
        assert!(view.rows().any(|r| r.selected && r.can_open));
        let active = view.model.retained(&id).ok_or_else(|| io::Error::other("replaced pin"))?;
        assert!(Arc::ptr_eq(&active, &pin));
        let request = view.take_open(&current).map_err(|_| io::Error::other("handoff"))?;
        assert_eq!(request.reviewed_path(), Some(pin.path()));
        assert!(view.take_open(&current).is_err());
        assert_eq!(view.rows().count(), 0);
        assert!(view.selected().is_none());
        assert!(view.model.retained(&id).is_none());
        assert!(view.set_filter(Filter::default()));
        admit(&mut view)?;
        assert!(!view.rows().any(|r| r.can_open));
        Ok(())
    }

    #[test]
    fn equal_bytes_and_mtime_cannot_rebind_a_hidden_review() -> io::Result<()> {
        let root = Library::new()?;
        let member = root.add("a")?;
        let mut view = root.view();
        let token = admit(&mut view)?;
        assert!(view.select(&token));
        let id = view.selected().cloned().ok_or_else(|| io::Error::other("no selected row"))?;
        let held = view.model.retained(&id).ok_or_else(|| io::Error::other("no receipt"))?;
        let store = ArtworkStore::for_reading(root.root());
        assert!(held.still_current(&store));
        assert!(view.set_filter(Filter { query: "missing".into(), ..Filter::default() }));
        replace_marker(&member)?;
        assert!(!held.still_current(&store));
        assert!(view.set_filter(Filter::default()));
        let recheck = job(&mut view)?;
        assert!(recheck.retained.as_ref().is_some_and(|p| Arc::ptr_eq(p, &held)));
        assert!(!view.publish_thumbnail(recheck.read()));
        assert_eq!(view.rows().count(), 0);
        assert!(view.take_open(&token).is_err());
        refresh(&mut view);
        assert!(view.selected().is_none());
        let fresh = admit(&mut view)?;
        assert!(!view.rows().any(|row| row.artwork.id() == &id || row.can_open));
        assert!(view.select(&fresh));
        Ok(())
    }

    #[test]
    fn late_worker_and_click_cannot_approve_replacements() -> io::Result<()> {
        let root = Library::new()?;
        let member = root.add("item")?;
        let mut view = root.view();
        let waiting = job(&mut view)?.read();
        replace_marker(&member)?;
        assert!(!view.publish_thumbnail(waiting));
        assert_eq!(view.rows().count(), 0);
        refresh(&mut view);
        let token = admit(&mut view)?;
        let retired = root.0.join("retired");
        fs::rename(&member, &retired)?;
        fs::create_dir(&member)?;
        fs::rename(retired.join("artwork.json"), member.join("artwork.json"))?;
        assert!(!view.select(&token));
        assert!(view.take_open(&token).is_err());
        assert_eq!(view.rows().count(), 0);
        assert!(view.selected().is_none());
        refresh(&mut view);
        let active = admit(&mut view)?;
        assert!(view.select(&active));
        let request = view.take_open(&active).map_err(|_| io::Error::other("expected current request"))?;
        assert!(request.reviewed_path().is_some());
        replace_marker(&member)?;
        assert!(request.reviewed_path().is_none());
        Ok(())
    }

    #[test]
    fn read_only_reviews_do_not_require_preview_access_or_create_order_files() -> io::Result<()> {
        let root = Library::new()?;
        let member = root.add("art")?;
        let marker = member.join("artwork.json");
        let original = fs::read(&marker)?;
        fs::create_dir(member.join("thumbnail.png"))?;
        let mut view = root.view();
        let before = job(&mut view)?;
        let scan = view.refresh();
        view.cancel_refresh();
        assert!(!view.publish(scan.read()));
        assert!(!view.publish_thumbnail(before.read()));
        assert_eq!(view.state(), State::Failed(Failure::Cancelled));
        refresh(&mut view);
        let current = admit(&mut view)?;
        assert!(view.select(&current));
        assert!(view.rows().all(|row| row.can_open && matches!(row.preview, Preview::Unavailable)));
        assert_eq!(fs::read(&marker)?, original);
        assert!(member.join("thumbnail.png").is_dir());
        assert!(!root.0.join("order.txt").exists());
        let missing = root.0.join("absent");
        let mut unavailable = GalleryView::reviewed_rows(missing.to_string_lossy().into_owned());
        refresh(&mut unavailable);
        #[cfg(unix)]
        assert_eq!(unavailable.state(), State::Failed(Failure::Incomplete));
        #[cfg(windows)]
        assert_eq!(unavailable.state(), State::Failed(Failure::RootUnavailable));
        assert!(!missing.exists());
        Ok(())
    }
}
