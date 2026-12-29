//! Declarative Gallery entity state for GPUI. UI events carry a page token;
//! capture and PNG decoding run on background workers, admission on the entity.
//! No disk cache or canvas session is owned here.

use crate::gallery_model::{ArtworkId, Entry, Failure, Filter, GalleryModel, Listing, OpenRequest, Scan, Stamp, State};
use std::{
    fs,
    io::{self, Read},
    path::Path,
    sync::{
        Arc, Weak,
        atomic::{AtomicBool, Ordering},
    },
};

pub const PAGE_ROWS: usize = 8;
const MAX_ENCODED: u64 = 8 << 20;
const MAX_SIDE: u32 = 1024;
const MAX_DECODED: usize = 4 << 20;

#[derive(Clone)]
pub struct RowToken {
    page: Arc<AtomicBool>,
    index: usize,
}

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
}

impl GalleryView {
    pub fn new(root: String) -> Self {
        Self {
            model: GalleryModel::new(root),
            first: 0,
            page: Arc::new(AtomicBool::new(false)),
            cells: Vec::new(),
            busy: Weak::new(),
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

    pub fn rows(&self) -> impl Iterator<Item = Row<'_>> {
        self.cells.iter().enumerate().map(|(index, cell)| {
            let selected = Some(cell.row.id()) == self.selected();
            Row {
                token: RowToken { page: self.page.clone(), index },
                artwork: &cell.row,
                preview: &cell.preview,
                selected,
                can_open: selected && cell.review.is_some(),
            }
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
        Arc::ptr_eq(&self.page, &token.page)
            && self.cells.get(token.index).is_some()
            && self.first.checked_add(token.index).is_some_and(|at| self.model.select(at))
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
        let Some(dir) = review.reviewed_path() else {
            cell.preview = Preview::Changed;
            return false;
        };
        cell.preview = if observe(Path::new(dir)) == stamp { preview } else { Preview::Changed };
        // An unusable or missing optional thumbnail cannot veto a valid open.
        cell.review = Some(review);
        !matches!(cell.preview, Preview::Changed)
    }
}

impl Drop for GalleryView {
    fn drop(&mut self) {
        self.page.store(true, Ordering::Release);
    }
}

pub struct ThumbnailJob {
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

    pub fn read(self) -> ThumbnailReply {
        let content = self.read_current();
        ThumbnailReply { permit: self.permit, token: self.token, content }
    }

    fn read_current(&self) -> Option<(OpenRequest, Observation, Preview)> {
        if self.cancelled() {
            return None;
        }
        let review = self.row.review(&self.root)?;
        let dir = Path::new(review.reviewed_path()?);
        let before = observe(dir);
        let preview = match before {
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
    Missing,
    Rejected,
    File(Stamp),
}

fn observe(dir: &Path) -> Observation {
    match fs::symlink_metadata(dir.join("thumbnail.png")) {
        Ok(meta) => Stamp::file(meta).map_or(Observation::Rejected, Observation::File),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Observation::Missing,
        Err(_) => Observation::Rejected,
    }
}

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
#[cfg(feature = "core-adapter")]
pub mod native {
    use super::*;
    use crate::gallery_model::{Scope, Sort};
    use gpui::{App, ObjectFit, RenderImage, Window, div, img, prelude::*, px, rgb};
    use std::collections::HashMap;

    /// The host supplies its ordinary reviewed opener, including busy/confirmation
    /// policy. Without it this entity deliberately has no clickable Open control.
    pub type OpenHandoff = Box<dyn FnMut(OpenRequest, &mut Window, &mut App)>;

    pub struct GalleryPane {
        view: GalleryView,
        images: HashMap<ArtworkId, Arc<RenderImage>>,
        open: Option<OpenHandoff>,
        reading: bool,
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
        pub fn new(root: String, open: Option<OpenHandoff>, cx: &mut Context<Self>) -> Self {
            cx.on_release(|pane, app| pane.release_images(app)).detach();
            let mut pane = Self { view: GalleryView::new(root), images: HashMap::new(), open, reading: false };
            pane.refresh(cx);
            pane
        }

        fn release_images(&mut self, app: &mut App) {
            for image in self.images.drain().map(|(_, image)| image) {
                app.drop_image(image, None);
            }
        }

        pub fn refresh(&mut self, cx: &mut Context<Self>) {
            if self.reading {
                return;
            }
            self.reading = true;
            self.release_images(cx);
            let scan = self.view.refresh();
            let task = cx.background_spawn(async move { scan.read() });
            cx.spawn(async move |this, cx| {
                let result = task.await;
                let _ = this.update(cx, |pane, cx| {
                    pane.reading = false;
                    if pane.view.publish(result) {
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
                self.release_images(cx);
                self.schedule(cx);
                cx.notify();
            }
        }

        fn page(&mut self, number: usize, cx: &mut Context<Self>) {
            if self.view.show_page(number) {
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

        fn button(
            id: &'static str,
            label: &'static str,
            action: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
            cx: &mut Context<Self>,
        ) -> impl IntoElement {
            div()
                .id(id)
                .px_3()
                .py_2()
                .rounded_md()
                .bg(rgb(0x343136))
                .cursor_pointer()
                .on_click(cx.listener(move |pane, _, window, cx| action(pane, window, cx)))
                .child(label)
        }
    }

    impl Render for GalleryPane {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let filter = self.view.filter();
            let mut bar =
                div().flex().flex_wrap().items_center().gap_2().flex_shrink_0().child(div().text_xl().child("Gallery"));
            if self.view.state() == State::Loading {
                bar = bar.child(Self::button(
                    "gallery-cancel",
                    "Cancel",
                    |p, _, cx| {
                        p.view.cancel_refresh();
                        cx.notify();
                    },
                    cx,
                ));
            } else if !self.reading {
                bar = bar.child(Self::button("gallery-refresh", "Refresh", |p, _, cx| p.refresh(cx), cx));
            }
            let (sort_label, next_sort) = match filter.sort {
                Sort::Gallery => ("Gallery order", Sort::Recent),
                Sort::Recent => ("Most recent", Sort::Title),
                Sort::Title => ("Title", Sort::Gallery),
            };
            let (scope_label, next_scope) = match filter.scope {
                Scope::All => ("All artwork", Scope::Loose),
                Scope::Loose => ("Outside stacks", Scope::Stacked),
                Scope::Stacked => ("In stacks", Scope::All),
            };
            bar = bar
                .child(Self::button(
                    "gallery-sort",
                    sort_label,
                    move |p, _, cx| {
                        p.filter(Filter { sort: next_sort, ..p.view.filter().clone() }, cx);
                    },
                    cx,
                ))
                .child(Self::button(
                    "gallery-scope",
                    scope_label,
                    move |p, _, cx| {
                        p.filter(Filter { scope: next_scope, ..p.view.filter().clone() }, cx);
                    },
                    cx,
                ));
            if filter != &Filter::default() {
                bar = bar.child(Self::button("gallery-clear", "Reset", |p, _, cx| p.filter(Filter::default(), cx), cx));
            }
            let mut list = div().id("gallery-list").flex_1().min_h_0().overflow_y_scroll();
            let status = match self.view.state() {
                State::Loading => "Reading saved artwork…",
                State::Idle => "Refresh to load saved artwork.",
                State::Empty => "No saved artwork to show.",
                State::NoMatches => "No matching artwork. Reset the filters to see all artwork.",
                State::Failed(Failure::Cancelled) if self.reading => "Cancelling the gallery scan…",
                State::Failed(Failure::Cancelled) => "Gallery scan cancelled. Refresh to try again.",
                State::Failed(_) => "Couldn’t read the complete gallery. Check the folder and refresh.",
                State::Ready => "",
            };
            if !status.is_empty() {
                list = list.child(div().py_2().child(status));
            }
            let mut selected = None;
            for row in self.view.rows() {
                let (width, height) = row.artwork.dimensions();
                let mut details = format!("{width} × {height}");
                if let Some(stack) = row.artwork.stack() {
                    details.push_str("  ·  ");
                    details.push_str(stack);
                }
                let preview = div()
                    .w(px(84.))
                    .h(px(64.))
                    .flex_shrink_0()
                    .bg(rgb(0x111113))
                    .flex()
                    .items_center()
                    .justify_center();
                let preview = if matches!(row.preview, Preview::Ready(_))
                    && let Some(image) = self.images.get(row.artwork.id())
                {
                    preview.child(img(image.clone()).size_full().object_fit(ObjectFit::Contain))
                } else {
                    preview.text_xs().child(match row.preview {
                        Preview::Pending => "Loading…",
                        Preview::Changed => "Refresh",
                        Preview::HandedOff => "Requested",
                        Preview::Missing | Preview::Unreadable | Preview::Ready(_) => "No preview",
                    })
                };
                if row.can_open {
                    selected = Some(row.token.clone());
                }
                let token = row.token;
                list = list.child(
                    div()
                        .id(row.artwork.id().widget_key())
                        .flex()
                        .items_center()
                        .gap_3()
                        .p_2()
                        .bg(rgb(if row.selected { 0x73313a } else { 0x222124 }))
                        .cursor_pointer()
                        .on_click(cx.listener(move |pane, _, _, cx| {
                            if pane.view.select(&token) {
                                cx.notify();
                            }
                        }))
                        .child(preview)
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(div().truncate().child(row.artwork.title().to_owned()))
                                .child(div().truncate().text_xs().text_color(rgb(0xe8dfd0)).child(details)),
                        ),
                );
            }
            let page = self.view.first() / PAGE_ROWS;
            let count = self.view.count();
            let mut footer = div().flex().flex_wrap().items_center().gap_2().flex_shrink_0();
            if count > 0 {
                footer = footer.child(format!(
                    "{}–{} of {count}",
                    self.view.first() + 1,
                    (self.view.first() + PAGE_ROWS).min(count)
                ));
            }
            if let Some(prev) = page.checked_sub(1) {
                footer = footer.child(Self::button("gallery-prev", "Previous", move |p, _, cx| p.page(prev, cx), cx));
            }
            if self.view.first() + PAGE_ROWS < count {
                footer = footer.child(Self::button("gallery-next", "Next", move |p, _, cx| p.page(page + 1, cx), cx));
            }
            if self.open.is_none() {
                footer = footer.child("Document opening is unavailable.");
            } else if let Some(token) = selected {
                footer = footer.child(Self::button(
                    "gallery-open",
                    "Open",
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
            div()
                .size_full()
                .flex()
                .flex_col()
                .gap_2()
                .p_3()
                .bg(rgb(0x19181a))
                .text_color(rgb(0xece7e2))
                .text_sm()
                .child(bar)
                .child(list)
                .child(footer)
        }
    }
}

#[cfg(test)]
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
        view.set_filter(Filter::default());
        let notice = view.refresh();
        assert_eq!(view.state(), State::Loading);
        assert!(view.publish(notice.read()));
        assert_eq!(view.selected(), chosen.as_ref());
        assert_eq!(view.rows().position(|r| r.selected), Some(0));
        let result = next(&mut view)?.read();
        assert!(view.publish_thumbnail(result));
        let offer = view.take_open(&token(&view, 0)?).map_err(|_| io::Error::other("expected approval"))?;
        assert_eq!(offer.reviewed_path().map(Path::new), Some(root.0.join("s/c").as_path()));
        assert!(view.take_open(&token(&view, 0)?).is_err());
        assert!(first.exists());
        Ok(())
    }

    #[test]
    fn scan_generation_cancel_failure_and_read_only_source() -> io::Result<()> {
        let root = Root::new()?;
        let mut view = root.view();
        refresh(&mut view);
        assert_eq!(view.state(), State::Empty);
        let old = view.refresh().read();
        let a = root.art("art", "First")?;
        let importing = root.art("incoming", "Hidden")?;
        fs::write(importing.join("making.run"), b"held")?;
        let marker = a.join("artwork.json");
        let original = fs::read(&marker)?;
        let stamp = Stamp::file(fs::symlink_metadata(&marker)?);
        let cancelled = view.refresh();
        view.cancel_refresh();
        assert!(!view.publish(cancelled.read()));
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
