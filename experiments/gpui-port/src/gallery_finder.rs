//! Read-only Linux Finder. A row and its verified snapshot carry no ordinary
//! document-open capability. The host supplies a configured Gallery root.
use menrva_core::{
    FinderCoverage, FinderError, FinderIndex, FinderPrepareError, FinderPrintSize, FinderPublicPreview,
    FinderQueryResult, FinderRow, FinderSavedNameMatches, FinderSavedNameTerms, FinderSelection, FinderSort,
    FinderWorker,
};
use std::{
    io,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

pub const PAGE: usize = 8;
const QUERY_BYTES: usize = 1024;
const FIELD_BYTES: usize = 128;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Filters {
    stored: Option<(u32, u32)>,
    print: Option<FinderPrintSize>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum InvalidFilter {
    StoredPixels,
    PrintSize,
}

fn positive(input: &str) -> Option<u32> {
    if input.len() > FIELD_BYTES {
        return None;
    }
    input.trim().parse::<u32>().ok().filter(|&v| v > 0)
}

fn hundredths(input: &str) -> Option<u32> {
    if input.len() > FIELD_BYTES {
        return None;
    }
    let input = input.trim();
    let input = input.strip_prefix('+').unwrap_or(input);
    let (whole, tail) = input.split_once('.').map_or((input, None), |(a, b)| (a, Some(b)));
    if !whole.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let whole = if whole.is_empty() { 0 } else { whole.parse::<u32>().ok()? };
    let fraction = match tail {
        None => 0,
        Some(x) if (1..=2).contains(&x.len()) && x.bytes().all(|b| b.is_ascii_digit()) => {
            x.parse::<u32>().ok()? * if x.len() == 1 { 10 } else { 1 }
        }
        _ => return None,
    };
    whole.checked_mul(100)?.checked_add(fraction).filter(|&n| n != 0)
}

impl Filters {
    /// Accept only whole committed fields. Stored pixels use the original axes.
    /// The core checks print dimensions in saved orientation with upward rounding.
    pub fn parse(width: &str, height: &str, print_mm_ppi: Option<(&str, &str, &str)>) -> Result<Self, InvalidFilter> {
        let stored = if width.len() <= FIELD_BYTES
            && height.len() <= FIELD_BYTES
            && width.trim().is_empty()
            && height.trim().is_empty()
        {
            None
        } else {
            Some((
                positive(width).ok_or(InvalidFilter::StoredPixels)?,
                positive(height).ok_or(InvalidFilter::StoredPixels)?,
            ))
        };
        let print = if let Some((w, h, ppi)) = print_mm_ppi {
            let make = || FinderPrintSize::from_hundredths_mm(hundredths(w)?, hundredths(h)?, positive(ppi)?);
            Some(make().ok_or(InvalidFilter::PrintSize)?)
        } else {
            None
        };
        Ok(Self { stored, print })
    }
    pub fn stored_pixels(self) -> Option<(u32, u32)> {
        self.stored
    }
    pub fn minimum_print_pixels(self) -> Option<(u32, u32)> {
        self.print.map(|p| p.minimum_pixels())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Phase {
    Indexing,
    Searching,
    Ready,
    Cancelled,
    Invalid(InvalidFilter),
    Failed(FinderError),
    Unavailable,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Check {
    Manifest,
    PublicPreview,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Detail {
    None,
    Pending(Check),
    ManifestVerified,
    Snapshot,
    Cancelled,
    VerificationFailed(FinderError),
    PreviewFailed(FinderPrepareError),
}

/// Route only the keys already admitted by the shell's current Finder modal.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FinderCommand {
    Up,
    Down,
    PageUp,
    PageDown,
    Verify,
    Preview,
    Cancel,
}

#[derive(Clone)]
pub struct RowKey {
    page: Arc<()>,
    at: usize,
}

pub struct Hit<'a> {
    /// Stable within a capture even when the display order changes.
    pub source_key: (u64, usize),
    pub key: RowKey,
    pub row: &'a FinderRow,
    pub selected: bool,
    pub saved_words: Option<FinderSavedNameTerms<'a>>,
}

/// A button action belongs to one selection, including after selecting A, B, A.
#[derive(Clone)]
pub struct Choice {
    owner: Arc<()>,
    at: usize,
    selection: FinderSelection,
}

enum Request {
    Query(String, Filters, FinderSort),
    Inspect(Check, FinderSelection),
}
enum Answer {
    Matches(Result<FinderQueryResult, FinderError>),
    Manifest(Result<(), FinderError>),
    Preview(Result<FinderPublicPreview, FinderPrepareError>),
}

struct Job {
    index: Arc<FinderIndex>,
    stopped: Arc<AtomicBool>,
    request: Request,
}

struct Reply {
    index: Arc<FinderIndex>,
    stopped: Arc<AtomicBool>,
    answer: Answer,
}

impl Job {
    fn run(self) -> Reply {
        let Self { index, stopped, request } = self;
        let cancelled = || stopped.load(Ordering::Acquire) || !index.is_current();
        let answer = match request {
            Request::Query(query, filter, sort) => Answer::Matches(index.query_filtered_with_saved_names_cancellable(
                &query,
                filter.stored,
                filter.print,
                sort,
                cancelled,
            )),
            Request::Inspect(Check::Manifest, choice) => Answer::Manifest(if cancelled() {
                Err(FinderError::Cancelled)
            } else {
                // A validated manifest proves just the manifest. Never retain the bytes as an opener.
                index.validate(&choice).map(drop)
            }),
            Request::Inspect(Check::PublicPreview, choice) => Answer::Preview(if cancelled() {
                Err(FinderPrepareError::Cancelled)
            } else {
                // Core keeps the lease alive across decoding, composition and final confirmation.
                index
                    .begin_raster_preparation(&choice)
                    .and_then(|preparation| preparation.finish_public_preview(cancelled))
            }),
        };
        Reply { index, stopped, answer }
    }
}

/// One core capture worker and one replaceable pending request. The GPUI
/// driver runs at most one query/inspection task until its reply is consumed.
struct Finder {
    root: PathBuf,
    indexer: FinderWorker,
    capturing: Option<u64>,
    generation: u64,
    index: Option<Arc<FinderIndex>>,
    phase: Phase,
    text: Option<String>,
    revision: u64,
    filters: Result<Filters, InvalidFilter>,
    sort: FinderSort,
    pending: Option<Request>,
    active: Option<Arc<AtomicBool>>,
    page: Arc<()>,
    first: usize,
    matches: Vec<usize>,
    aliases: Option<FinderSavedNameMatches>,
    choice: Option<Choice>,
    detail: Detail,
    pixels: Option<FinderPublicPreview>,
}

impl Finder {
    fn new(root: PathBuf, text: &str) -> io::Result<Self> {
        let mut finder = Self {
            root,
            indexer: FinderWorker::new()?,
            capturing: None,
            generation: 0,
            index: None,
            phase: Phase::Unavailable,
            revision: 0,
            text: (text.len() <= QUERY_BYTES).then(|| text.to_owned()),
            filters: Ok(Filters::default()),
            sort: FinderSort::GalleryOrder,
            pending: None,
            active: None,
            page: Arc::new(()),
            first: 0,
            matches: Vec::new(),
            aliases: None,
            choice: None,
            detail: Detail::None,
            pixels: None,
        };
        finder.refresh();
        Ok(finder)
    }

    fn stop_job(&mut self) {
        if let Some(flag) = self.active.take() {
            flag.store(true, Ordering::Release);
        }
        self.pending = None;
        self.detail = Detail::None;
        self.pixels = None;
    }

    fn clear_matches(&mut self) {
        self.stop_job();
        self.page = Arc::new(());
        self.matches.clear();
        self.first = 0;
        self.aliases = None;
        self.choice = None;
    }

    fn refresh(&mut self) {
        self.clear_matches();
        self.indexer.cancel();
        self.index = None;
        self.capturing = self.indexer.request(self.root.clone());
        self.phase = if self.capturing.is_some() { Phase::Indexing } else { Phase::Unavailable };
    }

    fn poll(&mut self) -> bool {
        let Some(done) = self.indexer.poll() else { return false };
        if self.capturing != Some(done.generation) {
            return false;
        }
        self.capturing = None;
        match done.result {
            Ok(index) if index.is_current() => {
                self.generation = done.generation;
                self.index = Some(index);
                self.query();
            }
            Ok(_) => self.phase = Phase::Failed(FinderError::StaleSelection),
            Err(error) => self.phase = Phase::Failed(error),
        }
        true
    }

    fn query(&mut self) {
        self.clear_matches();
        if self.index.is_none() {
            return;
        }
        match (&self.text, self.filters) {
            (_, Err(error)) => self.phase = Phase::Invalid(error),
            (None, _) => self.phase = Phase::Failed(FinderError::QueryTooLong),
            (Some(text), Ok(filters)) => {
                self.pending = Some(Request::Query(text.clone(), filters, self.sort));
                self.phase = Phase::Searching;
            }
        }
    }

    /// Rapid commits can return to identical text before notification. The
    /// intermediate change must still invalidate an earlier choice or reply.
    fn commit(&mut self, revision: u64, text: &str) -> bool {
        if revision <= self.revision {
            return false;
        }
        self.revision = revision;
        if !self.edit(text) {
            self.query();
        }
        true
    }

    fn edit(&mut self, text: &str) -> bool {
        if self.text.as_deref() == Some(text) || (self.text.is_none() && text.len() > QUERY_BYTES) {
            return false;
        }
        self.text = (text.len() <= QUERY_BYTES).then(|| text.to_owned());
        self.query();
        true
    }

    fn filter(&mut self, filters: Result<Filters, InvalidFilter>) -> bool {
        if self.filters == filters {
            return false;
        }
        self.filters = filters;
        self.query();
        true
    }

    fn set_sort(&mut self, sort: FinderSort) -> bool {
        if self.sort == sort {
            return false;
        }
        self.sort = sort;
        self.query();
        true
    }

    fn take_job(&mut self) -> Option<Job> {
        if self.active.is_some() {
            return None;
        }
        let request = self.pending.take()?;
        let index = self.index.clone()?;
        let stopped = Arc::new(AtomicBool::new(false));
        self.active = Some(stopped.clone());
        Some(Job { index, stopped, request })
    }

    fn accept(&mut self, reply: Reply) -> bool {
        if !self.active.as_ref().is_some_and(|flag| Arc::ptr_eq(flag, &reply.stopped))
            || reply.stopped.load(Ordering::Acquire)
            || !self.index.as_ref().is_some_and(|index| Arc::ptr_eq(index, &reply.index))
        {
            return false;
        }
        self.active = None;
        if !reply.index.is_current() {
            self.clear_matches();
            self.phase = Phase::Failed(FinderError::StaleSelection);
            return true;
        }
        match reply.answer {
            Answer::Matches(Ok(result)) => {
                (self.matches, self.aliases) = result.into_parts();
                self.phase = Phase::Ready;
            }
            Answer::Matches(Err(error)) => self.phase = Phase::Failed(error),
            Answer::Manifest(result) => {
                self.detail = match result {
                    Ok(()) => Detail::ManifestVerified,
                    Err(error) => Detail::VerificationFailed(error),
                }
            }
            Answer::Preview(result) => {
                self.detail = match result {
                    Ok(pixels) => {
                        self.pixels = Some(pixels);
                        Detail::Snapshot
                    }
                    Err(error) => Detail::PreviewFailed(error),
                }
            }
        }
        true
    }

    fn coverage(&self) -> Option<FinderCoverage> {
        self.index.as_ref().map(|index| index.coverage())
    }

    fn hits(&self) -> impl Iterator<Item = Hit<'_>> {
        self.matches.iter().enumerate().skip(self.first).take(PAGE).filter_map(|(at, &row)| {
            let index = self.index.as_ref()?;
            if !index.is_current() {
                return None;
            }
            Some(Hit {
                source_key: (self.generation, row),
                key: RowKey { page: self.page.clone(), at },
                row: index.rows().get(row)?,
                saved_words: self.aliases.as_ref().and_then(|names| names.terms(index, row)),
                selected: self.choice.as_ref().is_some_and(|c| c.at == at),
            })
        })
    }

    fn turn(&mut self, page: &Arc<()>, forward: bool) -> bool {
        if self.phase != Phase::Ready || !Arc::ptr_eq(page, &self.page) {
            return false;
        }
        let next = if forward { self.first.checked_add(PAGE) } else { self.first.checked_sub(PAGE) };
        let Some(next) = next.filter(|&at| at < self.matches.len()) else { return false };
        self.stop_job();
        self.page = Arc::new(());
        self.choice = None;
        self.first = next;
        true
    }

    fn choose(&mut self, key: &RowKey) -> bool {
        if !Arc::ptr_eq(&self.page, &key.page)
            || key.at < self.first
            || key.at - self.first >= PAGE
            || self.choice.as_ref().is_some_and(|c| c.at == key.at)
        {
            return false;
        }
        let selection = self.matches.get(key.at).and_then(|&row| self.index.as_ref()?.select(row));
        let Some(selection) = selection else {
            return false;
        };
        self.stop_job();
        self.choice = Some(Choice { owner: Arc::new(()), at: key.at, selection });
        true
    }

    fn inspect(&mut self, choice: &Choice, what: Check) -> bool {
        if !self.choice.as_ref().is_some_and(|c| Arc::ptr_eq(&c.owner, &choice.owner))
            || self.detail == Detail::Pending(what)
            || !self.index.as_ref().is_some_and(|i| i.is_current())
        {
            return false;
        }
        self.stop_job();
        self.pending = Some(Request::Inspect(what, choice.selection.clone()));
        self.detail = Detail::Pending(what);
        true
    }

    fn command(&mut self, command: FinderCommand) -> bool {
        use FinderCommand::*;
        match command {
            Cancel => self.cancel(),
            Verify | Preview => {
                let Some(choice) = self.choice.clone() else { return false };
                self.inspect(&choice, if command == Verify { Check::Manifest } else { Check::PublicPreview })
            }
            Up | Down | PageUp | PageDown => {
                if self.phase != Phase::Ready {
                    return false;
                }
                let Some(last) = self.matches.len().checked_sub(1) else { return false };
                let up = matches!(command, Up | PageUp);
                let step = if matches!(command, PageUp | PageDown) { PAGE } else { 1 };
                let at = self.choice.as_ref().map_or(if up { last } else { 0 }, |c| {
                    if up { c.at.saturating_sub(step) } else { c.at.saturating_add(step).min(last) }
                });
                if at / PAGE != self.first / PAGE {
                    self.first = at / PAGE * PAGE;
                    self.page = Arc::new(());
                }
                self.choose(&RowKey { page: self.page.clone(), at })
            }
        }
    }

    fn cancel(&mut self) -> bool {
        if self.capturing.take().is_some() {
            self.indexer.cancel();
        } else if matches!(self.detail, Detail::Pending(_)) {
            self.stop_job();
            self.detail = Detail::Cancelled;
            return true;
        } else if self.phase != Phase::Searching {
            return false;
        }
        self.clear_matches();
        self.phase = Phase::Cancelled;
        true
    }

    fn close(&mut self) {
        self.indexer.cancel();
        self.capturing = None;
        self.index = None;
        self.clear_matches();
        self.phase = Phase::Cancelled;
    }
}

impl Drop for Finder {
    fn drop(&mut self) {
        self.close();
    }
}

impl Finder {
    fn status(&self) -> String {
        match self.phase {
            Phase::Indexing => "Reading the saved Gallery…".into(),
            Phase::Searching => "Searching…".into(),
            Phase::Cancelled => "Search cancelled. Refresh to start again.".into(),
            Phase::Invalid(InvalidFilter::StoredPixels) => {
                "Enter both stored dimensions as positive whole pixels.".into()
            }
            Phase::Invalid(InvalidFilter::PrintSize) => {
                "Enter positive millimetres to two decimal places and whole pixels per inch.".into()
            }
            Phase::Failed(FinderError::QueryTooLong) => "Use fewer words or a shorter query.".into(),
            Phase::Failed(FinderError::RootUnavailable) => {
                "Can’t read this Gallery. Check its location and refresh.".into()
            }
            Phase::Failed(_) => "This search is no longer current. Refresh to try again.".into(),
            Phase::Unavailable => "Finder is unavailable.".into(),
            Phase::Ready if self.matches.is_empty() => "No matching artwork.".into(),
            Phase::Ready => {
                format!("{}–{} of {}", self.first + 1, (self.first + PAGE).min(self.matches.len()), self.matches.len())
            }
        }
    }
}

impl Detail {
    fn label(self) -> &'static str {
        match self {
            Self::None => "Choose a result to verify its saved manifest or preview public layers.",
            Self::Pending(Check::Manifest) => "Checking the saved manifest…",
            Self::Pending(Check::PublicPreview) => "Preparing a public preview…",
            Self::ManifestVerified => "Saved manifest verified. Layer files were not checked.",
            Self::Snapshot => "Saved raster snapshot · Private layers omitted",
            Self::Cancelled => "Check cancelled.",
            Self::VerificationFailed(_)
            | Self::PreviewFailed(FinderPrepareError::Stale | FinderPrepareError::Selection(_)) => {
                "The saved source changed or couldn’t be verified. Refresh Finder."
            }
            Self::PreviewFailed(FinderPrepareError::Unsupported) => {
                "Public preview is unavailable for this document or its blending settings."
            }
            Self::PreviewFailed(FinderPrepareError::Limit) => "This artwork exceeds the public preview limits.",
            Self::PreviewFailed(FinderPrepareError::Cancelled) => "Preview cancelled.",
            Self::PreviewFailed(FinderPrepareError::Refused) => "The saved source is busy or unavailable.",
            Self::PreviewFailed(FinderPrepareError::InvalidPixels | FinderPrepareError::InvalidManifest) => {
                "The saved raster or manifest could not be verified."
            }
        }
    }
}

#[cfg(feature = "core-adapter")]
pub mod native {
    use super::*;
    use crate::{
        search_editor::{QueryEdit, SearchEditor},
        studio_theme::{ChromeTokens, EdgeRole, SurfaceRole, TextRole, Theme, native::colour},
    };
    use gpui::{
        App, ClickEvent, Context, Entity, ObjectFit, RenderImage, Role, Subscription, Window, div, img, prelude::*, px,
    };
    use std::time::Duration;

    /// The editor, focus handle and modal permit belong to the shell. Use a
    /// new editor and panel for a different root or modal owner.
    pub struct FinderPanel {
        finder: Finder,
        editor: Entity<SearchEditor>,
        _commits: Subscription,
        _edits: Subscription,
        theme: ChromeTokens,
        polling: bool,
        running: bool,
        image: Option<Arc<RenderImage>>,
    }

    fn display_image(reply: &Reply) -> Option<Arc<RenderImage>> {
        let Answer::Preview(Ok(pixels)) = &reply.answer else {
            return None;
        };
        if reply.stopped.load(Ordering::Acquire) || !reply.index.is_current() {
            return None;
        }
        let (w, h) = (pixels.width, pixels.height);
        if !(1..=1024).contains(&w)
            || !(1..=1024).contains(&h)
            || pixels.rgba.len() != usize::try_from(w.checked_mul(h)?.checked_mul(4)?).ok()?
        {
            return None;
        }
        // Straight sRGB RGBA from core, BGRA for GPUI's static image path.
        let mut frame = pixels.rgba.clone();
        for [r, _, b, _] in frame.as_chunks_mut::<4>().0 {
            std::mem::swap(r, b);
        }
        let buffer = image::RgbaImage::from_raw(w, h, frame)?;
        Some(Arc::new(RenderImage::new([image::Frame::new(buffer)])))
    }

    impl FinderPanel {
        pub fn mount(
            root: PathBuf,
            editor: Entity<SearchEditor>,
            theme: Theme,
            app: &mut App,
        ) -> io::Result<Entity<Self>> {
            let source = editor.read(app);
            if !source.permit().is_live() {
                return Err(io::Error::other("Finder editor has expired"));
            }
            let mut finder = Finder::new(root, source.committed_query())?;
            finder.revision = source.revision();
            Ok(app.new(move |cx: &mut Context<Self>| {
                let commits = cx.subscribe(&editor, |panel, entity, edit: &QueryEdit, cx| {
                    let field = entity.read(cx);
                    if field.permit().is_live()
                        && field.permit().id() == edit.owner
                        && field.revision() == edit.revision
                        && field.committed_query() == edit.query
                        && panel.finder.commit(edit.revision, &edit.query)
                    {
                        panel.changed(cx);
                    }
                });
                // Reconciliation can update committed content without emitting QueryEdit.
                let edits = cx.observe(&editor, |panel, _, cx| {
                    panel.current(cx);
                });
                cx.on_release(|panel, app| {
                    panel.finder.close();
                    panel.retire_image(app);
                })
                .detach();
                let mut panel = Self {
                    finder,
                    editor,
                    _commits: commits,
                    _edits: edits,
                    theme: theme.tokens(),
                    polling: false,
                    running: false,
                    image: None,
                };
                panel.pump(cx);
                panel
            }))
        }

        fn retire_image(&mut self, app: &mut App) {
            if let Some(image) = self.image.take() {
                app.drop_image(image, None);
            }
        }

        fn changed(&mut self, cx: &mut Context<Self>) {
            self.retire_image(cx);
            self.pump(cx);
            cx.notify();
        }

        /// Check live text even when a click beats the queued commit event.
        fn current(&mut self, cx: &mut Context<Self>) -> bool {
            let editor = self.editor.read(cx);
            if !editor.permit().is_live() {
                self.finder.close();
                self.retire_image(cx);
                cx.notify();
                return false;
            }
            if self.finder.commit(editor.revision(), editor.committed_query()) {
                self.changed(cx);
                return false;
            }
            true
        }

        /// The host routes unmodified Finder keys only after checking modal
        /// focus and IME ownership, including a commit on the current event.
        pub fn command(&mut self, command: FinderCommand, cx: &mut Context<Self>) -> bool {
            if self.editor.read(cx).composing() || !self.current(cx) || !self.finder.command(command) {
                return false;
            }
            self.changed(cx);
            true
        }

        /// Host custom numeric fields must deliver complete, committed input.
        /// Invalid fields clear prior results rather than searching a prefix.
        pub fn filters(&mut self, fields: Result<Filters, InvalidFilter>, cx: &mut Context<Self>) {
            if self.editor.read(cx).permit().is_live() && self.finder.filter(fields) {
                self.changed(cx);
            }
        }

        pub fn refresh(&mut self, cx: &mut Context<Self>) {
            if self.editor.read(cx).permit().is_live() {
                let editor = self.editor.read(cx);
                self.finder.commit(editor.revision(), editor.committed_query());
                self.finder.refresh();
                self.changed(cx);
            }
        }

        /// Call when the shell hides a retained entity. The shell separately
        /// revokes the editor permit when its own modal closes.
        pub fn suspend(&mut self, cx: &mut Context<Self>) {
            self.finder.close();
            self.retire_image(cx);
            cx.notify();
        }

        fn pump(&mut self, cx: &mut Context<Self>) {
            if self.finder.capturing.is_some() && !self.polling {
                self.polling = true;
                let timer = cx.background_executor().timer(Duration::from_millis(24));
                cx.spawn(async move |this, cx| {
                    timer.await;
                    let _ = this.update(cx, |panel, cx| {
                        panel.polling = false;
                        if !panel.current(cx) {
                            return;
                        }
                        if panel.finder.poll() {
                            cx.notify();
                        }
                        panel.pump(cx);
                    });
                })
                .detach();
            }
            if self.running {
                return;
            }
            let Some(job) = self.finder.take_job() else {
                return;
            };
            self.running = true;
            let task = cx.background_spawn(async move {
                let reply = job.run();
                let image = display_image(&reply);
                (reply, image)
            });
            cx.spawn(async move |this, cx| {
                let (reply, image) = task.await;
                let _ = this.update(cx, |panel, cx| {
                    panel.running = false;
                    if !panel.current(cx) {
                        return;
                    }
                    if panel.finder.accept(reply) {
                        panel.retire_image(cx);
                        if panel.finder.pixels.take().is_some() {
                            panel.image = image;
                            if panel.image.is_none() {
                                panel.finder.detail = Detail::PreviewFailed(FinderPrepareError::InvalidPixels);
                            }
                        }
                        cx.notify();
                    }
                    panel.pump(cx);
                });
            })
            .detach();
        }

        fn button(
            &self,
            id: &'static str,
            label: &'static str,
            run: impl Fn(&mut Finder) -> bool + 'static,
            cx: &mut Context<Self>,
        ) -> impl IntoElement {
            div()
                .id(id)
                .role(Role::Button)
                .aria_label(label)
                .px_3()
                .py_2()
                .rounded_md()
                .border_1()
                .border_color(colour(self.theme.edge(EdgeRole::Control)))
                .bg(colour(self.theme.surface(SurfaceRole::Panel)))
                .cursor_pointer()
                .on_click(cx.listener(move |panel, _: &ClickEvent, _, cx| {
                    if panel.current(cx) && run(&mut panel.finder) {
                        panel.changed(cx);
                    }
                }))
                .child(label)
        }
    }

    impl Render for FinderPanel {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let t = self.theme;
            let pane = div()
                .size_full()
                .flex()
                .flex_col()
                .gap_2()
                .p_3()
                .bg(colour(t.surface(SurfaceRole::Chrome)))
                .text_color(colour(t.text(TextRole::Primary)))
                .text_sm();
            if !self.editor.read(cx).permit().is_live() {
                return pane.child("Finder closed.");
            }
            let f = &self.finder;
            let (label, next) = match f.sort {
                FinderSort::GalleryOrder => ("Gallery order", FinderSort::MostRecent),
                FinderSort::MostRecent => ("Most recent", FinderSort::Title),
                FinderSort::Title => ("Title", FinderSort::GalleryOrder),
            };
            let mut bar = div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_2()
                .child(div().text_xl().child("Gallery Finder"))
                .child(self.button(
                    "finder-refresh",
                    "Refresh",
                    |f| {
                        f.refresh();
                        true
                    },
                    cx,
                ))
                .child(self.button("finder-sort", label, move |f| f.set_sort(next), cx));
            if matches!(f.phase, Phase::Indexing | Phase::Searching) || matches!(f.detail, Detail::Pending(_)) {
                bar = bar.child(self.button("finder-cancel", "Cancel", Finder::cancel, cx));
            }
            if f.filters != Ok(Filters::default()) {
                bar = bar.child(self.button(
                    "finder-clear",
                    "Clear size filters",
                    |f| f.filter(Ok(Filters::default())),
                    cx,
                ));
            }
            let mut list = div()
                .id("finder-results")
                .role(Role::ListBox)
                .aria_label("Saved artwork")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll();
            for hit in f.hits() {
                let (w, h) = hit.row.saved_dimensions();
                let mut detail = format!("{w} × {h} px");
                if let Some(stack) = hit.row.stack_title() {
                    detail.push_str("  ·  ");
                    detail.push_str(stack);
                }
                if let Some(words) = hit.saved_words {
                    detail.push_str("  ·  Saved name matched ");
                    detail.push_str(&words.iter().collect::<Vec<_>>().join(", "));
                }
                let key = hit.key;
                let id = format!(
                    "finder-hit-{}-{}-{}",
                    self.editor.read(cx).permit().id().owner.0.get(),
                    hit.source_key.0,
                    hit.source_key.1
                );
                let bg = if hit.selected { SurfaceRole::Selected } else { SurfaceRole::Panel };
                let edge = if hit.selected { EdgeRole::Selected } else { EdgeRole::Control };
                list = list.child(
                    div()
                        .id(id)
                        .role(Role::ListBoxOption)
                        .aria_selected(hit.selected)
                        .aria_label(hit.row.title.clone())
                        .aria_description(detail.clone())
                        .bg(colour(t.surface(bg)))
                        .border_l_2()
                        .border_color(colour(t.edge(edge)))
                        .p_2()
                        .cursor_pointer()
                        .on_click(cx.listener(move |panel, _: &ClickEvent, _, cx| {
                            if panel.current(cx) && panel.finder.choose(&key) {
                                panel.changed(cx);
                            }
                        }))
                        .child(div().truncate().child(hit.row.title.clone()))
                        .child(
                            div().truncate().text_xs().text_color(colour(t.text(TextRole::Secondary))).child(detail),
                        ),
                );
            }
            let mut summary = div()
                .id("finder-status")
                .role(Role::Status)
                .flex()
                .flex_wrap()
                .gap_2()
                .items_center()
                .child(f.status());
            if let Some(c) = f.coverage().filter(|c| c.incomplete()) {
                summary = summary.child(format!(
                    "Partial index · {} omitted{}{}",
                    c.omitted,
                    if c.budget_limited { " · scan limit reached" } else { "" },
                    if c.order_incomplete { " · saved order incomplete" } else { "" }
                ));
            }
            if let Ok(filters) = f.filters {
                if let Some((w, h)) = filters.stored_pixels() {
                    summary = summary.child(format!("Stored {w} × {h} px"));
                }
                if let Some((w, h)) = filters.minimum_print_pixels() {
                    summary = summary.child(format!("Print minimum {w} × {h} px"));
                }
            }
            if f.first > 0 {
                let page = f.page.clone();
                summary = summary.child(self.button("finder-back", "Previous", move |f| f.turn(&page, false), cx));
            }
            if f.first + PAGE < f.matches.len() {
                let page = f.page.clone();
                summary = summary.child(self.button("finder-more", "Next", move |f| f.turn(&page, true), cx));
            }
            let mut actions = div().flex().flex_wrap().gap_2().items_center();
            if let Some(choice) = &f.choice {
                for (what, id, label) in [
                    (Check::Manifest, "finder-verify", "Verify manifest"),
                    (Check::PublicPreview, "finder-preview", "Preview public layers"),
                ] {
                    if f.detail != Detail::Pending(what) {
                        let choice = choice.clone();
                        actions = actions.child(self.button(id, label, move |f| f.inspect(&choice, what), cx));
                    }
                }
                if let Some(hit) = f.hits().find(|hit| hit.selected)
                    && let (w @ 1.., h @ 1..) = (hit.row.width, hit.row.height)
                    && let Ok(filter) = f.filters
                    && filter.stored != Some((w, h))
                {
                    let choice = choice.clone();
                    actions = actions.child(self.button(
                        "finder-size",
                        "Match stored size",
                        move |f| {
                            f.choice.as_ref().is_some_and(|c| Arc::ptr_eq(&c.owner, &choice.owner))
                                && f.filter(Ok(Filters { stored: Some((w, h)), ..filter }))
                        },
                        cx,
                    ));
                }
            }
            let mut result = div()
                .flex()
                .flex_col()
                .gap_2()
                .child(actions)
                .child(div().id("finder-detail").role(Role::Status).child(f.detail.label()));
            if let Some(image) = &self.image {
                result = result.child(img(image.clone()).w_full().h(px(160.)).object_fit(ObjectFit::Contain));
            }
            pane.child(bar).child(self.editor.clone()).child(summary).child(list).child(result).child(
                div()
                    .text_xs()
                    .text_color(colour(t.text(TextRole::Secondary)))
                    .child("Read-only · Editing and saving are unavailable in Finder."),
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs,
        os::unix::fs::symlink,
        path::Path,
        sync::atomic::AtomicUsize,
        time::{Duration, Instant},
    };

    struct Gallery(PathBuf);
    impl Gallery {
        fn new() -> io::Result<Self> {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let p = std::env::temp_dir().canonicalize()?.join(format!(
                "menrva-finder-gpui-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&p)?;
            Ok(Self(p))
        }
        fn art(&self, folder: &str, title: &str) -> io::Result<PathBuf> {
            let dir = self.0.join(folder);
            fs::create_dir_all(&dir)?;
            let path = dir.join("artwork.json");
            fs::write(&path, format!(r#"{{"name":"{title}","turns":1,"document":{{"width":12,"height":24}}}}"#))?;
            Ok(path)
        }
        fn ready(&self) -> io::Result<Finder> {
            let mut finder = Finder::new(self.0.clone(), "")?;
            captured(&mut finder)?;
            finish(&mut finder)?;
            assert_eq!(finder.phase, Phase::Ready);
            Ok(finder)
        }
    }
    impl Drop for Gallery {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    fn captured(f: &mut Finder) -> io::Result<()> {
        let start = Instant::now();
        while !f.poll() {
            if start.elapsed() > Duration::from_secs(5) {
                return Err(io::Error::other("capture timed out"));
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        Ok(())
    }
    fn job(f: &mut Finder) -> io::Result<Job> {
        f.take_job().ok_or_else(|| io::Error::other("missing pending job"))
    }
    fn finish(f: &mut Finder) -> io::Result<()> {
        let reply = job(f)?.run();
        assert!(f.accept(reply));
        Ok(())
    }
    fn key(f: &Finder, n: usize) -> io::Result<RowKey> {
        f.hits().nth(n).map(|r| r.key).ok_or_else(|| io::Error::other("missing row"))
    }
    fn choose(f: &mut Finder, n: usize) -> io::Result<Choice> {
        assert!(f.choose(&key(f, n)?));
        f.choice.clone().ok_or_else(|| io::Error::other("missing selection"))
    }
    fn replace_equal(path: &Path) -> io::Result<()> {
        let bytes = fs::read(path)?;
        let time = fs::metadata(path)?.modified()?;
        fs::rename(path, path.with_extension("held"))?;
        fs::write(path, &bytes)?;
        fs::File::options().write(true).open(path)?.set_modified(time)?;
        assert_eq!(fs::read(path)?, bytes);
        assert_eq!(fs::metadata(path)?.modified()?, time);
        Ok(())
    }

    #[test]
    fn committed_search_uses_core_nfc_stack_order_and_both_size_axes() -> io::Result<()> {
        let g = Gallery::new()?;
        let path = g.art("set/b", "ÉTUDE")?;
        g.art("set/a", "Étude")?;
        fs::write(g.0.join("set/stack.json"), br#"{"name":"Paper Studies"}"#)?;
        fs::write(g.0.join("set/order.txt"), "b\na\n")?;
        let mut f = Finder::new(g.0.clone(), "old")?;
        assert!(f.edit("e\u{301}tude paper"));
        assert!(f.set_sort(FinderSort::Title));
        assert!(f.filter(Filters::parse("12", "24", Some(("6", "3", "100")))));
        captured(&mut f)?;
        finish(&mut f)?;
        assert_eq!(f.hits().map(|h| h.row.title.as_str()).collect::<Vec<_>>(), ["ÉTUDE", "Étude"]);
        assert!(f.hits().all(|hit| hit.row.saved_dimensions() == (24, 12) && hit.saved_words.is_none()));
        assert_eq!(f.status(), "1–2 of 2");
        let before = fs::read(&path)?;
        let chosen = choose(&mut f, 0)?;
        assert!(f.hits().next().is_some_and(|h| h.selected));
        assert!(f.inspect(&chosen, Check::Manifest));
        finish(&mut f)?;
        assert_eq!(f.detail, Detail::ManifestVerified);
        assert!(!f.detail.label().is_empty());
        assert!(f.filter(Filters::parse("24", "12", None)));
        finish(&mut f)?;
        assert!(f.matches.is_empty());
        assert!(f.filter(Filters::parse("", "", Some(("6.10", "3", "100")))));
        finish(&mut f)?;
        assert!(f.matches.is_empty());
        assert_eq!(fs::read(path)?, before);
        assert!(!g.0.join("order.txt").exists());
        Ok(())
    }

    #[test]
    fn exact_filters_reject_partial_input_overflow_and_previous_hits() -> io::Result<()> {
        let print =
            Filters::parse("+12", "24", Some((".5", "+2.00", "254"))).map_err(|_| io::Error::other("valid print"))?;
        assert_eq!(print.stored_pixels(), Some((12, 24)));
        assert_eq!(print.minimum_print_pixels(), Some((5, 20)));
        for bad in ["", "0", "-1", "123.", "3.141", "42949673", "1e3"] {
            assert_eq!(Filters::parse("", "", Some((bad, "1", "300"))), Err(InvalidFilter::PrintSize));
        }
        assert_eq!(Filters::parse(&" ".repeat(129), "", None), Err(InvalidFilter::StoredPixels));
        let g = Gallery::new()?;
        g.art("a", "Alpha")?;
        let mut f = g.ready()?;
        let row = key(&f, 0)?;
        assert!(f.filter(Filters::parse("12", "", None)));
        assert_eq!(f.phase, Phase::Invalid(InvalidFilter::StoredPixels));
        assert!(!f.choose(&row) && f.take_job().is_none());
        assert!(f.filter(Ok(Filters::default())));
        assert!(f.edit(&"é".repeat(513)));
        assert_eq!(f.phase, Phase::Failed(FinderError::QueryTooLong));
        assert!(f.take_job().is_none());
        let words = (0..33).map(|n| n.to_string()).collect::<Vec<_>>().join(" ");
        assert!(f.edit(&words));
        finish(&mut f)?;
        assert_eq!(f.phase, Phase::Failed(FinderError::QueryTooLong));
        assert!(f.edit("alp"));
        finish(&mut f)?;
        assert_eq!(f.matches.len(), 1);
        Ok(())
    }

    #[test]
    fn same_bytes_replaced_at_saved_time_and_foreign_selection_are_refused() -> io::Result<()> {
        let g = Gallery::new()?;
        let marker = g.art("a", "Alpha")?;
        let mut f = g.ready()?;
        let mut other = g.ready()?;
        let foreign = choose(&mut other, 0)?;
        let local = choose(&mut f, 0)?;
        assert!(!f.choose(&key(&other, 0)?));
        assert!(!f.inspect(&foreign, Check::Manifest));
        let index = f.index.as_ref().ok_or_else(|| io::Error::other("index"))?;
        assert!(matches!(index.validate(&foreign.selection), Err(FinderError::ForeignSelection)));
        assert!(matches!(
            index.begin_raster_preparation(&foreign.selection),
            Err(FinderPrepareError::Selection(FinderError::ForeignSelection))
        ));
        replace_equal(&marker)?;
        assert!(f.inspect(&local, Check::Manifest));
        finish(&mut f)?;
        assert_eq!(f.detail, Detail::VerificationFailed(FinderError::StaleSelection));
        assert!(f.inspect(&local, Check::PublicPreview));
        finish(&mut f)?;
        assert_eq!(f.detail, Detail::PreviewFailed(FinderPrepareError::Selection(FinderError::StaleSelection)));
        assert!(f.pixels.is_none());
        Ok(())
    }

    #[test]
    fn old_work_loses_ownership_even_after_matching_text_or_reselection() -> io::Result<()> {
        let g = Gallery::new()?;
        g.art("a", "Alpha")?;
        g.art("b", "Beta")?;
        let mut f = g.ready()?;
        assert!(!f.edit("") && !f.set_sort(FinderSort::GalleryOrder) && !f.filter(Ok(Filters::default())));
        assert!(!f.cancel() && f.take_job().is_none());
        let original = f.hits().next().map(|r| r.source_key);
        let old = choose(&mut f, 0)?;
        assert!(!f.choose(&key(&f, 0)?));
        assert!(f.inspect(&old, Check::Manifest));
        assert!(!f.inspect(&old, Check::Manifest));
        let verified = job(&mut f)?.run();
        choose(&mut f, 1)?;
        let current = choose(&mut f, 0)?;
        assert!(!f.accept(verified));
        assert!(!f.inspect(&old, Check::Manifest));
        assert!(f.inspect(&current, Check::PublicPreview));
        let abandoned = job(&mut f)?;
        assert!(f.cancel());
        assert_eq!(f.detail, Detail::Cancelled);
        assert!(!f.accept(abandoned.run()));
        assert!(f.edit("alpha"));
        let early = job(&mut f)?.run();
        for n in 0..100 {
            assert!(f.edit(&n.to_string()));
        }
        assert!(f.edit("alpha"));
        assert!(!f.accept(early));
        finish(&mut f)?;
        assert_eq!(f.matches.len(), 1);
        let expiring = choose(&mut f, 0)?;
        let generation = f.index.clone().ok_or_else(|| io::Error::other("index"))?;
        f.refresh();
        assert!(!generation.is_current());
        assert!(matches!(generation.validate(&expiring.selection), Err(FinderError::StaleSelection)));
        assert!(f.cancel() && !f.poll());
        assert_eq!(f.phase, Phase::Cancelled);
        f.refresh();
        captured(&mut f)?;
        finish(&mut f)?;
        assert!(!f.inspect(&expiring, Check::Manifest));
        assert_ne!(f.hits().next().map(|r| r.source_key.0), original.map(|v| v.0));
        f.close();
        assert!(f.choice.is_none() && f.matches.is_empty() && f.index.is_none());
        Ok(())
    }

    #[test]
    fn bounded_pages_saved_aliases_and_partial_coverage_are_explicit() -> io::Result<()> {
        let g = Gallery::new()?;
        for n in 0..=PAGE {
            g.art(&n.to_string(), "Ink")?;
        }
        let raw = "Provenance9837";
        let marker = g.art("alias", raw)?;
        fs::write(
            &marker,
            format!(r#"{{"name":"{raw}","generated_untitled_name":"{raw}","document":{{"width":2,"height":1}}}}"#),
        )?;
        symlink(g.0.join("0"), g.0.join("linked"))?;
        let mut f = g.ready()?;
        assert!(f.coverage().is_some_and(|c| c.incomplete()));
        assert_eq!(f.hits().count(), PAGE);
        let page = f.page.clone();
        let row = key(&f, 0)?;
        assert!(!f.turn(&page, false));
        assert!(f.turn(&page, true));
        assert!(!f.turn(&page, false) && !f.choose(&row));
        assert_eq!(f.hits().count(), 2);
        assert!(f.edit("PROVENANCE9837"));
        finish(&mut f)?;
        let hit = f.hits().next().ok_or_else(|| io::Error::other("alias"))?;
        assert_ne!(hit.row.title, raw);
        assert_eq!(hit.saved_words.map(|w| w.iter().collect::<Vec<_>>()), Some(vec!["provenance9837"]));
        assert!(g.0.join("linked").is_symlink());
        Ok(())
    }

    #[test]
    fn command_navigation_and_round_trip_editor_commits_revoke_prior_checks() -> io::Result<()> {
        let g = Gallery::new()?;
        for n in 0..PAGE + 2 {
            g.art(&n.to_string(), "Ink")?;
        }
        let mut f = g.ready()?;
        assert!(!f.command(FinderCommand::Verify));
        assert!(f.command(FinderCommand::Up));
        assert_eq!(f.first, PAGE);
        assert!(f.command(FinderCommand::PageUp));
        assert_eq!(f.first, 0);
        assert!(f.command(FinderCommand::PageDown));
        assert!(f.command(FinderCommand::Verify));
        let answer = job(&mut f)?.run();
        assert!(f.commit(2, ""));
        assert!(!f.commit(1, "stale") && !f.commit(2, ""));
        assert!(!f.accept(answer));
        assert!(f.choice.is_none());
        finish(&mut f)?;
        assert!(f.command(FinderCommand::Down));
        assert!(f.command(FinderCommand::Preview));
        assert!(f.command(FinderCommand::Cancel));
        assert_eq!(f.detail, Detail::Cancelled);
        Ok(())
    }

    #[test]
    fn verified_header_is_not_an_editable_or_previewable_project() -> io::Result<()> {
        let g = Gallery::new()?;
        let path = g.art("a", "Ink")?;
        let mut f = g.ready()?;
        let selected = choose(&mut f, 0)?;
        assert!(f.inspect(&selected, Check::Manifest));
        finish(&mut f)?;
        assert_eq!(f.detail, Detail::ManifestVerified);
        assert!(f.inspect(&selected, Check::PublicPreview));
        finish(&mut f)?;
        assert_eq!(f.detail, Detail::PreviewFailed(FinderPrepareError::InvalidManifest));
        assert!(f.pixels.is_none());
        assert_eq!(fs::read_dir(path.parent().ok_or_else(|| io::Error::other("path"))?)?.count(), 1);
        let mut missing = Finder::new(g.0.join("missing"), "")?;
        captured(&mut missing)?;
        assert_eq!(missing.phase, Phase::Failed(FinderError::RootUnavailable));
        assert!(missing.edit("text"));
        assert_eq!(missing.phase, Phase::Failed(FinderError::RootUnavailable));
        assert!(!g.0.join("missing").exists());
        Ok(())
    }
}
