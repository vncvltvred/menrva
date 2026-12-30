//! Linux-only read-only search of the configured Gallery. Neither a row nor
//! a verified manifest can be converted to an ordinary open/save path here.
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use egui::{Context, Id, Key, Modifiers, Ui};
use menrva_core::{
    FinderError, FinderIndex, FinderPrepareError, FinderPrintSize, FinderPublicPreview, FinderQueryResult,
    FinderSavedNameMatches, FinderSelection, FinderSort, FinderWorker, tr, trf,
};
use unicode_segmentation::UnicodeSegmentation;

const ROW_HEIGHT: f32 = 44.0;
const DETAIL_TOP: f32 = 24.0;
const DETAIL_SIZE: f32 = 13.0;
/// No more than this many suffix graphemes enter the native layout search.
/// Longer names remain available whole in the row's accessible name and tip.
const MAX_PARENT_TAIL_GRAPHEMES: usize = 128;
/// Retain complete ordinary dimension edits (including whitespace and
/// leading zeros), but never keep an unbounded pasted/IME/accessibility value.
const MAX_DIMENSION_BYTES: usize = 128;
const SORT_SALT: &str = "gallery finder sort"; // i18n: literal

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Owner {
    generation: u64,
    revision: u64,
    ticket: u64,
}

type SearchFilters = (Option<(u32, u32)>, Option<FinderPrintSize>);

#[cfg(test)]
type SearchCheckpoint = Mutex<Option<Arc<dyn Fn(Owner) + Send + Sync>>>;

enum Request {
    Query(String, Option<(u32, u32)>, Option<FinderPrintSize>, FinderSort),
    Verify(FinderSelection),
    Preview(FinderSelection),
}

enum Answer {
    Rows(Result<FinderQueryResult, FinderError>),
    Verified(Result<(), FinderError>),
    Preview(Result<FinderPublicPreview, FinderPrepareError>),
}

struct Job {
    owner: Owner,
    index: Arc<FinderIndex>,
    request: Request,
}

#[derive(Default)]
struct Slots {
    stopped: bool,
    current: Option<Owner>,
    pending: Option<Job>,
    completed: Option<(Owner, Answer)>,
}

#[derive(Default)]
struct Shared {
    slots: Mutex<Slots>,
    ready: Condvar,
    #[cfg(test)]
    query_checkpoint: SearchCheckpoint,
    #[cfg(test)]
    preview_checkpoint: SearchCheckpoint,
}

/// One running job, one replaceable pending job and one completion. Index
/// capture uses its own bounded FinderWorker. No work waits on the UI thread.
struct SearchWorker(Arc<Shared>);

impl SearchWorker {
    fn new() -> std::io::Result<Self> {
        let shared = Arc::new(Shared::default());
        let runner = shared.clone();
        std::thread::Builder::new().name("gallery-search".into()).spawn(move || {
            loop {
                let job = {
                    let mut slots = runner.slots.lock().unwrap_or_else(|p| p.into_inner());
                    while !slots.stopped && slots.pending.is_none() {
                        slots = runner.ready.wait(slots).unwrap_or_else(|p| p.into_inner());
                    }
                    if slots.stopped {
                        break;
                    }
                    let Some(job) = slots.pending.take() else { continue };
                    job
                };
                let answer = match job.request {
                    Request::Query(text, size, minimum_print, sort) => {
                        let cancelled = || {
                            #[cfg(test)]
                            {
                                let checkpoint =
                                    runner.query_checkpoint.lock().unwrap_or_else(|p| p.into_inner()).clone();
                                if let Some(checkpoint) = checkpoint {
                                    checkpoint(job.owner);
                                }
                            }
                            let slots = runner.slots.lock().unwrap_or_else(|p| p.into_inner());
                            slots.stopped || slots.current != Some(job.owner)
                        };
                        Answer::Rows(job.index.query_filtered_with_saved_names_cancellable(
                            &text,
                            size,
                            minimum_print,
                            sort,
                            cancelled,
                        ))
                    }
                    Request::Verify(selection) => Answer::Verified(job.index.validate(&selection).map(|_| ())),
                    Request::Preview(selection) => {
                        let cancelled = || {
                            #[cfg(test)]
                            {
                                let checkpoint =
                                    runner.preview_checkpoint.lock().unwrap_or_else(|p| p.into_inner()).clone();
                                if let Some(checkpoint) = checkpoint {
                                    checkpoint(job.owner);
                                }
                            }
                            !job.index.is_current() || {
                                let slots = runner.slots.lock().unwrap_or_else(|p| p.into_inner());
                                slots.stopped || slots.current != Some(job.owner)
                            }
                        };
                        let result = if cancelled() {
                            Err(FinderPrepareError::Cancelled)
                        } else {
                            job.index
                                .begin_raster_preparation(&selection)
                                .and_then(|preparation| preparation.finish_public_preview(cancelled))
                        };
                        Answer::Preview(result)
                    }
                };
                let mut slots = runner.slots.lock().unwrap_or_else(|p| p.into_inner());
                if !slots.stopped && slots.current == Some(job.owner) && job.index.is_current() {
                    slots.completed = Some((job.owner, answer));
                }
            }
        })?;
        Ok(Self(shared))
    }

    fn request(&self, job: Job) {
        let mut slots = self.0.slots.lock().unwrap_or_else(|p| p.into_inner());
        slots.current = Some(job.owner);
        slots.pending = Some(job);
        slots.completed = None;
        self.0.ready.notify_one();
    }

    fn cancel(&self) {
        let mut slots = self.0.slots.lock().unwrap_or_else(|p| p.into_inner());
        slots.current = None;
        slots.pending = None;
        slots.completed = None;
    }

    fn poll(&self) -> Option<(Owner, Answer)> {
        self.0.slots.lock().unwrap_or_else(|p| p.into_inner()).completed.take()
    }
}

impl Drop for SearchWorker {
    fn drop(&mut self) {
        let mut slots = self.0.slots.lock().unwrap_or_else(|p| p.into_inner());
        slots.stopped = true;
        slots.current = None;
        slots.pending = None;
        slots.completed = None;
        self.0.ready.notify_one();
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Status {
    Indexing,
    Searching,
    Ready,
    InvalidDimensions,
    InvalidPrintSize,
    Failed(FinderError),
    Unavailable,
}

/// Capture ownership is independent of the currently visible query message.
/// An invalid dimension can never turn a terminal filesystem reply back into
/// an in-flight capture (nor keep its repaint timer alive).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Capture {
    Unavailable,
    Pending,
    Ready,
    Failed(FinderError),
}

/// The last actually laid-out row viewport, excluding scroll bars. Its
/// virtualized row range also contains an overscan row, so that range's
/// length is not the number of complete rows in a visible page.
#[derive(Clone, Copy)]
struct RowsViewport {
    height: f32,
    gap: f32,
}

impl RowsViewport {
    fn page_rows(self) -> usize {
        (((self.height + self.gap) / (ROW_HEIGHT + self.gap)).floor() as usize).max(1)
    }
}

#[derive(Clone, Copy)]
enum KeyboardMove {
    Up,
    Down,
    PageUp,
    PageDown,
}

pub(super) struct FinderSearch {
    open: bool,
    capture: Capture,
    indexer: Option<FinderWorker>,
    worker: Option<SearchWorker>,
    root: PathBuf,
    refresh: u64,
    generation: Option<u64>,
    revision: u64,
    ticket: u64,
    pending: Option<Owner>,
    index: Option<Arc<FinderIndex>>,
    query: String,
    query_composition: Option<QueryImeSnapshot>,
    width: String,
    height: String,
    dimension_refused: [bool; 2],
    print_enabled: bool,
    print_fields: [String; 3],
    print_refused: [bool; 3],
    sort: FinderSort,
    rows: Vec<usize>,
    saved_name_matches: Option<FinderSavedNameMatches>,
    selected: Option<usize>,
    verification: Option<Result<(), FinderError>>,
    preview_in_flight: bool,
    preview_pixels: Option<FinderPublicPreview>,
    preview_texture: Option<egui::TextureHandle>,
    preview_error: Option<FinderPrepareError>,
    status: Status,
    focus: bool,
    scroll: Option<f32>,
    visible_rows: std::ops::Range<usize>,
    rows_viewport: Option<RowsViewport>,
    #[cfg(test)]
    drawn_rows: usize,
    #[cfg(test)]
    sort_control: Option<Id>,
    #[cfg(test)]
    print_control: Option<Id>,
    #[cfg(test)]
    preview_cancel_control: Option<Id>,
    #[cfg(test)]
    refresh_control: Option<Id>,
}

impl Default for FinderSearch {
    fn default() -> Self {
        Self {
            open: false,
            capture: Capture::Unavailable,
            indexer: None,
            worker: None,
            root: PathBuf::new(),
            refresh: 0,
            generation: None,
            revision: 0,
            ticket: 0,
            pending: None,
            index: None,
            query: String::new(),
            query_composition: None,
            width: String::new(),
            height: String::new(),
            dimension_refused: [false; 2],
            print_enabled: false,
            print_fields: [String::new(), String::new(), String::new()],
            print_refused: [false; 3],
            sort: FinderSort::GalleryOrder,
            rows: Vec::new(),
            saved_name_matches: None,
            selected: None,
            verification: None,
            preview_in_flight: false,
            preview_pixels: None,
            preview_texture: None,
            preview_error: None,
            status: Status::Unavailable,
            focus: false,
            scroll: None,
            visible_rows: 0..0,
            rows_viewport: None,
            #[cfg(test)]
            drawn_rows: 0,
            #[cfg(test)]
            sort_control: None,
            #[cfg(test)]
            print_control: None,
            #[cfg(test)]
            preview_cancel_control: None,
            #[cfg(test)]
            refresh_control: None,
        }
    }
}

/// Full details retain the existing font/layout. Only a parent that doesn't
/// fit gets a leading ellipsis and a fitting logical suffix, instead of an
/// identical long prefix on every same-named artwork. The full metadata is
/// still used for accessibility and the row tip, never this visible caption.
fn row_detail_layout(
    ui: &Ui,
    detail: &str,
    dimensions: &str,
    parent: Option<&str>,
    ink: egui::Color32,
    width: f32,
) -> (crate::look::TextLayout, bool) {
    use crate::look::{TextLayout, Weight};
    let layout = |caption: &str, width| super::one_line(ui, caption, DETAIL_SIZE, Weight::Regular, ink, width);
    let fits = |words: &TextLayout| {
        words.size().x <= width
            && words.size().y <= ROW_HEIGHT - DETAIL_TOP
            && match words {
                TextLayout::Galley(galley) => !galley.elided,
                TextLayout::Shaped { .. } => true,
            }
    };
    let native_fits = |caption: &str| {
        let job = super::one_line_job(caption, DETAIL_SIZE, Weight::Regular, ink, f32::INFINITY);
        crate::look::native_text_fits(ui.painter(), &job, width, ROW_HEIGHT - DETAIL_TOP)
    };
    let full_job = super::one_line_job(detail, DETAIL_SIZE, Weight::Regular, ink, width);
    let full_width =
        crate::look::native_text_width_limit(ui.painter(), &full_job).map_or(width, |limit| width.min(limit));
    let full = layout(detail, full_width);
    let Some(parent) = parent else { return (full, false) };
    // Native natural-fit probes shape but never rasterize or allocate a texture.
    // If native shaping refuses the size, an egui fallback is not fit evidence.
    let whole_fits = !parent.contains(['\r', '\n'])
        && match native_fits(detail) {
            Some(native) => native && matches!(&full, TextLayout::Shaped { .. }) && fits(&full),
            None => fits(&full),
        };
    if whole_fits {
        return (full, false);
    }
    // A multiline name also has a useful final part. Whitespace here is
    // presentation only: the authored value, search keys and receipt stay
    // byte-for-byte intact.
    let tail = if parent.contains(['\r', '\n']) {
        std::borrow::Cow::Owned(parent.replace(['\r', '\n'], " "))
    } else {
        std::borrow::Cow::Borrowed(parent)
    };
    let mut starts = [0; MAX_PARENT_TAIL_GRAPHEMES];
    let mut count = 0;
    for (slot, (index, _)) in starts.iter_mut().zip(tail.grapheme_indices(true).rev()) {
        if index == 0 {
            break;
        }
        *slot = index;
        count += 1;
    }
    let candidate = |keep: usize| {
        let start = *starts.get(keep.checked_sub(1)?)?;
        let caption = format!("{dimensions}   ·   …{}", tail.get(start..)?);
        let native = native_fits(&caption);
        if native == Some(false) {
            return None;
        }
        let words = layout(&caption, f32::INFINITY);
        if native == Some(true) && !matches!(&words, TextLayout::Shaped { .. }) {
            return None;
        }
        fits(&words).then_some(words)
    };
    if count == 0 {
        return (full, true);
    }
    let Some(mut selected) = candidate(1) else { return (full, true) };
    // Test an actual fitting suffix, then try larger ones at bounded cost.
    // Typography need not be strictly monotone under added graphemes;
    // only a native layout that independently fits can become selected.
    let (mut kept, mut limit) = (1, count + 1);
    while kept + 1 < limit {
        let next = kept + (limit - kept) / 2;
        if let Some(words) = candidate(next) {
            kept = next;
            selected = words;
        } else {
            limit = next;
        }
    }
    (selected, true)
}

fn row_id(generation: Option<u64>, revision: u64, row: usize) -> Id {
    Id::unique(("gallery finder row", generation, revision, row)) // i18n: literal
}

fn query_id() -> Id {
    Id::unique("gallery finder query") // i18n: literal
}

#[derive(Clone)]
struct QueryImeSnapshot {
    text: String,
    selection: egui::text::CCursorRange,
}

#[derive(Clone, Copy)]
enum ImeStart {
    Previous,
    Insert(usize),
}

#[derive(Clone, Copy)]
enum ImeEnd {
    Stable,
    Composing(ImeStart),
    Cancelled(ImeStart),
}

impl ImeEnd {
    fn start(self) -> Option<ImeStart> {
        match self {
            Self::Stable => None,
            Self::Composing(start) | Self::Cancelled(start) => Some(start),
        }
    }
}

/// egui 0.37's native TextEdit mutates its String before a preedit is
/// committed. Follow its ordered single-line insertions, including a commit
/// and a new composition in one input pass. Capture the exact text/selection
/// before the first preedit insertion of the composition that survives.
struct QueryImePlan {
    end: ImeEnd,
    insertions: usize,
}

impl QueryImePlan {
    #[allow(deprecated)] // egui-winit 0.37 doesn't forward Enabled/Disabled; treat an actual Disabled as cancellation.
    fn of(input: &egui::InputState, composing: bool) -> Self {
        use egui::{Event, ImeEvent, accesskit};
        let mut end = if composing { ImeEnd::Composing(ImeStart::Previous) } else { ImeEnd::Stable };
        // TextEdit processes the last whole-value accessibility request
        // before its focused ordered keyboard/IME loop.
        let mut insertions = usize::from(
            input
                .accesskit_action_requests(query_id(), accesskit::Action::SetValue)
                .any(|request| matches!(&request.data, Some(accesskit::ActionData::Value(_)))),
        );
        if insertions != 0 {
            end = ImeEnd::Stable;
        }
        for event in &input.events {
            match event {
                Event::Ime(ImeEvent::Preedit { text, .. }) if !text.is_empty() && text != "\n" && text != "\r" => {
                    let start = end.start().unwrap_or(ImeStart::Insert(insertions));
                    end = ImeEnd::Composing(start);
                    insertions += 1;
                }
                Event::Ime(ImeEvent::Commit(text)) if !text.is_empty() && text != "\n" && text != "\r" => {
                    end = ImeEnd::Stable;
                    insertions += 1;
                }
                Event::Ime(ImeEvent::Preedit { text, .. }) | Event::Ime(ImeEvent::Commit(text)) if text.is_empty() => {
                    if let ImeEnd::Composing(start) = end {
                        end = ImeEnd::Cancelled(start);
                    }
                }
                Event::Ime(ImeEvent::Disabled) => {
                    if let ImeEnd::Composing(start) = end {
                        end = ImeEnd::Cancelled(start);
                    }
                }
                Event::Text(text) if !text.is_empty() && text != "\n" && text != "\r" => {
                    end = ImeEnd::Stable;
                    insertions += 1;
                }
                Event::Paste(text) if !text.is_empty() => {
                    end = ImeEnd::Stable;
                    insertions += 1;
                }
                Event::AccessKitActionRequest(request)
                    if request.action == accesskit::Action::ReplaceSelectedText
                        && request.target_node == query_id().accesskit_id()
                        && request.target_tree == accesskit::TreeId::ROOT
                        && matches!(&request.data, Some(accesskit::ActionData::Value(_))) =>
                {
                    end = ImeEnd::Stable;
                    insertions += 1;
                }
                _ => {}
            }
        }
        Self { end, insertions }
    }

    fn target(&self) -> Option<usize> {
        match self.end.start() {
            Some(ImeStart::Insert(at)) => Some(at),
            _ => None,
        }
    }
}

fn query_owns_ime(ctx: &Context) -> bool {
    ctx.input(|input| input.focused) && ctx.memory(|memory| memory.owns_ime_events(query_id()))
}

fn new_query_ime_input(ctx: &Context) -> bool {
    query_owns_ime(ctx)
        && ctx.input(|input| {
            input.events.iter().any(|event| match event {
                egui::Event::Ime(egui::ImeEvent::Preedit { text, .. } | egui::ImeEvent::Commit(text)) => {
                    !text.is_empty() && text != "\n" && text != "\r"
                }
                _ => false,
            })
        })
}

/// Observe the native TextEdit's real replacement at the planned insertion,
/// rather than guessing a composition range from displayed candidate bytes.
/// The underlying String, char limit and edit operations remain native.
struct QueryImeBuffer {
    text: String,
    target: Option<usize>,
    insertions: usize,
    snapshot: Option<QueryImeSnapshot>,
}

impl egui::TextBuffer for QueryImeBuffer {
    fn is_mutable(&self) -> bool {
        true
    }

    fn as_str(&self) -> &str {
        &self.text
    }

    fn insert_text(&mut self, text: &str, at: egui::text::CharIndex) -> usize {
        egui::TextBuffer::insert_text(&mut self.text, text, at)
    }

    fn delete_char_range(&mut self, range: std::ops::Range<egui::text::CharIndex>) {
        egui::TextBuffer::delete_char_range(&mut self.text, range);
    }

    fn delete_selected(&mut self, range: &egui::text::CCursorRange) -> egui::text::CCursor {
        // Native preedit always deletes its actual replacement selection
        // before insert_text_at. The latest such deletion at this ordinal
        // is the real start even after an earlier paste/commit in the pass.
        if self.target == Some(self.insertions) {
            self.snapshot = Some(QueryImeSnapshot { text: self.text.clone(), selection: *range });
        }
        egui::TextBuffer::delete_selected(&mut self.text, range)
    }

    fn insert_text_at(&mut self, cursor: &mut egui::text::CCursor, text: &str, char_limit: usize) {
        self.insertions += 1;
        egui::TextBuffer::insert_text_at(&mut self.text, cursor, text, char_limit);
    }

    fn replace_with(&mut self, text: &str) {
        egui::TextBuffer::replace_with(&mut self.text, text);
    }

    fn type_id(&self) -> std::any::TypeId {
        std::any::TypeId::of::<Self>()
    }
}

fn query_editor(text: &mut dyn egui::TextBuffer, width: f32) -> egui::TextEdit<'_> {
    egui::TextEdit::singleline(text)
        .id(query_id())
        // Enter belongs to Finder's verify/no-op, never to a single-line
        // form submission or an in-flight IME candidate.
        .return_key(None)
        .hint_text(tr("Search"))
        .char_limit(1024)
        .desired_width(width.max(80.0))
}

/// egui 0.37 ComboBox::show_ui_dyn uses the actual containing UI and
/// IdSalt::new(salt), then maps that widget ID to widget_id.with("popup").
/// Never close a popup simply because some unrelated popup is open.
fn sort_control_id(ui: &Ui) -> Id {
    ui.make_persistent_id(egui::IdSalt::new(SORT_SALT))
}

/// Dismiss one owner per actual Escape press. egui reconstructs its
/// repeat flag from held keys; consume matching repeats too so they cannot
/// fall through to either its popup or another handler in the same frame.
fn consume_finder_escape(ctx: &Context) -> bool {
    ctx.input_mut(|input| {
        let first = input.events.iter().any(|event| {
            matches!(event,
            egui::Event::Key { key: Key::Escape, pressed: true, repeat: false, modifiers, .. }
                if modifiers.matches_logically(Modifiers::NONE))
        });
        let _ = input.consume_key(Modifiers::NONE, Key::Escape);
        first
    })
}

fn sort_label(sort: FinderSort) -> &'static str {
    match sort {
        FinderSort::GalleryOrder => tr("Gallery order"),
        FinderSort::MostRecent => tr("Recent"),
        FinderSort::Title => tr("Name"),
    }
}

fn dimensions(width: &str, height: &str) -> Result<Option<(u32, u32)>, ()> {
    if width.len() > MAX_DIMENSION_BYTES || height.len() > MAX_DIMENSION_BYTES {
        return Err(());
    }
    let (width, height) = (width.trim(), height.trim());
    if width.is_empty() && height.is_empty() {
        return Ok(None);
    }
    // Preserve the native u32 parser's entire existing positive grammar,
    // including one optional leading plus sign. Never parse a prefix.
    let positive = |text: &str| text.parse::<u32>().ok().filter(|&n| n != 0).ok_or(());
    Ok(Some((positive(width)?, positive(height)?)))
}

fn dimension_id(width: bool) -> Id {
    Id::unique(("gallery finder dimension", width)) // i18n: literal
}

fn print_id(field: usize) -> Id {
    Id::unique(("gallery finder print size", field)) // i18n: literal
}

/// Positive decimal millimetres, with at most hundredths and no float
/// rounding. Accept an optional plus, leading zeros, ".5", and whitespace.
fn print_hundredths(text: &str) -> Option<u32> {
    if text.len() > MAX_DIMENSION_BYTES {
        return None;
    }
    let text = text.trim();
    let text = text.strip_prefix('+').unwrap_or(text);
    let (whole, fraction) = text.split_once('.').map_or((text, None), |(a, b)| (a, Some(b)));
    if whole.is_empty() && fraction.is_none() || !whole.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let whole: u32 = if whole.is_empty() { 0 } else { whole.parse().ok()? };
    let fraction = match fraction {
        None => 0,
        Some(s) if (1..=2).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit()) => {
            let value: u32 = s.parse().ok()?;
            if s.len() == 1 { 10 * value } else { value }
        }
        _ => return None,
    };
    whole.checked_mul(100)?.checked_add(fraction).filter(|&n| n != 0)
}

/// TextEdit's char_limit silently inserts a prefix of an oversized paste.
/// Instead, move the field's unchanged String through this bounded buffer;
/// reject the entire edit pass on overflow, restoring before any selection
/// was deleted. Save the old text only when there is an actual mutation.
struct DimensionBuffer {
    text: String,
    before: Option<String>,
    refused: bool,
}

impl DimensionBuffer {
    fn remember(&mut self) {
        if self.before.is_none() {
            self.before = Some(self.text.clone());
        }
    }
}

impl egui::TextBuffer for DimensionBuffer {
    fn is_mutable(&self) -> bool {
        true
    }

    fn as_str(&self) -> &str {
        &self.text
    }

    fn insert_text(&mut self, text: &str, at: egui::text::CharIndex) -> usize {
        if self.refused {
            return 0;
        }
        if self.text.len().checked_add(text.len()).is_none_or(|n| n > MAX_DIMENSION_BYTES) {
            self.refused = true;
            if let Some(before) = self.before.take() {
                self.text = before;
            }
            return 0;
        }
        if text.is_empty() {
            return 0;
        }
        self.remember();
        egui::TextBuffer::insert_text(&mut self.text, text, at)
    }

    fn delete_char_range(&mut self, range: std::ops::Range<egui::text::CharIndex>) {
        if !self.refused && range.start != range.end {
            self.remember();
            egui::TextBuffer::delete_char_range(&mut self.text, range);
        }
    }

    fn type_id(&self) -> std::any::TypeId {
        std::any::TypeId::of::<Self>()
    }
}

fn dimension_edit(ui: &mut Ui, id: Id, text: &mut String, refused: &mut bool) -> bool {
    let was_refused = *refused;
    let mut draft = DimensionBuffer { text: std::mem::take(text), before: None, refused: false };
    // The custom buffer must receive the complete insertion, not the
    // widget's char_limit-truncated prefix. Native single-line paste
    // normalization is unchanged.
    let response = ui.add(egui::TextEdit::singleline(&mut draft).id(id).desired_width(64.0));
    *text = draft.text;
    if draft.refused {
        *refused = true;
        // A rejected replacement may have moved the widget's selection
        // before rollback; restore a valid cursor on the original text.
        if let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), id) {
            state.cursor.set_char_range(Some(egui::text::CCursorRange::one(egui::text::CCursor::new(
                egui::text::CharIndex(text.chars().count()),
            ))));
            state.store(ui.ctx(), id);
        }
    } else if response.changed() {
        *refused = false;
    }
    response.changed() || was_refused != *refused
}

fn error_text(error: FinderError) -> &'static str {
    match error {
        FinderError::QueryTooLong => tr("Search is too long or has too many words."),
        FinderError::RootUnavailable => tr("Gallery location is unavailable."),
        FinderError::Cancelled | FinderError::ForeignSelection | FinderError::StaleSelection => {
            tr("The search result changed. Refresh and try again.")
        }
    }
}

fn preview_error_text(error: FinderPrepareError) -> &'static str {
    match error {
        FinderPrepareError::Selection(error) => error_text(error),
        FinderPrepareError::Stale => error_text(FinderError::StaleSelection),
        FinderPrepareError::Unsupported => tr(
            "Exact preview is unavailable for this artwork's saved dependencies, blending, layers, profile or background.",
        ),
        FinderPrepareError::Limit => tr("This artwork exceeds Finder's preview resource limit."),
        FinderPrepareError::InvalidManifest | FinderPrepareError::InvalidPixels | FinderPrepareError::Refused => {
            tr("Finder could not verify all preview inputs.")
        }
        FinderPrepareError::Cancelled => tr("Preview cancelled."),
    }
}

impl FinderSearch {
    pub(super) fn is_open(&self) -> bool {
        self.open
    }

    pub(super) fn open(&mut self, root: String, refresh: u64) {
        if self.open {
            self.focus = true;
            return;
        }
        self.open = true;
        self.focus = true;
        self.query.clear();
        self.query_composition = None;
        self.width.clear();
        self.height.clear();
        self.dimension_refused = [false; 2];
        self.print_enabled = false;
        self.print_fields = ["210".into(), "297".into(), "300".into()];
        self.print_refused = [false; 3];
        self.sort = FinderSort::GalleryOrder;
        self.reindex(root.into(), refresh);
    }

    pub(super) fn close(&mut self) {
        self.open = false;
        if let Some(snapshot) = self.query_composition.take() {
            self.query = snapshot.text;
        }
        if let Some(indexer) = &self.indexer {
            indexer.cancel();
        }
        self.clear_query();
        self.generation = None;
        self.index = None;
        self.capture = Capture::Unavailable;
        self.status = Status::Unavailable;
    }

    pub(super) fn hide(&mut self, ctx: &Context) {
        self.close();
        ctx.memory_mut(|memory| memory.surrender_focus(query_id()));
        ctx.request_repaint();
    }

    fn clear_preview(&mut self) {
        self.preview_in_flight = false;
        self.preview_pixels = None;
        self.preview_texture = None;
        self.preview_error = None;
    }

    fn cancel_preview(&mut self) {
        if self.preview_in_flight {
            if let Some(worker) = &self.worker {
                worker.cancel();
            }
            self.pending = None;
            self.clear_preview();
        }
    }

    fn clear_query(&mut self) {
        if let Some(worker) = &self.worker {
            worker.cancel();
        }
        self.pending = None;
        self.rows.clear();
        self.saved_name_matches = None;
        self.selected = None;
        self.verification = None;
        self.clear_preview();
        self.scroll = Some(0.0);
        self.visible_rows = 0..0;
        self.rows_viewport = None;
    }

    fn filter_dimensions(&self) -> Result<Option<(u32, u32)>, ()> {
        if self.dimension_refused.iter().any(|refused| *refused) {
            return Err(());
        }
        dimensions(&self.width, &self.height)
    }

    fn filter_print_size(&self) -> Result<Option<FinderPrintSize>, ()> {
        if !self.print_enabled {
            return Ok(None);
        }
        if self.print_refused.iter().any(|&refused| refused) {
            return Err(());
        }
        let [width, height, ppi] = &self.print_fields;
        if ppi.len() > MAX_DIMENSION_BYTES {
            return Err(());
        }
        let ppi = ppi.trim().parse::<u32>().map_err(|_| ())?;
        FinderPrintSize::from_hundredths_mm(
            print_hundredths(width).ok_or(())?,
            print_hundredths(height).ok_or(())?,
            ppi,
        )
        .map(Some)
        .ok_or(())
    }

    fn filters(&self) -> Result<SearchFilters, Status> {
        Ok((
            self.filter_dimensions().map_err(|_| Status::InvalidDimensions)?,
            self.filter_print_size().map_err(|_| Status::InvalidPrintSize)?,
        ))
    }

    fn reindex(&mut self, root: PathBuf, refresh: u64) {
        self.clear_query();
        self.index = None;
        self.generation = None;
        self.root = root;
        self.refresh = refresh;
        self.capture = Capture::Unavailable;
        self.status = Status::Unavailable;
        if self.indexer.is_none() {
            self.indexer = FinderWorker::new().ok();
        }
        if self.worker.is_none() {
            self.worker = SearchWorker::new().ok();
        }
        if let Some(indexer) = &self.indexer {
            indexer.cancel();
            if self.worker.is_some()
                && let Some(generation) = indexer.request(self.root.clone())
            {
                self.generation = Some(generation);
                self.capture = Capture::Pending;
                self.status = self.filters().map_or_else(|status| status, |_| Status::Indexing);
            }
        }
    }

    fn queue(&mut self, request: Request) -> bool {
        let (Some(worker), Some(index), Some(generation), Some(ticket)) =
            (&self.worker, &self.index, self.generation, self.ticket.checked_add(1))
        else {
            return false;
        };
        if self.capture != Capture::Ready || !index.is_current() {
            return false;
        }
        self.ticket = ticket;
        let owner = Owner { generation, revision: self.revision, ticket };
        self.preview_in_flight = matches!(&request, Request::Preview(_));
        worker.request(Job { owner, index: index.clone(), request });
        self.pending = Some(owner);
        true
    }

    fn query_changed(&mut self) {
        self.clear_query();
        let Some(revision) = self.revision.checked_add(1) else {
            self.close();
            return;
        };
        self.revision = revision;
        // A root/capture failure is terminal until an explicit reindex. A
        // query failure, by contrast, may be retried against the same index.
        match self.capture {
            Capture::Failed(error) => {
                self.status = Status::Failed(error);
                return;
            }
            Capture::Unavailable => {
                self.status = Status::Unavailable;
                return;
            }
            Capture::Pending | Capture::Ready => {}
        }
        let (size, minimum_print) = match self.filters() {
            Ok(filters) => filters,
            Err(status) => {
                self.status = status;
                return;
            }
        };
        if self.capture == Capture::Pending {
            // Capture completion submits these latest controls, not those
            // present when the filesystem request began.
            self.status = Status::Indexing;
            return;
        }
        // Width, sort, refresh and capture completion all use the same
        // committed owner, even while the editor shows an IME candidate.
        self.status = if self.queue(Request::Query(self.committed_query().to_owned(), size, minimum_print, self.sort)) {
            Status::Searching
        } else {
            Status::Unavailable
        };
    }

    fn poll(&mut self) {
        if let Some(completion) = self.indexer.as_ref().and_then(FinderWorker::poll) {
            self.accept_capture(completion.generation, completion.result);
        }
        if let Some((owner, answer)) = self.worker.as_ref().and_then(SearchWorker::poll) {
            self.accept(owner, answer);
        }
    }

    fn accept_capture(&mut self, generation: u64, result: Result<Arc<FinderIndex>, FinderError>) {
        if !self.open || self.capture != Capture::Pending || self.generation != Some(generation) {
            return;
        }
        match result {
            Ok(index) if index.is_current() => {
                self.capture = Capture::Ready;
                self.index = Some(index);
                self.query_changed();
            }
            Ok(_) => self.capture_failed(FinderError::StaleSelection),
            Err(error) => self.capture_failed(error),
        }
    }

    fn capture_failed(&mut self, error: FinderError) {
        self.capture = Capture::Failed(error);
        self.status = Status::Failed(error);
        self.index = None;
        self.clear_query();
    }

    fn waiting(&self) -> bool {
        self.open && (self.capture == Capture::Pending || self.pending.is_some())
    }

    fn accept(&mut self, owner: Owner, answer: Answer) {
        if !self.open
            || self.capture != Capture::Ready
            || self.pending != Some(owner)
            || self.generation != Some(owner.generation)
            || self.revision != owner.revision
            || self.index.as_ref().is_none_or(|index| !index.is_current())
        {
            return;
        }
        self.pending = None;
        self.preview_in_flight = false;
        match answer {
            Answer::Rows(Ok(result)) => {
                (self.rows, self.saved_name_matches) = result.into_parts();
                self.status = Status::Ready;
            }
            Answer::Rows(Err(error)) => self.status = Status::Failed(error),
            Answer::Verified(receipt) => self.verification = Some(receipt),
            Answer::Preview(Ok(pixels)) => self.preview_pixels = Some(pixels),
            Answer::Preview(Err(error)) => self.preview_error = Some(error),
        }
    }

    fn choose(&mut self, at: usize, reveal: bool) {
        if self.status != Status::Ready || at >= self.rows.len() {
            return;
        }
        if self.selected != Some(at) {
            if let Some(worker) = &self.worker {
                worker.cancel();
            }
            self.pending = None;
            self.verification = None;
            self.clear_preview();
            self.selected = Some(at);
        }
        if reveal && !self.visible_rows.contains(&at) {
            self.scroll = Some(at as f32);
        }
    }

    fn verify(&mut self) {
        let Some(row) = self.selected.and_then(|i| self.rows.get(i)).copied() else { return };
        self.cancel_preview();
        self.clear_preview();
        let Some(selection) = self.index.as_ref().and_then(|index| index.select(row)) else {
            self.verification = Some(Err(FinderError::StaleSelection));
            return;
        };
        self.verification = None;
        if !self.queue(Request::Verify(selection)) {
            self.verification = Some(Err(FinderError::StaleSelection));
        }
    }

    fn request_preview(&mut self) {
        let Some(row) = self.selected.and_then(|i| self.rows.get(i)).copied() else { return };
        self.cancel_preview();
        self.clear_preview();
        self.verification = None;
        let Some(selection) = self.index.as_ref().and_then(|index| index.select(row)) else {
            self.preview_error = Some(FinderPrepareError::Stale);
            return;
        };
        if !self.queue(Request::Preview(selection)) {
            self.preview_error = Some(FinderPrepareError::Stale);
        }
    }

    fn show_preview(&mut self, ui: &mut Ui) {
        // Only the matching admitted completion reaches this upload; the
        // immutable worker result is full-resolution and contains public
        // pixels ONLY. Drop the CPU image after the single texture upload.
        if let Some(pixels) = self.preview_pixels.take() {
            let image =
                egui::ColorImage::from_rgba_unmultiplied([pixels.width as usize, pixels.height as usize], &pixels.rgba);
            self.preview_texture =
                Some(ui.ctx().load_texture("finder saved raster", image, egui::TextureOptions::LINEAR)); // i18n: literal
        }
        if let Some(error) = self.preview_error {
            ui.label(preview_error_text(error));
        }
        if let Some(texture) = &self.preview_texture {
            ui.label(tr("Verified saved raster snapshot; private layers omitted. Read-only."));
            let [width, height] = texture.size();
            let size = egui::vec2(width as f32, height as f32);
            let scale = (ui.available_width().max(1.0) / size.x).min(160.0 / size.y).min(4.0);
            let (rect, _) = ui.allocate_exact_size(size * scale, egui::Sense::hover());
            ui.painter().rect_filled(rect, 0.0, ui.visuals().extreme_bg_color);
            ui.painter().image(
                texture.id(),
                rect,
                egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                egui::Color32::WHITE,
            );
        }
    }

    fn committed_query(&self) -> &str {
        self.query_composition.as_ref().map_or(self.query.as_str(), |snapshot| snapshot.text.as_str())
    }

    fn restore_query_ime(&mut self, ctx: &Context, snapshot: QueryImeSnapshot, reset_purpose: bool) {
        self.query = snapshot.text;
        let mut state = egui::TextEdit::load_state(ctx, query_id()).unwrap_or_default();
        if reset_purpose {
            // On owner loss or an unaccounted edit, reset the native
            // composition purpose, not the text's existing undoer.
            let undoer = state.undoer();
            state = egui::text_edit::TextEditState::default();
            state.set_undoer(undoer);
        }
        state.cursor.set_char_range(Some(snapshot.selection));
        state.store(ctx, query_id());
        ctx.request_repaint();
    }

    fn settle_query_ime_focus(&mut self, ctx: &Context) {
        if !query_owns_ime(ctx) {
            let was_composing = self.query_composition.is_some();
            if let Some(snapshot) = self.query_composition.take() {
                self.restore_query_ime(ctx, snapshot, true);
            }
            // A window deactivation can leave egui's widget focus set.
            // Do not let a late commit target it while inactive; restore
            // query focus after activation if that was the composition's
            // owner (including an already surrendered native focus).
            if !ctx.input(|input| input.focused) {
                let owned = ctx.memory(|memory| memory.owns_ime_events(query_id()));
                if owned {
                    ctx.memory_mut(|memory| memory.surrender_focus(query_id()));
                }
                if owned || was_composing {
                    self.focus = true;
                }
            }
        }
    }

    fn edit_query(&mut self, ui: &mut Ui) -> bool {
        self.settle_query_ime_focus(ui.ctx());
        let width = ui.available_width();
        if self.query_composition.is_none() && !new_query_ime_input(ui.ctx()) {
            let response = ui.add(query_editor(&mut self.query, width));
            if self.focus && ui.input(|input| input.focused) {
                response.request_focus();
                self.focus = false;
            }
            return response.changed();
        }

        let plan = ui.input(|input| QueryImePlan::of(input, self.query_composition.is_some()));
        let previous = self.query_composition.take();
        let fallback = previous.clone().unwrap_or_else(|| QueryImeSnapshot {
            text: self.query.clone(),
            selection: egui::TextEdit::load_state(ui.ctx(), query_id())
                .and_then(|state| state.cursor.char_range())
                .unwrap_or_else(|| egui::text::CCursorRange::one(egui::text::CCursor::end_of_str(&self.query))),
        });
        let mut buffer = QueryImeBuffer {
            text: std::mem::take(&mut self.query),
            target: plan.target(),
            insertions: 0,
            snapshot: None,
        };
        let response = ui.add(query_editor(&mut buffer, width));
        self.query = buffer.text;
        let snapshot = match plan.end.start() {
            Some(ImeStart::Previous) => previous,
            Some(ImeStart::Insert(_)) => buffer.snapshot,
            None => None,
        };
        // The exact pinned TextEdit trace must agree with the IME plan.
        // An unaccounted insertion (e.g. unexpected mixed pointer paste)
        // may never turn a provisional substring into a published query.
        match (buffer.insertions == plan.insertions, plan.end, snapshot) {
            (true, ImeEnd::Stable, _) => {}
            (true, ImeEnd::Composing(_), Some(snapshot)) => self.query_composition = Some(snapshot),
            (true, ImeEnd::Cancelled(_), Some(snapshot)) => {
                // egui ignores a deprecated Disabled event, so reset its
                // composition purpose at either kind of cancellation.
                self.restore_query_ime(ui.ctx(), snapshot, true);
            }
            _ => {
                self.restore_query_ime(ui.ctx(), fallback.clone(), true);
                if query_owns_ime(ui.ctx()) {
                    ui.ctx().memory_mut(|memory| memory.interrupt_ime());
                }
            }
        }
        if self.focus && ui.input(|input| input.focused) {
            response.request_focus();
            self.focus = false;
        }
        self.settle_query_ime_focus(ui.ctx());
        self.committed_query() != fallback.text.as_str()
    }

    /// Consume query-owned navigation before TextEdit handles the same
    /// keys. This is only intent: no old result may be selected or verified
    /// until the current frame's committed editor/filter changes are known.
    fn take_keyboard(&self, ui: &Ui) -> Option<(Option<KeyboardMove>, bool)> {
        if self.status != Status::Ready || self.rows.is_empty() {
            return None;
        }
        // Only the search field (or no focus) owns these shortcuts: Tab
        // still reaches the dimensions and sort picker without stealing arrows.
        let focused = ui.ctx().memory(|memory| memory.focused());
        if focused.is_some() && focused != Some(query_id()) {
            return None;
        }
        Some(ui.input_mut(|input| {
            let up = input.consume_key(Modifiers::NONE, Key::ArrowUp);
            let down = input.consume_key(Modifiers::NONE, Key::ArrowDown);
            let page_up = input.consume_key(Modifiers::NONE, Key::PageUp);
            let page_down = input.consume_key(Modifiers::NONE, Key::PageDown);
            let movement = if page_up {
                Some(KeyboardMove::PageUp)
            } else if page_down {
                Some(KeyboardMove::PageDown)
            } else if up {
                Some(KeyboardMove::Up)
            } else if down {
                Some(KeyboardMove::Down)
            } else {
                None
            };
            (movement, input.consume_key(Modifiers::NONE, Key::Enter))
        }))
    }

    fn apply_keyboard(&mut self, ctx: &Context, (movement, enter): (Option<KeyboardMove>, bool)) {
        if let Some(movement) = movement {
            let last = self.rows.len() - 1;
            let page = matches!(movement, KeyboardMove::PageUp | KeyboardMove::PageDown);
            let up = matches!(movement, KeyboardMove::Up | KeyboardMove::PageUp);
            let step = if page { self.rows_viewport.map_or(1, RowsViewport::page_rows) } else { 1 };
            let at = self.selected.map_or(if up { last } else { 0 }, |at| {
                if up { at.saturating_sub(step) } else { at.saturating_add(step).min(last) }
            });
            self.choose(at, true);
            if page && self.selected == Some(at) {
                // Overscan can contain the target without actually revealing it.
                // A page navigation explicitly presents its selected row.
                self.scroll = Some(at as f32);
                ctx.request_repaint();
            }
        }
        if enter {
            self.verify();
        }
    }

    pub(super) fn show(&mut self, ctx: &Context, root: String, refresh: u64) {
        if self.root.as_os_str() != std::ffi::OsStr::new(&root) || self.refresh != refresh {
            self.reindex(root.into(), refresh);
        }
        // A frame that began with an owned composition, or bears a real
        // preedit/commit, belongs to the editor even if it ends composition
        // in this frame. Wayland's idle empty events do not claim keys.
        let ime_keyboard = self.query_composition.is_some() || new_query_ime_input(ctx);
        self.settle_query_ime_focus(ctx);
        let escape = consume_finder_escape(ctx);
        if ctx.input_mut(|input| input.consume_key(Modifiers::CTRL, Key::F)) {
            self.focus = true;
        }
        let screen = ctx.content_rect();
        let mut changed = false;
        let mut chosen = None;
        let mut refresh_pressed = false;
        let mut close_pressed = false;
        let mut verify_pressed = false;
        let mut preview_pressed = false;
        let mut preview_cancel_pressed = false;
        let mut preview_cancel_held = false;
        #[cfg(test)]
        {
            self.preview_cancel_control = None;
        }
        egui::Area::new(Id::unique("gallery finder")) // i18n: literal
            .fixed_pos(screen.min)
            .order(egui::Order::Background)
            .fade_in(false)
            .show(ctx, |ui| {
                ui.allocate_rect(screen, egui::Sense::hover());
                ui.painter().rect_filled(screen, 0, crate::look::argb(super::BACKGROUND));
                ui.scope_builder(egui::UiBuilder::new().max_rect(screen.shrink(20.0)), |ui| {
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            ui.heading(tr("Gallery Finder"));
                            let refresh = ui.button(tr("Refresh"));
                            refresh_pressed = refresh.clicked();
                            #[cfg(test)]
                            { self.refresh_control = Some(refresh.id); }
                            close_pressed |= ui.button(tr("Close")).clicked();
                        });
                        ui.label(tr("Read-only search of artwork and stack metadata. Editing and opening are not available here."));
                        let keyboard = if ime_keyboard { None } else { self.take_keyboard(ui) };
                        ui.horizontal(|ui| {
                            changed |= self.edit_query(ui);
                        });
                        ui.horizontal_wrapped(|ui| {
                            ui.label(tr("Width"));
                            changed |= dimension_edit(ui, dimension_id(true), &mut self.width, &mut self.dimension_refused[0]);
                            ui.label(tr("Height"));
                            changed |= dimension_edit(ui, dimension_id(false), &mut self.height, &mut self.dimension_refused[1]);
                            if escape {
                                let own = sort_control_id(ui);
                                if egui::ComboBox::is_open(ui.ctx(), own) {
                                    // Escape was consumed once at the top of this pass.
                                    // Close exactly this combobox's memory owner now; a
                                    // second layout pass must not close the whole Finder.
                                    egui::Popup::close_id(ui.ctx(), own.with("popup")); // i18n: literal
                                    ui.ctx().request_repaint();
                                } else {
                                    close_pressed = true;
                                }
                            }
                            let before = self.sort;
                            let _combo = egui::ComboBox::from_id_salt(SORT_SALT)
                                .selected_text(sort_label(self.sort))
                                .show_ui(ui, |ui| {
                                    for sort in [FinderSort::GalleryOrder, FinderSort::MostRecent, FinderSort::Title] {
                                        ui.selectable_value(&mut self.sort, sort, sort_label(sort));
                                    }
                                });
                            #[cfg(test)]
                            {
                                let actual = _combo.response.id;
                                assert_eq!(sort_control_id(ui), actual);
                                self.sort_control = Some(actual);
                            }
                            changed |= before != self.sort;
                            let print = ui.checkbox(&mut self.print_enabled, tr("Minimum print size"));
                            changed |= print.changed();
                            #[cfg(test)]
                            { self.print_control = Some(print.id); }
                        });
                        if self.print_enabled {
                            ui.horizontal_wrapped(|ui| {
                                let names = [tr("Width (mm)"), tr("Height (mm)"), tr("Pixels per inch (PPI)")];
                                let fields = self.print_fields.iter_mut().zip(&mut self.print_refused);
                                for (field, (name, (value, refused))) in names.into_iter().zip(fields).enumerate() {
                                    ui.label(name);
                                    changed |= dimension_edit(ui, print_id(field), value, refused);
                                }
                            });
                            if let Ok(Some(minimum)) = self.filter_print_size() {
                                let (width, height) = minimum.minimum_pixels();
                                ui.label(trf("Minimum: {width} × {height} pixels in the saved orientation.", &[("width", &width), ("height", &height)]));
                            }
                            ui.label(tr("Pixel count only; print quality is not guaranteed."));
                        }
                        // Another control can take focus after the query
                        // was shown. Revoke a remaining candidate before
                        // capture completion or a new dimensions/sort query.
                        self.settle_query_ime_focus(ui.ctx());
                        if !close_pressed {
                            if refresh_pressed {
                                // The latest committed controls now belong to
                                // the replacement capture, not the old index.
                                // Retire it before any old query, row or
                                // preview can be dispatched in this pass.
                                self.reindex(self.root.clone(), self.refresh);
                            } else if changed {
                                // Retire the previous selection and work before
                                // reading any worker completion or drawing rows.
                                // Do not dispatch even a transient old Verify
                                // when text, dimensions, print size or sort changed.
                                self.query_changed();
                            } else if let Some(intent) = keyboard {
                                self.apply_keyboard(ui.ctx(), intent);
                            }
                        }
                        if !refresh_pressed && !close_pressed && !self.preview_in_flight {
                            self.poll();
                        }
                        // A pending preview's result waits until its actual
                        // Cancel control has processed input below. Otherwise
                        // taking a completed result here would remove Cancel
                        // while its previous-frame pointer press is held.
                        match self.status {
                            Status::Indexing => { ui.label(tr("Reading gallery…")); }
                            Status::Searching => { ui.label(tr("Searching…")); }
                            Status::InvalidDimensions => {
                                if self.dimension_refused.iter().any(|refused| *refused) {
                                    ui.label(tr("Dimension input is too long. Edit the field to try again."));
                                } else {
                                    ui.label(tr("Enter both positive dimensions, or leave both blank."));
                                }
                            }
                            Status::InvalidPrintSize => {
                                if self.print_refused.iter().any(|&refused| refused) {
                                    ui.label(tr("Dimension input is too long. Edit the field to try again."));
                                } else {
                                    ui.label(tr("Enter positive millimetres (up to two decimal places using a period) and whole PPI, within the pixel limit."));
                                }
                            }
                            Status::Failed(error) => { ui.label(error_text(error)); }
                            Status::Unavailable => { ui.label(tr("Search is unavailable. Try Refresh.")); }
                            Status::Ready => {
                                if self.rows.is_empty() { ui.label(tr("No results")); }
                                else { ui.label(trf("{count} results", &[("count", &self.rows.len())])); }
                            }
                        }
                        if let Some(index) = &self.index {
                            let coverage = index.coverage();
                            if coverage.incomplete() {
                                if coverage.omitted != 0 || !coverage.order_incomplete {
                                    ui.label(trf("Incomplete index: {count} entries omitted.", &[("count", &coverage.omitted)]));
                                }
                                if coverage.order_incomplete {
                                    ui.label(tr("Some saved Gallery order is unavailable. Gallery order falls back to most recent first for affected entries."));
                                }
                                if coverage.budget_limited {
                                    ui.label(tr("The search reached its resource limit."));
                                }
                            }
                        }
                        if self.status == Status::Ready {
                            ui.horizontal_wrapped(|ui| {
                                let can_read = self.selected.is_some() && self.pending.is_none();
                                verify_pressed = ui.add_enabled(can_read, egui::Button::new(tr("Verify metadata"))).clicked();
                                preview_pressed = ui.add_enabled(can_read, egui::Button::new(tr("Preview saved raster"))).clicked();
                                if self.preview_in_flight {
                                    ui.label(tr("Preparing exact preview…"));
                                    let cancel = ui.button(tr("Cancel"));
                                    preview_cancel_pressed = cancel.clicked();
                                    preview_cancel_held = cancel.is_pointer_button_down_on();
                                    #[cfg(test)]
                                    { self.preview_cancel_control = Some(cancel.id); }
                                } else if self.pending.is_some() {
                                    ui.label(tr("Verifying…"));
                                } else if let Some(receipt) = self.verification {
                                    ui.label(match receipt {
                                        Ok(()) => tr("Manifest matched when checked; artwork files were not verified."),
                                        Err(error) => error_text(error),
                                    });
                                }
                            });
                            if !close_pressed && !refresh_pressed && !preview_cancel_pressed && !preview_cancel_held {
                                if self.preview_in_flight {
                                    self.poll();
                                    if !self.preview_in_flight {
                                        // The header was laid out with Cancel;
                                        // update it after normal publication.
                                        ui.ctx().request_repaint();
                                    }
                                }
                                self.show_preview(ui);
                            }
                            ui.separator();
                            let mut scroll = egui::ScrollArea::vertical().id_salt("gallery finder rows") // i18n: literal
                                .auto_shrink([false, false]);
                            let gap = ui.spacing().item_spacing.y;
                            if let Some(offset) = self.scroll.take() {
                                scroll = scroll.vertical_scroll_offset(offset * (ROW_HEIGHT + gap));
                            }
                            #[cfg(test)]
                            { self.drawn_rows = 0; }
                            if let Some(index) = &self.index {
                                let shown = scroll.show_rows(ui, ROW_HEIGHT, self.rows.len(), |ui, range| {
                                    self.visible_rows = range.clone();
                                    for at in range {
                                        let (rect, _) = ui.allocate_exact_size(
                                            egui::vec2(ui.available_width(), ROW_HEIGHT), egui::Sense::hover());
                                        let Some(&row_index) = self.rows.get(at) else { continue };
                                        let Some(row) = index.rows().get(row_index) else { continue };
                                        let (width, height) = if self.print_enabled { row.saved_dimensions() } else { (row.width, row.height) };
                                        let mut detail = format!("{width} × {height}");
                                        let dimensions_end = detail.len();
                                        let parent = row.stack_title();
                                        if let Some(name) = parent {
                                            detail.push_str("   ·   ");
                                            detail.push_str(name);
                                        }
                                        let response = ui.interact(rect, row_id(self.generation, self.revision, row_index), egui::Sense::click());
                                        if self.selected == Some(at) {
                                            ui.painter().rect_filled(rect, 4.0, ui.visuals().selection.bg_fill);
                                        } else if response.hovered() {
                                            ui.painter().rect_filled(rect, 4.0, ui.visuals().widgets.hovered.bg_fill);
                                        }
                                        let ink = ui.visuals().text_color();
                                        let left = rect.left() + 8.0;
                                        let width = (rect.width() - 16.0).max(1.0);
                                        let saved_note = self.saved_name_matches.as_ref().and_then(|matches| matches.terms(index, row_index)).map(|terms| {
                                            let mut words = String::new();
                                            for word in terms.iter() {
                                                if !words.is_empty() { words.push(' '); }
                                                words.push_str(word);
                                            }
                                            trf("Matched saved name: {terms}", &[("terms", &words)])
                                        });
                                        // Keep title and parent details distinct; explain only the admitted row's
                                        // exclusive alias, within the original two-line row geometry.
                                        let title_width = if let Some(note) = &saved_note {
                                            let badge = super::one_line(ui, note, DETAIL_SIZE, crate::look::Weight::SemiBold, ink, width * 0.5);
                                            let badge_width = badge.size().x.min(width * 0.5);
                                            let painter = ui.painter().with_clip_rect(rect);
                                            crate::look::draw_layout(&painter, egui::pos2(left + width - badge_width, rect.top() + 5.0), badge, ink);
                                            (width - badge_width - 8.0).max(1.0)
                                        } else { width };
                                        let title = super::one_line(ui, &row.title, 16.0, crate::look::Weight::Regular, ink, title_width);
                                        crate::look::draw_layout(ui.painter(), egui::pos2(left, rect.top() + 3.0), title, ink);
                                        let (details, shortened) = row_detail_layout(ui, &detail, &detail[..dimensions_end], parent, ink, width);
                                        crate::look::draw_layout(ui.painter(), egui::pos2(left, rect.top() + DETAIL_TOP), details, ink);
                                        let label = || {
                                            let mut label = format!("{} — {}", row.title, detail);
                                            if let Some(note) = &saved_note {
                                                label.push_str(" — ");
                                                label.push_str(note);
                                            }
                                            label
                                        };
                                        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label()));
                                        // The accessible name is already complete. Build the
                                        // same complete visual tip only when actually hovered.
                                        let response = if shortened || saved_note.is_some() {
                                            response.on_hover_ui(|ui| {
                                                ui.set_max_width(ui.spacing().tooltip_width);
                                                ui.label(label());
                                            })
                                        } else { response };
                                        if response.clicked() {
                                            chosen = Some(at);
                                            ui.ctx().memory_mut(|memory| memory.request_focus(query_id()));
                                        }
                                        #[cfg(test)]
                                        { self.drawn_rows += 1; }
                                    }
                                });
                                self.rows_viewport = Some(RowsViewport { height: shown.inner_rect.height(), gap });
                            }
                        }
                    });
                });
            });
        if close_pressed {
            self.close();
            ctx.memory_mut(|memory| memory.surrender_focus(query_id()));
            ctx.request_repaint();
        } else if !refresh_pressed {
            if let Some(at) = chosen {
                self.choose(at, false);
            } else if preview_cancel_pressed {
                self.cancel_preview();
            } else if preview_pressed {
                self.request_preview();
            } else if verify_pressed {
                self.verify();
            }
        }
        if self.waiting() {
            ctx.request_repaint_after(Duration::from_millis(30));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::Path;
    use std::time::Instant;

    struct Scratch(PathBuf);
    impl Scratch {
        fn new(name: &str) -> Self {
            let root = std::env::temp_dir().join(format!("menrva-finder-ui-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&root);
            fs::create_dir(&root).unwrap();
            Self(fs::canonicalize(root).unwrap())
        }

        fn artwork(&self, directory: &str, title: &str, width: u32) -> PathBuf {
            let dir = self.0.join(directory);
            fs::create_dir_all(&dir).unwrap();
            let file = dir.join("artwork.json");
            fs::write(&file, format!(r#"{{"name":"{title}","document":{{"width":{width},"height":32}}}}"#)).unwrap();
            file
        }

        fn root(&self) -> String {
            self.0.to_str().unwrap().to_owned()
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn contents(root: &Path) -> Vec<(PathBuf, Vec<u8>)> {
        fn collect(root: &Path, dir: &Path, entries: &mut Vec<(PathBuf, Vec<u8>)>) {
            for file in fs::read_dir(dir).unwrap() {
                let path = file.unwrap().path();
                let relative = path.strip_prefix(root).unwrap().to_owned();
                if path.is_dir() {
                    entries.push((relative, b"<directory>".to_vec()));
                    collect(root, &path, entries);
                } else {
                    entries.push((relative, fs::read(path).unwrap()));
                }
            }
        }
        let mut entries = Vec::new();
        collect(root, root, &mut entries);
        entries.sort();
        entries
    }

    fn wait(search: &mut FinderSearch, ready: impl Fn(&FinderSearch) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(8);
        loop {
            search.poll();
            if ready(search) {
                return;
            }
            assert!(Instant::now() < deadline, "Finder did not finish: {:?}", search.status);
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn native_finder_running_query_yields_to_the_latest_of_100_replacements() {
        let root = Scratch::new("query-cooperative-owner");
        for n in 0..160 {
            root.artwork(&format!("art-{n:03}"), &format!("Title {n:03}"), 32);
        }
        let before = contents(&root.0);
        let mut search = FinderSearch::default();
        search.open(root.root(), 0);
        wait(&mut search, |s| s.status == Status::Ready);
        let index = search.index.as_ref().unwrap().clone();
        assert_eq!(index.rows().len(), 160);

        // Pause the actual old query at its second cooperative check, after
        // its first 64 rows and before checking current ownership. The
        // checkpoint holds no worker owner lock, so rapid input still queues.
        let old =
            Owner { generation: search.generation.unwrap(), revision: search.revision + 1, ticket: search.ticket + 1 };
        let counts = Arc::new(Mutex::new(Vec::<Owner>::new()));
        let (entered, running) = std::sync::mpsc::channel();
        let (resume, release) = std::sync::mpsc::channel();
        let release = Mutex::new(release);
        let counted = counts.clone();
        *search.worker.as_ref().unwrap().0.query_checkpoint.lock().unwrap() = Some(Arc::new(move |owner| {
            let pause = {
                let mut seen = counted.lock().unwrap();
                seen.push(owner);
                owner == old && seen.iter().filter(|&&seen| seen == old).count() == 2
            };
            if pause {
                entered.send(()).unwrap();
                release.lock().unwrap().recv_timeout(Duration::from_secs(8)).unwrap();
            }
        }));
        search.query = "Title".into();
        search.sort = FinderSort::Title;
        search.query_changed();
        assert_eq!(search.pending, Some(old));
        running.recv_timeout(Duration::from_secs(8)).expect("running query reached checkpoint");
        for n in 1..=100 {
            search.query = format!("Title {n:03}");
            search.query_changed();
            search.poll();
            assert_eq!(search.status, Status::Searching);
            assert!(search.rows.is_empty() && search.selected.is_none());
        }
        let latest = search.pending.unwrap();
        assert_ne!(old, latest);
        assert_eq!(latest.revision, old.revision + 100);
        assert_eq!(latest.ticket, old.ticket + 100);
        resume.send(()).unwrap();
        wait(&mut search, |s| s.status == Status::Ready);
        assert!(Arc::ptr_eq(search.index.as_ref().unwrap(), &index));
        assert_eq!(search.rows, index.query("Title 100", None, FinderSort::Title).unwrap());
        assert_eq!(search.rows.len(), 1);
        assert_eq!(index.rows()[search.rows[0]].title, "Title 100");
        assert!(!search.waiting() && search.pending.is_none());
        let seen = counts.lock().unwrap();
        assert_eq!(seen.as_slice(), &[old, old, latest, latest, latest, latest, latest]);
        assert_eq!(contents(&root.0), before);
        println!("FINDER_QUERY_LATEST_REPLACES_RUNNING_EXECUTED");
    }

    #[test]
    fn native_finder_held_escape_repeat_only_dismisses_its_original_sort_popup() {
        let root = Scratch::new("escape-held-sort-owner");
        root.artwork("target", "Target", 32);
        let mut search = FinderSearch::default();
        search.open(root.root(), 0);
        wait(&mut search, |s| s.status == Status::Ready);
        let ctx = Context::default();
        let frame = |search: &mut FinderSearch, events| {
            let raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(760.0, 480.0))),
                events,
                ..Default::default()
            };
            let mut output = ctx.clone().run_ui(raw, |ui| {
                search.show(ui.ctx(), root.root(), 0);
                assert!(
                    !ui.input(|input| input.key_pressed(Key::Escape)),
                    "matching Escape presses, including repeats, cannot fall through"
                );
            });
            output.textures_delta.clear();
        };
        frame(&mut search, vec![]);
        frame(&mut search, vec![]);
        let sort = search.sort_control.unwrap();
        let at = ctx.read_response(sort).unwrap().rect.center();
        frame(&mut search, vec![egui::Event::PointerMoved(at)]);
        for pressed in [true, false] {
            frame(
                &mut search,
                vec![egui::Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                }],
            );
        }
        frame(&mut search, vec![]);
        assert!(egui::ComboBox::is_open(&ctx, sort));
        let generation = search.generation;
        let revision = search.revision;
        let ticket = search.ticket;
        let index = search.index.as_ref().unwrap().clone();
        // Raw integration flags alone are not trusted: egui rewrites them
        // from keys_down. Keep the real key pressed across frames.
        let escape = |pressed| egui::Event::Key {
            key: Key::Escape,
            physical_key: Some(Key::Escape),
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        frame(&mut search, vec![escape(true)]);
        assert!(search.is_open());
        assert!(!egui::ComboBox::is_open(&ctx, sort));
        assert!(ctx.input(|input| input.key_down(Key::Escape)));
        for _ in 0..8 {
            frame(&mut search, vec![escape(true)]);
            assert!(search.is_open());
            assert!(!egui::ComboBox::is_open(&ctx, sort));
            assert_eq!(search.generation, generation);
            assert_eq!(search.revision, revision);
            assert_eq!(search.ticket, ticket);
            assert!(Arc::ptr_eq(search.index.as_ref().unwrap(), &index));
        }
        frame(&mut search, vec![escape(false)]);
        assert!(search.is_open());
        assert!(!ctx.input(|input| input.key_down(Key::Escape)));
        frame(&mut search, vec![escape(true)]);
        assert!(!search.is_open(), "a separate physical press dismisses Finder");
    }

    #[test]
    fn native_finder_escape_closes_only_its_actual_sort_popup_before_finder() {
        let root = Scratch::new("escape-sort-owner");
        root.artwork("target", "Target", 32);
        let mut search = FinderSearch::default();
        search.open(root.root(), 0);
        wait(&mut search, |s| s.status == Status::Ready);
        let ctx = Context::default();
        let unrelated = Id::unique("test unrelated popup"); // i18n: literal
        let frame = |search: &mut FinderSearch, events, other: bool| {
            let raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(760.0, 480.0))),
                events,
                ..Default::default()
            };
            let mut output = ctx.clone().run_ui(raw, |ui| {
                search.show(ui.ctx(), root.root(), 0);
                if other {
                    egui::Popup::new(unrelated, ui.ctx().clone(), egui::pos2(500.0, 250.0), ui.layer_id())
                        .open_memory(None)
                        .close_behavior(egui::PopupCloseBehavior::IgnoreClicks)
                        .show(|ui| {
                            ui.label("another owner's popup"); // i18n: literal
                        });
                }
            });
            output.textures_delta.clear();
        };
        let escape = || {
            [true, false]
                .into_iter()
                .map(|pressed| egui::Event::Key {
                    key: Key::Escape,
                    physical_key: Some(Key::Escape),
                    pressed,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                })
                .collect::<Vec<_>>()
        };
        frame(&mut search, vec![], false);
        frame(&mut search, vec![], false);
        let sort = search.sort_control.unwrap();
        let at = ctx.read_response(sort).unwrap().rect.center();
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        // Real pointer opens the real egui ComboBox; no injection into its owner.
        frame(&mut search, vec![egui::Event::PointerMoved(at)], false);
        frame(&mut search, vec![button(true)], false);
        frame(&mut search, vec![button(false)], false);
        frame(&mut search, vec![], false);
        assert!(egui::ComboBox::is_open(&ctx, sort));
        let generation = search.generation;
        let revision = search.revision;
        let index = search.index.as_ref().unwrap().clone();
        frame(&mut search, escape(), false);
        assert!(search.is_open());
        assert!(!egui::ComboBox::is_open(&ctx, sort));
        assert_eq!(search.generation, generation);
        assert_eq!(search.revision, revision);
        assert!(Arc::ptr_eq(search.index.as_ref().unwrap(), &index));
        assert_eq!(search.rows.len(), 1);
        assert_eq!(search.sort, FinderSort::GalleryOrder);
        frame(&mut search, vec![], false);
        frame(&mut search, escape(), false);
        assert!(!search.is_open());

        // An actual differently owned popup must not masquerade as Finder's
        // sort menu or be explicitly closed by Finder's Escape action.
        search.open(root.root(), 0);
        wait(&mut search, |s| s.status == Status::Ready);
        frame(&mut search, vec![], false);
        egui::Popup::open_id(&ctx, unrelated);
        frame(&mut search, vec![], true);
        assert!(egui::Popup::is_id_open(&ctx, unrelated));
        assert!(!egui::ComboBox::is_open(&ctx, search.sort_control.unwrap()));
        frame(&mut search, escape(), true);
        assert!(!search.is_open());
        assert!(egui::Popup::is_id_open(&ctx, unrelated));
    }

    #[test]
    fn native_finder_print_fields_parse_exact_hundredths_and_reject_whole_invalid_edits() {
        for (raw, expected) in
            [("210", 21000), ("297.00", 29700), ("+.5", 50), (" 001.2 ", 120), ("0.01", 1), ("42949672.95", u32::MAX)]
        {
            assert_eq!(print_hundredths(raw), Some(expected), "{raw}");
        }
        for raw in ["", " ", ".", "2.", "0", "-1", "++1", "1.234", "1,5", "1e3", "42949672.96", "42949673", "１２"] {
            assert_eq!(print_hundredths(raw), None, "{raw}");
        }
        assert_eq!(print_hundredths(&"0".repeat(MAX_DIMENSION_BYTES + 1)), None);
    }

    #[test]
    fn native_finder_minimum_print_size_controls_use_current_query_and_saved_orientation() {
        let root = Scratch::new("print-size-controls");
        for (title, width, height, turns) in [
            ("Exact", 2481, 3508, 0),
            ("Rotated", 3508, 2481, 1),
            ("Width short", 2480, 3508, 0),
            ("Height short", 2481, 3507, 0),
            ("Wrong orientation", 3508, 2481, 0),
        ] {
            let file = root.artwork(title, title, width);
            fs::write(
                file,
                format!(r#"{{"name":"{title}","document":{{"width":{width},"height":{height}}},"turns":{turns}}}"#),
            )
            .unwrap();
        }
        let before = contents(&root.0);
        let mut search = FinderSearch::default();
        search.open(root.root(), 0);
        wait(&mut search, |s| s.status == Status::Ready);
        let ctx = Context::default();
        let frame = |search: &mut FinderSearch, events| {
            let raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(920.0, 650.0))),
                events,
                ..Default::default()
            };
            let mut output = ctx.clone().run_ui(raw, |ui| search.show(ui.ctx(), root.root(), 0));
            output.textures_delta.clear();
        };
        let match_titles = |search: &mut FinderSearch, expected: &[&str]| {
            wait(search, |s| s.status == Status::Ready);
            let index = search.index.as_ref().unwrap();
            let mut titles = search.rows.iter().map(|&i| index.rows()[i].title.as_str()).collect::<Vec<_>>();
            titles.sort_unstable();
            assert_eq!(titles, expected);
        };
        let toggle = |search: &mut FinderSearch| {
            frame(search, vec![]);
            let at = ctx.read_response(search.print_control.unwrap()).unwrap().rect.center();
            frame(search, vec![egui::Event::PointerMoved(at)]);
            for pressed in [true, false] {
                frame(
                    search,
                    vec![egui::Event::PointerButton {
                        pos: at,
                        button: egui::PointerButton::Primary,
                        modifiers: Modifiers::NONE,
                        pressed,
                    }],
                );
            }
        };
        let print_paste = |search: &mut FinderSearch, field: usize, text: &str| {
            let id = print_id(field);
            ctx.memory_mut(|memory| memory.request_focus(id));
            frame(search, vec![]);
            let mut state = egui::TextEdit::load_state(&ctx, id).unwrap();
            state.cursor.set_char_range(Some(egui::text::CCursorRange::select_all_str(&search.print_fields[field])));
            state.store(&ctx, id);
            frame(search, vec![egui::Event::Paste(text.to_owned())]);
        };
        frame(&mut search, vec![]);
        match_titles(&mut search, &["Exact", "Height short", "Rotated", "Width short", "Wrong orientation"]);
        assert_eq!(search.filter_print_size(), Ok(None));
        toggle(&mut search);
        assert!(search.print_enabled);
        assert_eq!(search.filter_print_size().unwrap().unwrap().minimum_pixels(), (2481, 3508));
        match_titles(&mut search, &["Exact", "Rotated"]);
        search.choose(0, false);
        assert!(search.selected.is_some());
        print_paste(&mut search, 2, "300.5");
        assert_eq!(search.status, Status::InvalidPrintSize);
        assert!(search.rows.is_empty() && search.pending.is_none() && search.selected.is_none());
        print_paste(&mut search, 2, "300");
        match_titles(&mut search, &["Exact", "Rotated"]);
        print_paste(&mut search, 0, "209.95");
        assert_eq!(search.filter_print_size().unwrap().unwrap().minimum_pixels(), (2480, 3508));
        match_titles(&mut search, &["Exact", "Rotated", "Width short"]);
        print_paste(&mut search, 0, "210");
        match_titles(&mut search, &["Exact", "Rotated"]);
        print_paste(&mut search, 1, &format!("{}297", "0".repeat(MAX_DIMENSION_BYTES - 2)));
        assert_eq!(search.status, Status::InvalidPrintSize);
        assert_eq!(search.print_fields[1], "297");
        assert!(search.print_refused[1]);
        assert!(search.rows.is_empty() && search.pending.is_none());
        // Turning the optional filter off is independent of invalid retained print inputs.
        toggle(&mut search);
        assert!(!search.print_enabled);
        match_titles(&mut search, &["Exact", "Height short", "Rotated", "Width short", "Wrong orientation"]);
        toggle(&mut search);
        assert_eq!(search.status, Status::InvalidPrintSize);
        print_paste(&mut search, 1, "297.00");
        match_titles(&mut search, &["Exact", "Rotated"]);
        // The prior exact dimension search still compares stored (unturned)
        // pixel dimensions and is conjunctive with minimum print size.
        search.width = "3508".into();
        search.height = "2481".into();
        search.query_changed();
        match_titles(&mut search, &["Rotated"]);
        search.query = "Wrong orientation".into();
        search.query_changed();
        match_titles(&mut search, &[]);
        search.query = "Rotated".into();
        search.query_changed();
        match_titles(&mut search, &["Rotated"]);
        search.reindex(root.0.clone(), 1);
        match_titles(&mut search, &["Rotated"]);
        assert_eq!(contents(&root.0), before);
    }

    #[test]
    fn native_finder_dimension_parser_uses_positive_unsigned_full_input() {
        assert_eq!(dimensions("", "  "), Ok(None));
        assert_eq!(dimensions(" 00000000321 ", "32"), Ok(Some((321, 32))));
        assert_eq!(dimensions("4294967295", "1"), Ok(Some((u32::MAX, 1))));
        assert_eq!(dimensions("+64", "+32"), Ok(Some((64, 32))));
        assert_eq!(dimensions("+4294967295", "1"), Ok(Some((u32::MAX, 1))));
        assert_eq!(dimensions(&format!("{}321", "0".repeat(MAX_DIMENSION_BYTES - 3)), "32"), Ok(Some((321, 32))));
        for (width, height) in [
            ("1", ""),
            ("", "1"),
            ("0", "1"),
            ("1", "0"),
            ("4294967296", "1"),
            ("1", "4294967296"),
            ("+4294967296", "1"),
            ("-1", "1"),
            ("1", "-1"),
            ("+0", "1"),
            ("++1", "1"),
            ("+", "1"),
            ("10 0", "1"),
            ("1.0", "1"),
            ("１２", "1"),
            ("00000000321extra", "32"),
            ("18446744073709551615", "1"),
        ] {
            assert_eq!(dimensions(width, height), Err(()), "{width:?} × {height:?}");
        }
        assert_eq!(dimensions(&" ".repeat(MAX_DIMENSION_BYTES + 1), ""), Err(()));
    }

    #[test]
    fn native_finder_dimension_paste_never_searches_truncated_or_rejected_value() {
        let root = Scratch::new("dimension-full-paste");
        root.artwork("prefix", "Prefix", 32);
        root.artwork("whole", "Whole", 321);
        let mut search = FinderSearch::default();
        search.open(root.root(), 0);
        wait(&mut search, |s| s.status == Status::Ready);
        let ctx = Context::default();
        let frame = |search: &mut FinderSearch, events| {
            let raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(760.0, 480.0))),
                events,
                ..Default::default()
            };
            let mut output = ctx.clone().run_ui(raw, |ui| search.show(ui.ctx(), root.root(), 0));
            output.textures_delta.clear();
        };
        frame(&mut search, vec![]);
        frame(&mut search, vec![]);
        // Select the current field via its actual TextEdit state, then
        // deliver the native Paste/Text event through Finder's real frame.
        let replace = |search: &mut FinderSearch, width: bool, event| {
            let id = dimension_id(width);
            ctx.memory_mut(|memory| memory.request_focus(id));
            frame(search, vec![]);
            let text = if width { &search.width } else { &search.height };
            let mut state = egui::TextEdit::load_state(&ctx, id).unwrap();
            state.cursor.set_char_range(Some(egui::text::CCursorRange::select_all_str(text)));
            state.store(&ctx, id);
            frame(search, vec![event]);
        };
        let paste = |search: &mut FinderSearch, width, value: &str| {
            replace(search, width, egui::Event::Paste(value.to_owned()));
        };
        let invalid = |search: &FinderSearch| {
            assert_eq!(search.status, Status::InvalidDimensions);
            assert!(search.rows.is_empty() && search.pending.is_none() && !search.waiting());
        };
        let matched = |search: &mut FinderSearch, title: &str| {
            wait(search, |s| s.status == Status::Ready);
            assert_eq!(search.rows.len(), 1);
            assert_eq!(search.index.as_ref().unwrap().rows()[search.rows[0]].title, title);
        };

        paste(&mut search, false, "32");
        invalid(&search); // one blank is never an unfiltered search.
        paste(&mut search, true, "00000000321");
        assert_eq!(search.width, "00000000321");
        matched(&mut search, "Whole"); // old ten-character prefix matched Prefix instead.
        paste(&mut search, true, "+32");
        assert_eq!(search.width, "+32");
        matched(&mut search, "Prefix");
        for value in ["4294967296", "+4294967296", "-1", "+0", "0", "00000000321extra"] {
            replace(&mut search, true, egui::Event::Text(value.to_owned()));
            assert_eq!(search.width, value);
            invalid(&search);
        }
        paste(&mut search, true, "4294967295");
        assert_eq!(search.filter_dimensions(), Ok(Some((u32::MAX, 32))));
        wait(&mut search, |s| s.status == Status::Ready);
        assert!(search.rows.is_empty());

        paste(&mut search, true, "32");
        matched(&mut search, "Prefix");
        // A 128-byte truncation would have been the valid dimension 32.
        // Reject all 129 bytes rather than silently searching that prefix.
        let oversized = format!("{}329", "0".repeat(MAX_DIMENSION_BYTES - 2));
        paste(&mut search, true, &oversized);
        // Reject the whole replacement and retain explicit invalid state,
        // even though the previous valid raw field was restored.
        assert_eq!(search.width, "32");
        assert_eq!(search.dimension_refused, [true, false]);
        invalid(&search);
        frame(&mut search, vec![]);
        invalid(&search);
        paste(&mut search, true, &format!("{}321", "0".repeat(MAX_DIMENSION_BYTES - 3)));
        assert_eq!(search.width.len(), MAX_DIMENSION_BYTES);
        assert_eq!(search.dimension_refused, [false, false]);
        matched(&mut search, "Whole");
        paste(&mut search, false, &oversized);
        assert_eq!(search.height, "32");
        assert_eq!(search.dimension_refused, [false, true]);
        invalid(&search);
        paste(&mut search, false, "32");
        assert_eq!(search.dimension_refused, [false, false]);
        matched(&mut search, "Whole");

        let erase = || egui::Event::Key {
            key: Key::Backspace,
            physical_key: Some(Key::Backspace),
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        replace(&mut search, true, erase());
        assert!(search.width.is_empty());
        invalid(&search);
        replace(&mut search, false, erase());
        assert!(search.height.is_empty());
        wait(&mut search, |s| s.status == Status::Ready);
        assert_eq!(search.rows.len(), 2);
        assert_eq!(search.dimension_refused, [false, false]);
    }

    #[test]
    fn native_finder_ime_queries_only_committed_text_and_never_verifies_candidates() {
        let root = Scratch::new("query-ime-owner");
        root.artwork("alpha", "Alpha", 32);
        root.artwork("beta", "Beta", 32);
        root.artwork("candidate", "AlphaC", 32);
        let mut search = FinderSearch::default();
        search.open(root.root(), 0);
        wait(&mut search, |s| s.status == Status::Ready);
        let ctx = Context::default();
        let frame = |search: &mut FinderSearch, events, focused| {
            let raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(760.0, 480.0))),
                events,
                focused,
                ..Default::default()
            };
            let refresh = search.refresh;
            let mut output = ctx.clone().run_ui(raw, |ui| search.show(ui.ctx(), root.root(), refresh));
            output.textures_delta.clear();
        };
        let match_titles = |search: &mut FinderSearch, expected: &[&str]| {
            wait(search, |s| s.status == Status::Ready);
            let index = search.index.as_ref().unwrap();
            let mut actual: Vec<_> = search.rows.iter().map(|&i| index.rows()[i].title.as_str()).collect();
            actual.sort_unstable();
            assert_eq!(actual, expected);
        };
        let select_query = |search: &mut FinderSearch| {
            ctx.memory_mut(|memory| memory.request_focus(query_id()));
            frame(search, vec![], true);
            let mut state = egui::TextEdit::load_state(&ctx, query_id()).unwrap();
            state.cursor.set_char_range(Some(egui::text::CCursorRange::select_all_str(&search.query)));
            state.store(&ctx, query_id());
        };
        let preedit =
            |text: &str| egui::Event::Ime(egui::ImeEvent::Preedit { text: text.into(), active_range_chars: None });
        let commit = |text: &str| egui::Event::Ime(egui::ImeEvent::Commit(text.into()));
        let enter = || {
            [true, false]
                .into_iter()
                .map(|pressed| egui::Event::Key {
                    key: Key::Enter,
                    physical_key: Some(Key::Enter),
                    pressed,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                })
                .collect::<Vec<_>>()
        };

        frame(&mut search, vec![], true);
        frame(&mut search, vec![], true);
        frame(&mut search, vec![egui::Event::Text("Alpha".into())], true);
        match_titles(&mut search, &["Alpha", "AlphaC"]);
        search.choose(0, false);
        select_query(&mut search);
        let revision = search.revision;
        frame(&mut search, vec![preedit("Be")], true);
        assert_eq!(search.query, "Be");
        assert_eq!(search.committed_query(), "Alpha");
        assert_eq!(search.revision, revision);
        assert!(search.query_composition.is_some());
        frame(&mut search, enter(), true);
        assert!(search.pending.is_none() && search.verification.is_none());
        assert_eq!(search.revision, revision);
        assert_eq!(ctx.memory(|memory| memory.focused()), Some(query_id()));
        // A real fresh capture resolves while the native editor still holds
        // a provisional query; its submitted filter is the committed Alpha.
        search.reindex(root.0.clone(), 1);
        match_titles(&mut search, &["Alpha", "AlphaC"]);
        assert_eq!(search.query, "Be");
        assert_eq!(search.committed_query(), "Alpha");
        let revision = search.revision;
        frame(&mut search, vec![preedit(""), preedit(""), commit("")], true);
        assert_eq!(search.query, "Alpha");
        assert!(search.query_composition.is_none());
        assert_eq!(search.revision, revision);
        // Wayland may deliver empty preedit and its real commit on
        // separate frames. The original selection, not an appended
        // candidate, is restored for the subsequent native commit.
        frame(&mut search, vec![commit("Alpha")], true);
        assert_eq!(search.query, "Alpha");
        assert_eq!(search.revision, revision);

        select_query(&mut search);
        frame(&mut search, vec![preedit("Be")], true);
        let mut finish = vec![preedit(""), commit("Beta"), preedit(""), preedit("")];
        finish.extend(enter());
        frame(&mut search, finish, true);
        assert_eq!(search.query, "Beta");
        assert!(search.query_composition.is_none());
        assert_eq!(search.revision, revision + 1);
        match_titles(&mut search, &["Beta"]);
        assert!(search.verification.is_none());
        assert_eq!(ctx.memory(|memory| memory.focused()), Some(query_id()));
        // Wayland can send idle empty events independently of any actual
        // composition. They must not steal ordinary Finder Enter.
        search.choose(0, false);
        let mut idle = vec![preedit(""), commit("")];
        idle.extend(enter());
        frame(&mut search, idle, true);
        wait(&mut search, |s| s.verification.is_some());
        assert_eq!(search.verification, Some(Ok(())));

        // One batch commits the old candidate and starts a new one. The
        // native TextBuffer must snapshot Alpha before inserting C, not
        // before the entire pass or from a guessed string suffix.
        select_query(&mut search);
        frame(&mut search, vec![preedit("Al")], true);
        let revision = search.revision;
        frame(&mut search, vec![commit("Alpha"), preedit("C")], true);
        assert_eq!(search.query, "AlphaC");
        assert_eq!(search.committed_query(), "Alpha");
        match_titles(&mut search, &["Alpha", "AlphaC"]);
        assert_eq!(search.revision, revision + 1);
        frame(&mut search, vec![preedit("")], true);
        assert_eq!(search.query, "Alpha");
        assert!(search.query_composition.is_none());
        assert_eq!(search.revision, revision + 1);

        // Native focus/window deactivation can arrive without an empty
        // preedit. Restore the committed selection and ignore late input.
        select_query(&mut search);
        frame(&mut search, vec![preedit("Beta")], true);
        let revision = search.revision;
        frame(&mut search, vec![egui::Event::WindowFocused(false), commit("Late")], false);
        assert_eq!(search.query, "Alpha");
        assert!(search.query_composition.is_none());
        assert_eq!(search.revision, revision);
        frame(&mut search, vec![egui::Event::WindowFocused(true)], true);
        frame(&mut search, vec![], true);
        assert_eq!(ctx.memory(|memory| memory.focused()), Some(query_id()));
        select_query(&mut search);
        frame(&mut search, vec![preedit(""), commit("")], true);
        assert_eq!(search.query, "Alpha");
        assert_eq!(search.revision, revision);
        // The no-match Enter focus contract still holds after actual IME.
        select_query(&mut search);
        frame(&mut search, vec![commit("Not present")], true);
        match_titles(&mut search, &[]);
        frame(&mut search, enter(), true);
        assert_eq!(ctx.memory(|memory| memory.focused()), Some(query_id()));
        assert!(search.pending.is_none() && search.verification.is_none());
    }

    #[test]
    fn native_finder_committed_edit_and_enter_never_queue_previous_selection_verification() {
        let root = Scratch::new("same-pass-query-enter");
        root.artwork("alpha", "Alpha", 32);
        root.artwork("beta", "Beta", 32);
        let before = contents(&root.0);
        let mut search = FinderSearch::default();
        search.open(root.root(), 0);
        wait(&mut search, |s| s.status == Status::Ready);
        let ctx = Context::default();
        let frame = |search: &mut FinderSearch, events| {
            let raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(760.0, 480.0))),
                events,
                ..Default::default()
            };
            let mut output = ctx.clone().run_ui(raw, |ui| search.show(ui.ctx(), root.root(), 0));
            output.textures_delta.clear();
        };
        let key = |key| {
            [true, false]
                .into_iter()
                .map(|pressed| egui::Event::Key {
                    key,
                    physical_key: Some(key),
                    pressed,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                })
                .collect::<Vec<_>>()
        };
        let matched = |search: &mut FinderSearch, title: &str| {
            wait(search, |s| s.status == Status::Ready);
            assert_eq!(search.rows.len(), 1);
            assert_eq!(search.index.as_ref().unwrap().rows()[search.rows[0]].title, title);
        };
        let select_all = |search: &FinderSearch| {
            assert_eq!(ctx.memory(|m| m.focused()), Some(query_id()));
            let mut state = egui::TextEdit::load_state(&ctx, query_id()).unwrap();
            state.cursor.set_char_range(Some(egui::text::CCursorRange::select_all_str(&search.query)));
            state.store(&ctx, query_id());
        };
        frame(&mut search, vec![]);
        frame(&mut search, vec![]);
        assert_eq!(ctx.memory(|m| m.focused()), Some(query_id()));
        frame(&mut search, vec![egui::Event::Text("Alpha".into())]);
        matched(&mut search, "Alpha");

        // Exercise actual native Paste then Enter, and the reverse event
        // order with Text; this pass's committed controls own the result.
        // A queued-then-cancelled old Verify still increments the ticket,
        // so this witness catches stale dispatch even if the race never
        // reaches the filesystem or a visible obsolete receipt.
        for (title, key_first) in [("Beta", false), ("Alpha", true)] {
            frame(&mut search, key(Key::ArrowDown));
            assert_eq!(search.selected, Some(0));
            assert!(search.index.as_ref().unwrap().is_current());
            let ticket = search.ticket;
            let revision = search.revision;
            select_all(&search);
            let mut commands = key(Key::ArrowDown);
            commands.extend(key(Key::Enter));
            let edit = if key_first { egui::Event::Text(title.into()) } else { egui::Event::Paste(title.into()) };
            if key_first {
                commands.push(edit);
            } else {
                commands.insert(0, edit);
            }
            frame(&mut search, commands);
            assert_eq!(search.committed_query(), title);
            assert_eq!(search.revision, revision + 1);
            assert_eq!(search.ticket, ticket + 1, "only the new query, never a Verify for the old selected row");
            assert!(search.selected.is_none() && search.verification.is_none());
            matched(&mut search, title);
            assert!(search.pending.is_none() && search.selected.is_none() && search.verification.is_none());
        }

        // Ordinary unchanged controls keep the native navigation/verify in
        // the same pass, and focus stays with the query field.
        let ticket = search.ticket;
        let mut commands = key(Key::ArrowDown);
        commands.extend(key(Key::Enter));
        frame(&mut search, commands);
        wait(&mut search, |s| s.verification.is_some());
        assert_eq!(search.ticket, ticket + 1);
        assert_eq!(search.selected, Some(0));
        assert_eq!(search.verification, Some(Ok(())));
        assert_eq!(ctx.memory(|m| m.focused()), Some(query_id()));
        assert_eq!(contents(&root.0), before);
    }

    #[test]
    fn native_finder_same_pass_refresh_and_committed_edit_only_query_replacement_capture() {
        use egui::accesskit::{Action, ActionData, ActionRequest, TreeId};
        let root = Scratch::new("same-pass-refresh-committed-controls");
        root.artwork("alpha", "Alpha", 32);
        root.artwork("beta", "Beta", 48);
        let before = contents(&root.0);
        let mut search = FinderSearch::default();
        search.open(root.root(), 0);
        wait(&mut search, |s| s.status == Status::Ready);
        let ctx = Context::default();
        let time = std::cell::Cell::new(0.0);
        let frame = |search: &mut FinderSearch, events| {
            time.set(time.get() + 1.0 / 60.0);
            let raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(760.0, 480.0))),
                events,
                time: Some(time.get()),
                ..Default::default()
            };
            let mut output = ctx.clone().run_ui(raw, |ui| search.show(ui.ctx(), root.root(), 0));
            output.textures_delta.clear();
        };
        let action = |id: Id, action, data| {
            egui::Event::AccessKitActionRequest(ActionRequest {
                action,
                target_tree: TreeId::ROOT,
                target_node: id.accesskit_id(),
                data,
            })
        };
        let set = |id, value: &str| action(id, Action::SetValue, Some(ActionData::Value(value.into())));
        let click = |id| action(id, Action::Click, None);
        let pointer = |at, pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let matched = |search: &mut FinderSearch, title: &str| {
            wait(search, |s| s.status == Status::Ready);
            assert_eq!(search.rows.len(), 1);
            assert_eq!(search.index.as_ref().unwrap().rows()[search.rows[0]].title, title);
        };
        frame(&mut search, vec![]);
        frame(&mut search, vec![]);
        frame(&mut search, vec![set(query_id(), "Alpha")]);
        matched(&mut search, "Alpha");

        // Actual TextEdit supports native whole-value accessibility updates
        // regardless of text focus. They can arrive in a frame with a
        // pointer Refresh release or with an accessible Refresh activation.
        for (title, pointer_refresh) in [("Beta", true), ("Alpha", false)] {
            search.choose(0, false);
            let old_index = search.index.as_ref().unwrap().clone();
            let generation = search.generation.unwrap();
            let ticket = search.ticket;
            let revision = search.revision;
            let refresh = search.refresh_control.unwrap();
            let edit = set(query_id(), title);
            let events = if pointer_refresh {
                let at = ctx.read_response(refresh).unwrap().rect.center();
                frame(&mut search, vec![egui::Event::PointerMoved(at)]);
                frame(&mut search, vec![pointer(at, true)]);
                assert!(ctx.read_response(refresh).unwrap().is_pointer_button_down_on());
                assert_eq!(search.generation, Some(generation));
                vec![edit, pointer(at, false)]
            } else {
                vec![click(refresh), edit]
            };
            frame(&mut search, events);
            assert_eq!(search.committed_query(), title);
            assert!(!old_index.is_current());
            assert_ne!(search.generation, Some(generation));
            // Ordinarily the activation is one pass. A real extra layout
            // pass may already have adopted the replacement capture; only
            // that new generation may have submitted a query.
            if search.capture == Capture::Pending {
                assert_eq!(search.status, Status::Indexing);
                assert_eq!(search.ticket, ticket, "no obsolete old-index query ticket");
                assert_eq!(search.revision, revision, "capture owns the next query revision");
                assert!(search.index.is_none() && search.pending.is_none() && search.rows.is_empty());
            } else {
                assert_eq!(search.capture, Capture::Ready);
                assert_eq!(search.ticket, ticket + 1);
                assert_eq!(search.revision, revision + 1);
                assert!(matches!(search.status, Status::Searching | Status::Ready));
            }
            assert!(search.selected.is_none() && search.verification.is_none());
            assert!(!search.preview_in_flight && search.preview_pixels.is_none() && search.preview_texture.is_none());
            // Even when the replaced worker never begins scanning, an
            // unnecessary old dispatch would already increment this ticket.
            matched(&mut search, title);
            assert_eq!(search.ticket, ticket + 1, "one query for the replacement capture");
            assert_eq!(search.revision, revision + 1);
            assert!(search.pending.is_none() && search.selected.is_none());
        }

        // A retained invalid filter belongs to the new capture too, without
        // submitting a broad or truncated old query. The later valid field
        // uses the newly captured index and current committed title.
        let ticket = search.ticket;
        let refresh = search.refresh_control.unwrap();
        frame(&mut search, vec![set(dimension_id(true), "32"), click(refresh)]);
        assert_eq!(search.width, "32");
        assert!(search.height.is_empty());
        assert_eq!(search.status, Status::InvalidDimensions);
        wait(&mut search, |s| s.capture == Capture::Ready);
        assert_eq!(search.ticket, ticket);
        assert_eq!(search.status, Status::InvalidDimensions);
        assert!(!search.waiting() && search.rows.is_empty());
        frame(&mut search, vec![set(dimension_id(false), "32")]);
        matched(&mut search, "Alpha");
        assert_eq!(search.ticket, ticket + 1);

        // Close (Escape outside the sort popup) still dominates Refresh and
        // committed edits; it may not launch even one transient query.
        let ticket = search.ticket;
        let refresh = search.refresh_control.unwrap();
        frame(
            &mut search,
            vec![
                click(refresh),
                set(query_id(), "Beta"),
                egui::Event::Key {
                    key: Key::Escape,
                    physical_key: Some(Key::Escape),
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                },
            ],
        );
        assert!(!search.open && search.index.is_none() && search.generation.is_none());
        assert_eq!(search.ticket, ticket);
        assert!(!search.waiting() && search.pending.is_none());
        assert_eq!(contents(&root.0), before);
    }

    #[test]
    fn native_finder_query_enter_keeps_typing_focus_with_no_results_and_still_verifies() {
        let root = Scratch::new("query-enter-focus");
        root.artwork("target", "Target", 32);
        let mut search = FinderSearch::default();
        search.open(root.root(), 0);
        search.query = "Not present".into();
        search.query_changed();
        wait(&mut search, |s| s.status == Status::Ready);
        assert!(search.rows.is_empty());
        let ctx = Context::default();
        let frame = |search: &mut FinderSearch, events| {
            let raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(760.0, 480.0))),
                events,
                ..Default::default()
            };
            let mut output = ctx.clone().run_ui(raw, |ui| search.show(ui.ctx(), root.root(), 0));
            output.textures_delta.clear();
        };
        let key = |key| {
            [true, false]
                .into_iter()
                .map(|pressed| egui::Event::Key {
                    key,
                    physical_key: Some(key),
                    pressed,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                })
                .collect::<Vec<_>>()
        };
        frame(&mut search, vec![]);
        frame(&mut search, vec![]);
        assert_eq!(ctx.memory(|m| m.focused()), Some(query_id()));
        frame(&mut search, key(Key::Enter));
        assert_eq!(
            ctx.memory(|m| m.focused()),
            Some(query_id()),
            "Enter at zero results must not submit/dismiss the text field"
        );
        assert_eq!(search.query, "Not present");
        assert!(search.pending.is_none() && search.selected.is_none() && search.verification.is_none());
        let before = search.query.len();
        frame(&mut search, vec![egui::Event::Text("x".into())]);
        assert_eq!(search.query.len(), before + 1);
        assert!(search.query.contains('x'), "real subsequent text entered without a second click");
        assert_eq!(ctx.memory(|m| m.focused()), Some(query_id()));
        wait(&mut search, |s| s.status == Status::Ready);
        assert!(search.rows.is_empty());
        // Prepare a matching query without manipulating the field's focus.
        // Actual ArrowDown/Enter then selects and verifies that exact row.
        search.query = "Target".into();
        search.query_changed();
        wait(&mut search, |s| s.status == Status::Ready);
        frame(&mut search, vec![]);
        assert_eq!(ctx.memory(|m| m.focused()), Some(query_id()));
        assert_eq!(search.rows.len(), 1);
        frame(&mut search, key(Key::ArrowDown));
        assert_eq!(search.selected, Some(0));
        frame(&mut search, key(Key::Enter));
        wait(&mut search, |s| s.verification.is_some());
        assert_eq!(search.verification, Some(Ok(())));
        assert_eq!(ctx.memory(|m| m.focused()), Some(query_id()));
        frame(&mut search, key(Key::Escape));
        assert!(!search.is_open());
    }

    #[test]
    fn native_finder_discloses_partial_saved_order_without_claiming_missing_rows() {
        let root = Scratch::new("order-coverage");
        root.artwork("a", "A", 8);
        root.artwork("b", "B", 16);
        let order_path = root.0.join("order.txt");
        fs::write(&order_path, b"b\n\xffa\n").unwrap();
        let before = contents(&root.0);
        let mut search = FinderSearch::default();
        search.open(root.root(), 0);
        wait(&mut search, |s| s.status == Status::Ready);
        let coverage = search.index.as_ref().unwrap().coverage();
        assert!(coverage.order_incomplete);
        assert!(!coverage.budget_limited);
        assert_eq!(coverage.omitted, 0);
        assert_eq!(search.rows.len(), 2);
        let ctx = Context::default();
        crate::look::install_fonts_now(&ctx);
        let mut tick = 0.;
        let mut frame = |search: &mut FinderSearch, serial| {
            tick += 1. / 60.;
            ctx.clone().run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000., 800.))),
                    time: Some(tick),
                    ..Default::default()
                },
                |ui| search.show(ui.ctx(), root.root(), serial),
            )
        };
        fn contains(shape: &egui::Shape, expected: &str) -> bool {
            match shape {
                egui::Shape::Text(text) => text.galley.text() == expected,
                egui::Shape::Vec(all) => all.iter().any(|s| contains(s, expected)),
                _ => false,
            }
        }
        let note = tr(
            "Some saved Gallery order is unavailable. Gallery order falls back to most recent first for affected entries.",
        );
        let omitted = trf("Incomplete index: {count} entries omitted.", &[("count", &0)]);
        frame(&mut search, 0).textures_delta.clear();
        let shown = frame(&mut search, 0);
        assert!(shown.shapes.iter().any(|s| contains(&s.shape, note)));
        assert!(!shown.shapes.iter().any(|s| contains(&s.shape, &omitted)));
        assert_eq!(contents(&root.0), before);

        // Refresh is still the existing capture owner. A later valid
        // complete order retires only this warning and keeps both rows.
        fs::write(&order_path, b"b\na\n").unwrap();
        let before = contents(&root.0);
        search.reindex(root.0.clone(), 1);
        wait(&mut search, |s| s.status == Status::Ready);
        assert!(!search.index.as_ref().unwrap().coverage().incomplete());
        let index = search.index.as_ref().unwrap().clone();
        assert_eq!(search.rows.iter().map(|&i| index.rows()[i].width).collect::<Vec<_>>(), [16, 8]);
        frame(&mut search, 1).textures_delta.clear();
        let shown = frame(&mut search, 1);
        assert!(!shown.shapes.iter().any(|s| contains(&s.shape, note)));
        search.close();
        assert_eq!(contents(&root.0), before);
    }

    #[test]
    fn native_finder_capture_failure_survives_dimension_edits_until_explicit_refresh() {
        let original = Scratch::new("capture-failure");
        let missing = original.0.join("missing");
        let mut search = FinderSearch::default();
        search.open(missing.to_str().unwrap().into(), 0);
        let failed_generation = search.generation.unwrap();
        assert_eq!(search.capture, Capture::Pending);
        assert!(search.waiting());
        wait(&mut search, |s| s.status == Status::Failed(FinderError::RootUnavailable));
        assert_eq!(search.capture, Capture::Failed(FinderError::RootUnavailable));
        assert!(!search.waiting());
        // The old status-only implementation overwrites the failure here,
        // then reports a capture that has already completed on the next edit.
        search.width = "32".into();
        search.query_changed();
        assert_eq!(search.status, Status::Failed(FinderError::RootUnavailable));
        assert!(!search.waiting());
        search.height = "32".into();
        search.query_changed();
        assert_eq!(search.status, Status::Failed(FinderError::RootUnavailable));
        assert!(!search.waiting());
        assert!(search.index.is_none() && search.rows.is_empty() && search.selected.is_none());
        assert!(search.preview_pixels.is_none() && search.preview_texture.is_none());

        // A real new configured location becomes available. Changing query
        // controls while a capture really is pending still works; only its
        // own completion can submit the latest dimensions/query.
        original.artwork("missing/art", "Recovered", 32);
        search.reindex(missing.clone(), 1);
        assert_ne!(search.generation, Some(failed_generation));
        search.accept_capture(failed_generation, Err(FinderError::RootUnavailable));
        assert_eq!(search.capture, Capture::Pending);
        search.width.clear();
        search.query_changed();
        assert_eq!(search.status, Status::InvalidDimensions);
        assert!(search.waiting());
        search.width = "32".into();
        search.query_changed();
        assert_eq!(search.status, Status::Indexing);
        assert!(search.waiting());
        wait(&mut search, |s| s.status == Status::Ready);
        assert_eq!(search.capture, Capture::Ready);
        assert_eq!(search.rows.len(), 1);
        assert_eq!(search.index.as_ref().unwrap().rows()[search.rows[0]].title, "Recovered");
        assert!(!search.waiting());

        // Query failure is not a root failure, so correcting inputs restarts
        // only the query on the already-current immutable index.
        let current = search.index.as_ref().unwrap().clone();
        let generation = search.generation;
        search.query = "x".repeat(1025);
        search.query_changed();
        wait(&mut search, |s| s.status == Status::Failed(FinderError::QueryTooLong));
        assert_eq!(search.capture, Capture::Ready);
        assert!(!search.waiting());
        search.width.clear();
        search.query_changed();
        assert_eq!(search.status, Status::InvalidDimensions);
        assert!(!search.waiting());
        search.width = "32".into();
        search.query.clear();
        search.query_changed();
        assert!(search.waiting());
        wait(&mut search, |s| s.status == Status::Ready);
        assert_eq!(search.generation, generation);
        assert!(Arc::ptr_eq(search.index.as_ref().unwrap(), &current));
        search.choose(0, false);
        search.request_preview();
        let old_preview = search.pending.unwrap();
        search.reindex(missing, 2);
        search.accept(
            old_preview,
            Answer::Preview(Ok(FinderPublicPreview { width: 1, height: 1, rgba: vec![255, 0, 255, 255] })),
        );
        assert!(search.preview_pixels.is_none() && search.preview_texture.is_none());
        assert_eq!(search.capture, Capture::Pending);
        search.close();
        assert_eq!(search.capture, Capture::Unavailable);
        assert!(!search.waiting());
    }

    #[test]
    fn native_finder_ui_replaced_query_and_root_revoke_stale_completion_and_exact_manifest() {
        let original = Scratch::new("revoke-original");
        let a = original.artwork("a", "Alpha", 64);
        original.artwork("b", "Beta", 128);
        let other = Scratch::new("revoke-other");
        other.artwork("a", "Other", 64);
        let before = contents(&original.0);
        let mut search = FinderSearch::default();
        search.open(original.root(), 0);
        wait(&mut search, |s| s.status == Status::Ready);
        assert_eq!(search.rows.len(), 2);

        search.query = "Alpha".into();
        search.query_changed();
        let old_query = search.pending.unwrap();
        let old_index = search.index.as_ref().unwrap().clone();
        search.query = "Beta".into();
        search.query_changed();
        let new_query = search.pending.unwrap();
        assert_ne!(old_query, new_query);
        assert_ne!(
            row_id(Some(old_query.generation), old_query.revision, 0),
            row_id(Some(new_query.generation), new_query.revision, 0)
        );
        let obsolete = old_index
            .query_filtered_with_saved_names_cancellable("Alpha", None, None, FinderSort::GalleryOrder, || false)
            .unwrap();
        search.accept(old_query, Answer::Rows(Ok(obsolete)));
        assert_eq!(search.pending, Some(new_query));
        assert!(search.rows.is_empty());
        wait(&mut search, |s| s.status == Status::Ready);
        assert_eq!(search.rows.len(), 1);
        assert_eq!(search.index.as_ref().unwrap().rows()[search.rows[0]].title, "Beta");

        search.width = "64".into();
        search.query_changed();
        assert_eq!(search.status, Status::InvalidDimensions);
        assert!(search.rows.is_empty());
        search.height = "32".into();
        search.query = "Alpha".into();
        search.query_changed();
        wait(&mut search, |s| s.status == Status::Ready);
        search.choose(0, false);
        search.verify();
        wait(&mut search, |s| s.verification.is_some());
        assert_eq!(search.verification, Some(Ok(())));
        assert_eq!(contents(&original.0), before);

        fs::write(a, br#"{"name":"Still Alpha","document":{"width":64,"height":32}}"#).unwrap();
        search.verify();
        wait(&mut search, |s| s.verification.is_some());
        assert_eq!(search.verification, Some(Err(FinderError::StaleSelection)));

        search.verify();
        let stale_verification = search.pending.unwrap();
        search.reindex(other.0.clone(), 1);
        assert_ne!(
            row_id(Some(old_query.generation), old_query.revision, 0),
            row_id(search.generation, search.revision, 0)
        );
        assert!(!old_index.is_current());
        search.accept(stale_verification, Answer::Verified(Ok(())));
        assert!(search.verification.is_none());
        search.query.clear();
        search.query_changed();
        wait(&mut search, |s| s.status == Status::Ready);
        assert_eq!(search.index.as_ref().unwrap().rows()[search.rows[0]].title, "Other");
        search.close();
        assert!(search.rows.is_empty());
        assert!(search.selected.is_none());
        assert!(search.index.is_none());
    }

    #[test]
    fn native_finder_preview_cancel_held_press_wins_over_actual_worker_completion() {
        let root = Scratch::new("preview-cancel-pressed-owner");
        let dir = root.0.join("art");
        let session = menrva_core::CanvasSession::from_image(
            menrva_core::ThumbnailImage { width: 2, height: 1, rgba: vec![7, 15, 28, 255, 50, 100, 200, 255] },
            "Preview target".into(),
        );
        session.save(dir.to_str().unwrap().into()).unwrap();
        drop(session);
        let before = contents(&root.0);
        let mut search = FinderSearch::default();
        search.open(root.root(), 0);
        wait(&mut search, |s| s.status == Status::Ready);
        search.choose(0, false);
        let ctx = Context::default();
        let time = std::cell::Cell::new(0.0);
        let frame = |search: &mut FinderSearch, events| {
            time.set(time.get() + 1.0 / 60.0);
            let raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(760.0, 480.0))),
                events,
                time: Some(time.get()),
                ..Default::default()
            };
            let refresh = search.refresh;
            let mut output = ctx.clone().run_ui(raw, |ui| search.show(ui.ctx(), root.root(), refresh));
            let textures =
                output.textures_delta.set.values().flatten().filter(|delta| delta.image.size() == [2, 1]).count();
            output.textures_delta.clear();
            textures
        };

        // Pause the real preview worker at its first checkpoint, before
        // reading the original artwork. Release it while Cancel is held.
        let hold = |search: &mut FinderSearch| {
            let owner =
                Owner { generation: search.generation.unwrap(), revision: search.revision, ticket: search.ticket + 1 };
            let (entered, running) = std::sync::mpsc::channel();
            let (resume, release) = std::sync::mpsc::channel();
            let release = Mutex::new(release);
            let first = std::sync::atomic::AtomicBool::new(true);
            *search.worker.as_ref().unwrap().0.preview_checkpoint.lock().unwrap() = Some(Arc::new(move |actual| {
                if actual == owner && first.swap(false, std::sync::atomic::Ordering::Relaxed) {
                    entered.send(()).unwrap();
                    release.lock().unwrap().recv_timeout(Duration::from_secs(8)).unwrap();
                }
            }));
            search.request_preview();
            assert_eq!(search.pending, Some(owner));
            running.recv_timeout(Duration::from_secs(8)).expect("preview worker started");
            (owner, resume)
        };
        let complete = |search: &FinderSearch, owner| {
            let deadline = Instant::now() + Duration::from_secs(8);
            loop {
                {
                    let slots = search.worker.as_ref().unwrap().0.slots.lock().unwrap();
                    if let Some((actual, answer)) = &slots.completed {
                        assert_eq!(*actual, owner);
                        let Answer::Preview(Ok(pixels)) = answer else {
                            panic!("actual saved preview must be prepared");
                        };
                        assert_eq!(pixels.rgba, [7, 15, 28, 255, 50, 100, 200, 255]);
                        break;
                    }
                }
                assert!(Instant::now() < deadline, "actual preview completion did not arrive");
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        let button = |at, pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };

        for ready_before_press in [false, true] {
            let (owner, resume) = hold(&mut search);
            frame(&mut search, vec![]);
            frame(&mut search, vec![]);
            let cancel = search.preview_cancel_control.unwrap();
            let at = ctx.read_response(cancel).unwrap().rect.center();
            frame(&mut search, vec![egui::Event::PointerMoved(at)]);
            if ready_before_press {
                resume.send(()).unwrap();
                complete(&search, owner);
            }
            assert_eq!(frame(&mut search, vec![button(at, true)]), 0);
            assert!(ctx.read_response(cancel).unwrap().is_pointer_button_down_on());
            if !ready_before_press {
                resume.send(()).unwrap();
                complete(&search, owner);
            }
            // A real accepted worker response already sits in its slot.
            // Whether it arrived before the actual press or during the
            // hold, the pointer must not lose Cancel or upload that image.
            assert_eq!(frame(&mut search, vec![]), 0);
            assert_eq!(search.pending, Some(owner));
            assert!(search.preview_in_flight);
            assert_eq!(search.preview_cancel_control, Some(cancel));
            assert!(ctx.read_response(cancel).unwrap().is_pointer_button_down_on());
            assert!(search.preview_pixels.is_none() && search.preview_texture.is_none());
            assert_eq!(
                search.worker.as_ref().unwrap().0.slots.lock().unwrap().completed.as_ref().map(|(owner, _)| *owner),
                Some(owner)
            );
            assert_eq!(frame(&mut search, vec![button(at, false)]), 0);
            assert!(!search.preview_in_flight && search.pending.is_none());
            assert!(search.preview_pixels.is_none() && search.preview_texture.is_none());
            assert!(search.worker.as_ref().unwrap().0.slots.lock().unwrap().completed.is_none());
            assert_eq!(search.selected, Some(0));
        }

        // No Cancel press: the same actual worker result publishes normally.
        let (owner, resume) = hold(&mut search);
        resume.send(()).unwrap();
        complete(&search, owner);
        assert_eq!(frame(&mut search, vec![]), 1);
        assert_eq!(search.preview_texture.as_ref().unwrap().size(), [2, 1]);
        assert!(!search.preview_in_flight && search.pending.is_none());

        // Refresh still wins before any completed preview from the old
        // generation is adopted, including a result arriving after press.
        let old_index = search.index.as_ref().unwrap().clone();
        let (owner, resume) = hold(&mut search);
        frame(&mut search, vec![]);
        frame(&mut search, vec![]);
        let refresh = search.refresh_control.unwrap();
        let at = ctx.read_response(refresh).unwrap().rect.center();
        frame(&mut search, vec![egui::Event::PointerMoved(at)]);
        assert_eq!(frame(&mut search, vec![button(at, true)]), 0);
        assert!(ctx.read_response(refresh).unwrap().is_pointer_button_down_on());
        resume.send(()).unwrap();
        complete(&search, owner);
        assert_eq!(frame(&mut search, vec![button(at, false)]), 0);
        assert!(!old_index.is_current());
        assert!(search.preview_pixels.is_none() && search.preview_texture.is_none());
        assert!(!search.preview_in_flight);
        wait(&mut search, |s| s.status == Status::Ready);
        assert_eq!(search.rows.len(), 1);
        assert_eq!(contents(&root.0), before);
    }

    #[test]
    fn native_finder_ui_preview_exact_owner_controls_texture_and_cancellation() {
        let root = Scratch::new("public-preview");
        let dir = root.0.join("art");
        let session = menrva_core::CanvasSession::from_image(
            menrva_core::ThumbnailImage { width: 2, height: 1, rgba: vec![7, 15, 28, 255, 50, 100, 200, 255] },
            "Preview target".into(),
        );
        session.save(dir.to_str().unwrap().into()).unwrap();
        drop(session);
        root.artwork("other", "Other", 64);
        let before = contents(&root.0);
        let mut search = FinderSearch::default();
        search.open(root.root(), 0);
        search.query = "Preview target".into();
        search.query_changed();
        wait(&mut search, |s| s.status == Status::Ready);
        assert_eq!(search.rows.len(), 1);
        search.choose(0, false);
        search.request_preview();
        let stale = search.pending.unwrap();
        wait(&mut search, |s| s.preview_pixels.is_some());
        assert_eq!(search.preview_pixels.as_ref().unwrap().rgba, [7, 15, 28, 255, 50, 100, 200, 255]);
        let ctx = Context::default();
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(760.0, 480.0))),
            ..Default::default()
        };
        let mut output = ctx.clone().run_ui(raw, |ui| search.show(ui.ctx(), root.root(), 0));
        assert!(search.preview_pixels.is_none());
        assert_eq!(search.preview_texture.as_ref().unwrap().size(), [2, 1]);
        output.textures_delta.clear();
        search.request_preview();
        let cancelled = search.pending.unwrap();
        assert!(search.preview_texture.is_none());
        search.cancel_preview();
        search.accept(
            cancelled,
            Answer::Preview(Ok(FinderPublicPreview { width: 1, height: 1, rgba: vec![255, 0, 255, 255] })),
        );
        assert!(search.preview_pixels.is_none());
        search.query = "Other".into();
        search.query_changed();
        search.accept(
            stale,
            Answer::Preview(Ok(FinderPublicPreview { width: 1, height: 1, rgba: vec![255, 0, 255, 255] })),
        );
        wait(&mut search, |s| s.status == Status::Ready);
        assert!(search.preview_pixels.is_none() && search.preview_texture.is_none());
        search.choose(0, false);
        search.request_preview();
        wait(&mut search, |s| s.preview_error.is_some());
        assert!(search.preview_texture.is_none());
        assert_eq!(search.status, Status::Ready, "unsupported preview cannot hide useful search metadata");
        search.close();
        assert!(search.preview_pixels.is_none() && search.preview_texture.is_none());
        assert_eq!(contents(&root.0), before);
    }

    #[test]
    fn native_finder_explains_only_accepted_exclusive_saved_name_and_keeps_row_focus() {
        use egui::accesskit::{Action, ActionRequest, TreeId};
        let root = Scratch::new("saved-name-explanation");
        for (tag, raw, parent, widths) in [
            ("en", "Untitled Artwork", "Artwork collection", [16, 32, 48]),
            ("fr", "Création sans titre", "Création collection", [64, 80, 96]),
        ] {
            let generated = |dir: &str, width| {
                let path = root.artwork(dir, raw, width);
                fs::write(
                    path,
                    serde_json::to_vec(&serde_json::json!({
                        "name":raw, "generated_untitled_name":raw, "document":{"width":width,"height":32}
                    }))
                    .unwrap(),
                )
                .unwrap();
            };
            generated(&format!("{tag}-generated"), widths[0]);
            generated(&format!("{tag}-stack/leaf"), widths[1]);
            fs::write(
                root.0.join(format!("{tag}-stack/stack.json")),
                serde_json::to_vec(&serde_json::json!({"name": parent})).unwrap(),
            )
            .unwrap();
            root.artwork(&format!("{tag}-authored"), raw, widths[2]);
        }
        let before = contents(&root.0);
        let mut search = FinderSearch::default();
        search.open(root.root(), 0);
        wait(&mut search, |s| s.status == Status::Ready);
        let index = search.index.as_ref().unwrap().clone();
        let actual_display = index.rows().iter().find(|r| r.width == 16).unwrap().title.to_lowercase();
        // Use a real alternative saved title to the captured locale; do not
        // mutate process-global language just for this UI test. Core covers
        // both canonical-equivalent French and English saved-title locales.
        let (query, word, widths) = if actual_display.contains("artwork") {
            ("CRE\u{0301}ATION", "création", [64, 80, 96])
        } else {
            ("ARTWORK", "artwork", [16, 32, 48])
        };
        let ctx = Context::default();
        crate::look::install_fonts_now(&ctx);
        ctx.enable_accesskit();
        let mut sizes = std::collections::HashMap::new();
        let mut tick = 0.;
        let mut frame = |search: &mut FinderSearch, events| {
            tick += 1. / 60.;
            let mut output = ctx.clone().run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(760., 650.))),
                    events,
                    time: Some(tick),
                    ..Default::default()
                },
                |ui| search.show(ui.ctx(), root.root(), 0),
            );
            // The accepted badge can add glyphs to the atlas. Observe every
            // frame, including the frame whose shapes and labels we inspect.
            let uploads = std::mem::take(&mut output.textures_delta.set);
            let frees = std::mem::take(&mut output.textures_delta.free);
            assert!(output.textures_delta.is_empty());
            for (id, updates) in uploads {
                for update in updates {
                    let [w, h] = update.image.size();
                    if let Some([x, y]) = update.pos {
                        let [width, height] = sizes[&id];
                        assert!(x + w <= width && y + h <= height);
                    } else {
                        sizes.insert(id, [w, h]);
                    }
                }
            }
            for id in frees {
                assert!(sizes.remove(&id).is_some());
            }
            assert!(sizes.contains_key(&egui::TextureId::default()));
            output
        };
        for _ in 0..2 {
            frame(&mut search, vec![]);
        }
        assert_eq!(ctx.memory(|m| m.focused()), Some(query_id()));
        frame(&mut search, vec![egui::Event::Text(query.into())]);
        let query_owner =
            Owner { generation: search.generation.unwrap(), revision: search.revision, ticket: search.ticket };
        wait(&mut search, |s| s.status == Status::Ready);
        assert_eq!(search.rows, index.query(query, None, FinderSort::GalleryOrder).unwrap());
        assert_eq!(search.rows.len(), 3);
        let accepted = search.rows.clone();
        let output = frame(&mut search, vec![]);
        let access = output.platform_output.accesskit_update.as_ref().unwrap();
        fn badge(shape: &egui::Shape, rect: egui::Rect, note: &str) -> bool {
            match shape {
                egui::Shape::Text(text) => rect.contains(text.pos) && text.galley.text() == note,
                egui::Shape::Vec(all) => all.iter().any(|shape| badge(shape, rect, note)),
                _ => false,
            }
        }
        let note = trf("Matched saved name: {terms}", &[("terms", &word)]);
        let mut positive_at = None;
        for (at, &row_index) in accepted.iter().enumerate() {
            let row = &index.rows()[row_index];
            let owner = row_id(search.generation, search.revision, row_index);
            let response = ctx.read_response(owner).unwrap();
            assert_eq!(response.rect.height(), ROW_HEIGHT);
            let (_, node) = access.nodes.iter().find(|(id, _)| *id == owner.accesskit_id()).unwrap();
            let mut expected = format!("{} — {} × {}", row.title, row.width, row.height);
            if let Some(parent) = row.stack_title() {
                expected.push_str("   ·   ");
                expected.push_str(parent);
            }
            let terms = search.saved_name_matches.as_ref().and_then(|m| m.terms(&index, row_index));
            if row.width == widths[0] {
                positive_at = Some(at);
                assert_eq!(terms.unwrap().iter().collect::<Vec<_>>(), [word]);
                expected.push_str(" — ");
                expected.push_str(&note);
                assert!(
                    output.shapes.iter().any(|shape| badge(&shape.shape, response.rect, &note)),
                    "actual presented saved-name badge"
                );
            } else {
                assert!(widths[1..].contains(&row.width));
                assert!(terms.is_none(), "display or parent already supplied the normalized word");
                assert!(
                    !output.shapes.iter().any(|shape| badge(&shape.shape, response.rect, &note)),
                    "no misleading badge on a displayed or parent match"
                );
            }
            assert_eq!(node.label(), Some(expected.as_str()));
        }
        let at = positive_at.unwrap();
        let row_index = accepted[at];
        let id = row_id(search.generation, search.revision, row_index);
        frame(
            &mut search,
            vec![egui::Event::AccessKitActionRequest(ActionRequest {
                action: Action::Click,
                target_tree: TreeId::ROOT,
                target_node: id.accesskit_id(),
                data: None,
            })],
        );
        assert_eq!(search.selected, Some(at));
        assert_eq!(ctx.memory(|m| m.focused()), Some(query_id()));
        search.verify();
        wait(&mut search, |s| s.verification.is_some());
        assert_eq!(search.verification, Some(Ok(())));
        assert_eq!(search.rows, accepted);

        // An actual dimension change retires the accepted query witness.
        // A delayed real old-row answer cannot reattach its alias badge.
        let obsolete = index
            .query_filtered_with_saved_names_cancellable(query, None, None, FinderSort::GalleryOrder, || false)
            .unwrap();
        ctx.memory_mut(|m| m.request_focus(dimension_id(true)));
        frame(&mut search, vec![egui::Event::Text(widths[1].to_string())]);
        assert_eq!(search.status, Status::InvalidDimensions);
        assert!(search.saved_name_matches.is_none() && search.rows.is_empty());
        search.accept(query_owner, Answer::Rows(Ok(obsolete)));
        assert!(search.saved_name_matches.is_none() && search.rows.is_empty());
        ctx.memory_mut(|m| m.request_focus(dimension_id(false)));
        frame(&mut search, vec![egui::Event::Text("32".into())]);
        wait(&mut search, |s| s.status == Status::Ready);
        assert_eq!(search.rows.len(), 1);
        assert_eq!(index.rows()[search.rows[0]].width, widths[1]);
        assert!(search.saved_name_matches.is_none(), "remaining parent match has no alias-only word");
        assert_eq!(contents(&root.0), before);
    }

    #[test]
    fn native_finder_same_title_rows_keep_distinct_parent_suffix_and_exact_accessible_owner() {
        use egui::accesskit::{Action, ActionRequest, TreeId};
        let root = Scratch::new("same-name-stack-parent-detail");
        let common = "Archive of shared long collection notes ".repeat(24);
        let parents = [
            ("east", format!("{common}e\u{301} EAST")),
            ("west", format!("{common}e\u{301} WEST")),
            ("short", "Compact stack".to_owned()),
        ];
        for (directory, parent) in &parents {
            root.artwork(&format!("{directory}/painting"), "Study", 32);
            fs::write(
                root.0.join(directory).join("stack.json"),
                serde_json::to_vec(&serde_json::json!({"name": parent})).unwrap(),
            )
            .unwrap();
        }
        let before = contents(&root.0);
        let mut search = FinderSearch::default();
        search.open(root.root(), 0);
        wait(&mut search, |s| s.status == Status::Ready);
        assert_eq!(search.rows.len(), 3);
        let index = search.index.as_ref().unwrap().clone();
        let rows = search.rows.clone();
        let ctx = Context::default();
        crate::look::install_fonts_now(&ctx);
        ctx.enable_accesskit();
        let comparison_ctx = Context::default();
        crate::look::install_fonts_now(&comparison_ctx);
        let frame = |search: &mut FinderSearch, events, screen_width| {
            let raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(screen_width, 650.0))),
                events,
                ..Default::default()
            };
            ctx.clone().run_ui(raw, |ui| search.show(ui.ctx(), root.root(), 0))
        };
        let title_of = |at: usize| index.rows()[rows[at]].stack_title().unwrap();
        let east = rows.iter().position(|&i| index.rows()[i].stack_title().unwrap().ends_with("EAST")).unwrap();
        let west = rows.iter().position(|&i| index.rows()[i].stack_title().unwrap().ends_with("WEST")).unwrap();
        let short = rows.iter().position(|&i| index.rows()[i].stack_title() == Some("Compact stack")).unwrap();
        let id = |s: &FinderSearch, at| row_id(s.generation, s.revision, rows[at]);
        // Read the actual characters in the painted galley's visible row,
        // not its original LayoutJob string (which includes elided text).
        fn detail_galley(shape: &egui::Shape, at: egui::Pos2) -> Option<&egui::Galley> {
            match shape {
                egui::Shape::Text(text) if text.pos == at => Some(&text.galley),
                egui::Shape::Vec(all) => all.iter().find_map(|shape| detail_galley(shape, at)),
                _ => None,
            }
        }
        for screen_width in [480.0, 760.0] {
            for _ in 0..2 {
                frame(&mut search, vec![], screen_width).textures_delta.clear();
            }
            let mut output = frame(&mut search, vec![], screen_width);
            let access = output.platform_output.accesskit_update.as_ref().unwrap();
            let mut shown = Vec::new();
            for at in 0..rows.len() {
                let owner = id(&search, at);
                let rect = ctx.read_response(owner).unwrap().rect;
                assert_eq!(rect.height(), ROW_HEIGHT);
                let position = egui::pos2(rect.left() + 8.0, rect.top() + DETAIL_TOP);
                let galley = output
                    .shapes
                    .iter()
                    .find_map(|shape| detail_galley(&shape.shape, position))
                    .expect("visible detail");
                assert_eq!(galley.rows.len(), 1);
                assert!(!galley.elided);
                assert!(galley.size().x <= rect.width() - 16.0);
                shown.push(galley.rows[0].row.text());
                let (_, node) = access.nodes.iter().find(|(node, _)| *node == owner.accesskit_id()).unwrap();
                let expected = format!("Study — 32 × 32   ·   {}", title_of(at));
                assert_eq!(node.label(), Some(expected.as_str()));
                assert_eq!(node.role(), egui::accesskit::Role::Button);
            }
            for (at, last) in [(east, "EAST"), (west, "WEST")] {
                let tail = shown[at].strip_prefix("32 × 32   ·   …").unwrap();
                assert!(tail.ends_with(last), "parent's identifying end is visible: {tail}");
                let parent = title_of(at);
                assert!(parent.ends_with(tail));
                let start = parent.len() - tail.len();
                assert!(parent.grapheme_indices(true).any(|(index, _)| index == start));
            }
            assert_ne!(shown[east], shown[west]);
            assert_eq!(shown[short], "32 × 32   ·   Compact stack");
            // Measure the literal former end-eliding detail at the actual
            // row's same font, width and density. Its visible parent text
            // really did collide despite the two distinct immutable titles.
            let room = ctx.read_response(id(&search, east)).unwrap().rect.width() - 16.0;
            let mut former = Vec::new();
            let raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(screen_width, 650.0))),
                ..Default::default()
            };
            let mut comparison = comparison_ctx.clone().run_ui(raw, |ui| {
                former.clear();
                for at in [east, west] {
                    let full = format!("32 × 32   ·   {}", title_of(at));
                    let old = super::super::one_line(
                        ui,
                        &full,
                        DETAIL_SIZE,
                        crate::look::Weight::Regular,
                        ui.visuals().text_color(),
                        room,
                    );
                    let crate::look::TextLayout::Galley(old) = old else { panic!("ordinary font path") };
                    assert!(old.elided);
                    former.push(old.rows[0].row.text());
                }
            });
            comparison.textures_delta.clear();
            assert_eq!(former.len(), 2);
            assert_eq!(former[0], former[1]);
            output.textures_delta.clear();
        }

        // A narrow actual row that only has room for the last combining
        // sequence must keep it whole; an infinitely small room falls back
        // to the normal one-line geometry with the full tooltip available.
        // Also exercise the same native shaped path used for non-Latin
        // captions instead of assuming egui glyph widths describe it.
        let mut exact = comparison_ctx.clone().run_ui(egui::RawInput::default(), |ui| {
            let ink = ui.visuals().text_color();
            let dimensions = "32 × 32";
            let parent = format!("{}e\u{301}", "Long parent ".repeat(40));
            let full = format!("{dimensions}   ·   {parent}");
            let last = format!("{dimensions}   ·   …e\u{301}");
            let room = super::super::one_line(ui, &last, DETAIL_SIZE, crate::look::Weight::Regular, ink, f32::INFINITY)
                .size()
                .x;
            let (layout, shortened) = row_detail_layout(ui, &full, dimensions, Some(&parent), ink, room);
            assert!(shortened && layout.size().x <= room);
            let crate::look::TextLayout::Galley(layout) = layout else { panic!("ordinary font path") };
            assert!(layout.text().ends_with("e\u{301}"));
            let suffix = layout.text().strip_prefix("32 × 32   ·   …").unwrap();
            assert!(parent.ends_with(suffix));
            assert!(parent.grapheme_indices(true).any(|(at, _)| at == parent.len() - suffix.len()));
            let (_, shortened) = row_detail_layout(ui, &full, dimensions, Some(&parent), ink, 1.0);
            assert!(shortened);

            let parent = format!("{}خاتمة", "مجموعة طويلة ".repeat(40));
            let full = format!("{dimensions}   ·   {parent}");
            let (layout, shortened) = row_detail_layout(ui, &full, dimensions, Some(&parent), ink, 320.0);
            assert!(shortened && layout.size().x <= 320.0);
            assert!(matches!(&layout, crate::look::TextLayout::Shaped { .. }));
            let full_job =
                super::super::one_line_job(&full, DETAIL_SIZE, crate::look::Weight::Regular, ink, f32::INFINITY);
            assert_eq!(
                crate::look::native_text_fits(ui.painter(), &full_job, 320.0, ROW_HEIGHT - DETAIL_TOP),
                Some(false)
            );
            let caption = match layout {
                crate::look::TextLayout::Galley(galley) => galley.text().to_owned(),
                crate::look::TextLayout::Shaped { texture, .. } => {
                    let (words, ink) = crate::look::shaped_words(texture.id()).unwrap();
                    assert!(ink.is_positive());
                    assert!(texture.size().into_iter().all(|side| side <= ui.ctx().input(|i| i.max_texture_side)));
                    words
                }
            };
            let caption_job =
                super::super::one_line_job(&caption, DETAIL_SIZE, crate::look::Weight::Regular, ink, f32::INFINITY);
            assert_eq!(
                crate::look::native_text_fits(ui.painter(), &caption_job, 320.0, ROW_HEIGHT - DETAIL_TOP),
                Some(true)
            );
            let suffix = caption.strip_prefix("32 × 32   ·   …").unwrap();
            assert!(suffix.ends_with("خاتمة") && parent.ends_with(suffix));
            assert!(parent.grapheme_indices(true).any(|(at, _)| at == parent.len() - suffix.len()));
        });
        exact.textures_delta.clear();

        // Both visible rows still own their real indexed identities. An
        // accessible activation must choose the corresponding parent,
        // without introducing a new identity/open path or changing order.
        for at in [east, west] {
            let target_node = id(&search, at).accesskit_id();
            let mut output = frame(
                &mut search,
                vec![egui::Event::AccessKitActionRequest(ActionRequest {
                    action: Action::Click,
                    target_tree: TreeId::ROOT,
                    target_node,
                    data: None,
                })],
                760.0,
            );
            output.textures_delta.clear();
            assert_eq!(search.selected, Some(at));
            assert_eq!(search.index.as_ref().unwrap().rows()[search.rows[at]].stack_title(), Some(title_of(at)));
            search.verify();
            wait(&mut search, |s| s.verification.is_some());
            assert_eq!(search.verification, Some(Ok(())));
        }
        assert_eq!(search.rows, rows);
        assert_eq!(index.query("EAST", None, FinderSort::GalleryOrder).unwrap(), [rows[east]]);
        assert_eq!(index.query("WEST", None, FinderSort::GalleryOrder).unwrap(), [rows[west]]);
        assert_eq!(contents(&root.0), before);
    }

    #[test]
    fn native_finder_page_keys_use_actual_viewport_not_overscan_and_keep_owned_verify() {
        let root = Scratch::new("page-keys");
        for n in 0..18 {
            root.artwork(&format!("art-{n:03}"), &format!("Title {n:03}"), 32);
        }
        let before = contents(&root.0);
        let mut search = FinderSearch::default();
        search.open(root.root(), 0);
        search.sort = FinderSort::Title;
        wait(&mut search, |s| s.status == Status::Ready);
        assert_eq!(search.rows.len(), 18);
        let ctx = Context::default();
        let time = std::cell::Cell::new(0.0);
        let frame = |search: &mut FinderSearch, height: f32, events| {
            time.set(time.get() + 1. / 60.);
            let mut output = ctx.clone().run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(760., height))),
                    events,
                    time: Some(time.get()),
                    ..Default::default()
                },
                |ui| search.show(ui.ctx(), root.root(), 0),
            );
            output.textures_delta.clear();
        };
        let key = |key| {
            [true, false]
                .into_iter()
                .map(|pressed| egui::Event::Key {
                    key,
                    physical_key: Some(key),
                    pressed,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                })
                .collect::<Vec<_>>()
        };
        // Calibrate only the outer window height: retain the real Finder
        // header, measured ScrollArea inner_rect, and actual native row pitch.
        let mut height = 480.;
        for _ in 0..4 {
            frame(&mut search, height, vec![]);
            height += 186. - search.rows_viewport.unwrap().height;
        }
        frame(&mut search, height, vec![]);
        let viewport = search.rows_viewport.unwrap();
        assert!((viewport.height - 186.).abs() < 0.01, "actual inner viewport {}", viewport.height);
        assert_eq!(viewport.gap, 3.);
        assert_eq!(viewport.page_rows(), 4);
        assert_eq!(search.visible_rows, 0..5, "fifth laid-out row is overscan, not a fifth complete row");
        assert_eq!(search.drawn_rows, 5);
        assert!(search.selected.is_none());
        assert_eq!(ctx.memory(|m| m.focused()), Some(query_id()));

        // Initial selection follows the existing arrow admission. The next
        // PageDown must scroll to row four even though overscan already drew it.
        frame(&mut search, height, key(Key::PageDown));
        assert_eq!(search.selected, Some(0));
        frame(&mut search, height, key(Key::PageDown));
        assert_eq!(search.selected, Some(4));
        assert_eq!(search.visible_rows.start, 4, "actual explicit reveal, not just membership in the overscan range");
        assert_eq!(search.drawn_rows, 5);
        frame(&mut search, height, key(Key::PageDown));
        assert_eq!(search.selected, Some(8));
        assert_eq!(search.visible_rows.start, 8);
        frame(&mut search, height, key(Key::PageUp));
        assert_eq!(search.selected, Some(4));
        assert_eq!(search.visible_rows.start, 4);
        frame(&mut search, height, key(Key::PageUp));
        assert_eq!(search.selected, Some(0));
        frame(&mut search, height, key(Key::PageUp));
        assert_eq!(search.selected, Some(0), "first-row clamp");
        for at in [4, 8, 12, 16, 17, 17] {
            frame(&mut search, height, key(Key::PageDown));
            assert_eq!(search.selected, Some(at), "last-row clamp");
        }
        for at in [13, 9, 5, 1, 0] {
            frame(&mut search, height, key(Key::PageUp));
            assert_eq!(search.selected, Some(at));
        }

        let ticket = search.ticket;
        let mut events = key(Key::PageDown);
        events.extend(key(Key::Enter));
        frame(&mut search, height, events);
        assert_eq!(search.selected, Some(4));
        assert_eq!(search.index.as_ref().unwrap().rows()[search.rows[4]].title, "Title 004");
        assert_eq!(search.ticket, ticket + 1, "one actual Verify for the new selection");
        wait(&mut search, |s| s.verification.is_some());
        assert_eq!(search.verification, Some(Ok(())));
        assert_eq!(ctx.memory(|m| m.focused()), Some(query_id()));

        // Numeric editors own their native keys without moving or verifying
        // an artwork. Return to the query, then edit+page+Enter in one pass:
        // exactly the new query is queued, never a previous-row Verify.
        let ticket = search.ticket;
        let revision = search.revision;
        ctx.memory_mut(|m| m.request_focus(dimension_id(true)));
        for page in [Key::PageDown, Key::PageUp] {
            frame(&mut search, height, key(page));
            assert_eq!(ctx.memory(|m| m.focused()), Some(dimension_id(true)));
            assert_eq!(search.selected, Some(4));
            assert_eq!(search.ticket, ticket);
            assert_eq!(search.revision, revision);
            assert!(search.width.is_empty() && search.height.is_empty());
        }
        ctx.memory_mut(|m| m.request_focus(query_id()));
        let mut events = key(Key::PageDown);
        events.extend(key(Key::Enter));
        events.push(egui::Event::Text("Not present".into()));
        frame(&mut search, height, events);
        assert_eq!(search.committed_query(), "Not present");
        assert_eq!(search.revision, revision + 1);
        assert_eq!(search.ticket, ticket + 1);
        assert!(search.selected.is_none() && search.verification.is_none());
        wait(&mut search, |s| s.status == Status::Ready);
        assert!(search.rows.is_empty());
        assert_eq!(contents(&root.0), before);
    }

    #[test]
    fn native_finder_ui_virtualizes_real_rows_and_keyboard_reveals_a_later_selection() {
        let root = Scratch::new("virtual");
        for n in 0..160 {
            root.artwork(&format!("art-{n:03}"), &format!("Title {n:03}"), 32);
        }
        let before = contents(&root.0);
        let mut search = FinderSearch::default();
        search.open(root.root(), 7);
        search.sort = FinderSort::Title;
        wait(&mut search, |s| s.status == Status::Ready);
        assert_eq!(search.rows.len(), 160);

        let ctx = Context::default();
        let frame = |search: &mut FinderSearch, events| {
            let raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(760.0, 480.0))),
                events,
                ..Default::default()
            };
            let mut output = ctx.clone().run_ui(raw, |ui| search.show(ui.ctx(), root.root(), 7));
            output.textures_delta.clear();
        };
        frame(&mut search, vec![]);
        frame(&mut search, vec![]);
        assert!(search.drawn_rows > 0 && search.drawn_rows < 20, "{}", search.drawn_rows);
        search.choose(120, true);
        frame(&mut search, vec![]);
        let down = egui::Event::Key {
            key: Key::ArrowDown,
            physical_key: Some(Key::ArrowDown),
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        ctx.memory_mut(|m| m.request_focus(query_id()));
        frame(&mut search, vec![down]);
        assert_eq!(search.selected, Some(121));
        assert!(search.drawn_rows > 0 && search.drawn_rows < 20);
        assert_eq!(contents(&root.0), before);
    }
}
