//! The device's queue as wgpu's, with what each thread sends on it counted: a submission, a write to
//! a buffer or a texture (each records the GPU's commands, barriers among them, on the thread that
//! makes it), a frame shown. The app's own thread is to send nothing: its touches hand their work to
//! the frames, which the render thread draws (see `touch/mail.rs` in the core). A driver crashed in
//! a barrier recorded as a touch's call laid a heavy stroke whole on that thread.
//!
//! It also keeps the GPU from falling far behind what is sent to it (see [`MOST_IN_FLIGHT`]).

use std::cell::Cell;
use std::collections::VecDeque;
use std::panic::Location;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

thread_local! {
    /// What this thread has sent to any GPU so far (see [`work_sent_here`]).
    // (already const: clippy 1.99 asks for it again when built for Android)
    #[allow(clippy::missing_const_for_thread_local)]
    static SENT_HERE: Cell<u64> = const { Cell::new(0) };
}

thread_local! {
    /// Whether this thread is kept from waiting for the GPU (see [`waits_for_none`]), and since how
    /// many submissions of its own.
    #[allow(clippy::missing_const_for_thread_local)]
    static WAITS_FOR_NONE: Cell<Option<u64>> = const { Cell::new(None) };
}

/// This thread kept from waiting for the GPU (see [`waits_for_none`]).
#[must_use]
pub struct WaitsForNone(Option<u64>);

/// Keeps this thread from waiting for the GPU to get through work sent before, until what is returned
/// goes: for work sent with the canvas held, the touches waiting behind it (a frame's, a save's share).
/// A share begun with the GPU far behind waited for that up to two seconds, a piece of it sending more
/// than the queue had room for. Whoever took it waits once the canvas is let go
/// ([`Queue::within_most`]).
///
/// What it adds to what is on its way to a GPU however far behind: the submissions of one hold, whose
/// strokes end at as many as [`MOST_IN_FLIGHT`] (see [`sent_its_most`]) or once its rule's lists come
/// to 32 MB, so these stay within the 64 MB they were waited for at; and upload buffers made rather
/// than waited for only within the 96 MB that are kept (past them it waits all the same).
pub fn waits_for_none() -> WaitsForNone {
    let was = WAITS_FOR_NONE.get();
    WAITS_FOR_NONE.set(was.or_else(|| Some(crate::work_here().submissions)));
    WaitsForNone(was)
}

/// Whether this thread is to wait for none of the GPU's work now.
pub(crate) fn waits_none() -> bool {
    WAITS_FOR_NONE.get().is_some()
}

/// Whether this thread, waiting for none, has sent as much as it may before it waits: no more is
/// begun then.
pub(crate) fn sent_its_most() -> bool {
    WAITS_FOR_NONE.get().is_some_and(|from| crate::work_here().submissions.wrapping_sub(from) >= MOST_IN_FLIGHT as u64)
}

impl Drop for WaitsForNone {
    fn drop(&mut self) {
        WAITS_FOR_NONE.set(self.0);
    }
}

fn sent_here() {
    SENT_HERE.with(|sent| sent.set(sent.get().wrapping_add(1)));
}

/// The steps [`Steps`] keeps, at most.
const STEPS_KEPT: usize = 32;

/// A step sent: when, what, and where in the code.
#[derive(Debug)]
struct Step {
    at: Instant,
    what: &'static str,
    from: &'static Location<'static>,
}

/// The last steps sent to a device's GPU (submissions, writes, frames shown) and the app's own marks
/// among them (a canvas made: see [`Queue::note_step`]), each with when and where in the code it was
/// sent, newest last, kept for the log of the device lost (see [`Steps::said`]): a Galaxy Tab S9
/// FE's and a Tab S10 Lite's Mali lost its Vulkan device 50 to 350 ms after a canvas was made, the
/// log saying nothing of what had been sent meanwhile (#592).
#[derive(Clone, Debug, Default)]
pub(crate) struct Steps(Arc<Mutex<VecDeque<Step>>>);

impl Steps {
    fn add(&self, what: &'static str, from: &'static Location<'static>) {
        let mut steps = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if steps.len() >= STEPS_KEPT {
            steps.pop_front();
        }
        steps.push_back(Step { at: Instant::now(), what, from });
    }

    /// The steps kept, as the log says them, oldest first: each its time before `at` (a device
    /// lost), what it was and where in the code ("12 ms before: submit canvas.rs:5021"); steps after
    /// `at` are said after it.
    pub(crate) fn said(&self, at: Instant) -> String {
        let steps = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let said: Vec<String> = steps
            .iter()
            .map(|s| {
                let file = s.from.file().rsplit(['/', '\\']).next().unwrap_or_default();
                let when = match at.checked_duration_since(s.at) {
                    Some(before) => format!("{:.0} ms before", before.as_secs_f64() * 1e3),
                    None => format!("{:.0} ms after", s.at.duration_since(at).as_secs_f64() * 1e3),
                };
                format!("{when}: {} {file}:{}", s.what, s.from.line())
            })
            .collect();
        if said.is_empty() { "none".to_owned() } else { said.join("; ") }
    }
}

/// How many times this thread has sent work to a GPU so far: submissions, writes to buffers and
/// textures, frames shown. Two looks around a call tell whether it sent any (for tests).
pub fn work_sent_here() -> u64 {
    SENT_HERE.with(Cell::get)
}

/// The most submissions the GPU is let fall behind by: one sent past them first waits for all but
/// the newest half of them. wgpu gives each submission a command pool (two with the queue's own
/// writes) and keeps every pool it ever needed at once, for the device's life, and a tablet's
/// Vulkan driver (Adreno 750) keeps in each what the most work recorded in it took (see the
/// canvas's `STROKES_AT_ONCE`). Unbounded, the pools grew with the pieces a burst sent ahead of the
/// GPU: a vector layer of 384 strokes laid again thirty times, four strokes a piece, left 58 pools
/// holding 10,400 of the driver's mappings; held to this, 46 and 8,400, however long the burst.
/// Frames and strokes send a few submissions at a time and never come near it.
const MOST_IN_FLIGHT: usize = 32;

/// The longest a submission waits for those before it (see [`MOST_IN_FLIGHT`]): past that the GPU
/// is let fall further behind (a long piece of work, or a hung driver) rather than hold the app.
const IN_FLIGHT_WAIT_MOST: Duration = Duration::from_secs(2);

// Optional per-thread timings for separating driver/queue work from CPU
// rendering and canvas lock holds. No clock, allocation, TLS access or log
// when disabled. Different stages deliberately include nested calls:
// throttle wall includes throttle polls/sleeps, and seen-idle wall includes
// whatever its implementation actually invokes; their totals are not additive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FlightProbeKind {
    NativeSubmit,
    ModelQueue,
    ClearSubmit,
    PublishBook,
    MarkerRegister,
    ThrottleWall,
    ThrottlePoll,
    SeenIdleWall,
    GeneralWait,
    GeneralPoll,
    CompletionRegister,
    PacedWall,
    PacedPoll,
}

// Preserve all prior stage-aggregated rows and add independent bounded
// caller attribution only for raw submits. A long-lived thread with new
// sites beyond the cap reports them in one overflow row per guard state.
const FLIGHT_SUBMIT_SITE_MAX: usize = 48;
type FlightSite = (&'static str, u32, u32);

#[derive(Debug, Default)]
struct ClearShape {
    buffers: u64,
    parts: u64,
    max_buffers: u64,
    max_parts: u64,
}

impl ClearShape {
    fn record(&mut self, buffers: usize, parts: usize) {
        let buffers = u64::try_from(buffers).unwrap_or(u64::MAX);
        let parts = u64::try_from(parts).unwrap_or(u64::MAX);
        self.buffers = self.buffers.saturating_add(buffers);
        self.parts = self.parts.saturating_add(parts);
        self.max_buffers = self.max_buffers.max(buffers);
        self.max_parts = self.max_parts.max(parts);
    }
}

#[derive(Debug)]
struct FlightProbeRow {
    kind: FlightProbeKind,
    guarded: bool,
    site: Option<FlightSite>,
    calls: u64,
    total_us: u64,
    max_us: u64,
    long: u64,
    max_at: &'static Location<'static>,
    clear: ClearShape,
}

impl FlightProbeRow {
    fn new(kind: FlightProbeKind, guarded: bool, site: Option<FlightSite>, at: &'static Location<'static>) -> Self {
        Self {
            kind,
            guarded,
            site,
            calls: 0,
            total_us: 0,
            max_us: 0,
            long: 0,
            max_at: at,
            clear: ClearShape::default(),
        }
    }

    fn observe(&mut self, us: u64, at: &'static Location<'static>, clear_shape: Option<(usize, usize)>) {
        self.calls = self.calls.saturating_add(1);
        self.total_us = self.total_us.saturating_add(us);
        self.long = self.long.saturating_add(u64::from(us >= 5000));
        if us > self.max_us {
            self.max_us = us;
            self.max_at = at;
        }
        if let Some((buffers, parts)) = clear_shape {
            self.clear.record(buffers, parts);
        }
    }
}

// Longest render_piece inside render_share on this thread, through pack_history.
// Guarded native submit time is nested in these phases. Never add it to them.
struct ShareTiming {
    wall: Duration,
    prepare: Duration,
    ops: Duration,
    finish: Duration,
    native_us: u64,
    work: crate::WorkHere,
}

/// Render-thread diagnostics only. The same clock as the caller's frame and lock samples.
#[doc(hidden)]
pub struct DrawSubmit {
    pub at: &'static Location<'static>,
    pub guarded: bool,
    pub begin: Instant,
    pub end: Instant,
    pub finish: Option<(Instant, Instant)>,
}

#[doc(hidden)]
pub struct DrawSubmits {
    pub thread: std::thread::ThreadId,
    pub entries: Vec<DrawSubmit>,
    pub dropped: usize,
    pub invalid: bool,
}

impl DrawSubmits {
    const LIMIT: usize = 8192;

    /// Called once on a fresh thread. An already active book cannot be borrowed by another run.
    pub fn capture(run: impl FnOnce()) -> Option<Self> {
        let armed = flight_enabled()
            && FLIGHT_PROBE_BOOK.with_borrow_mut(|slot| {
                if let Some(book) = slot.as_mut() {
                    // Discard an outer capture before any nested work can be attributed to it.
                    book.draw = None;
                    return false;
                }
                let t = std::thread::current();
                let mut book = FlightProbeBook::new(format!("{} {:?}", t.name().unwrap_or("unnamed"), t.id()));
                book.draw = Some(Self {
                    thread: t.id(),
                    entries: Vec::with_capacity(Self::LIMIT),
                    dropped: 0,
                    invalid: false,
                });
                *slot = Some(book);
                true
            });
        if !armed {
            run();
            return None;
        }
        // The outer TLS borrow ends before run. The only owner is this fresh thread.
        struct Armed;
        impl Drop for Armed {
            fn drop(&mut self) {
                let _ = FLIGHT_PROBE_BOOK.try_with(|slot| {
                    if let Some(book) = slot.borrow_mut().as_mut() {
                        book.draw = None;
                    }
                });
            }
        }
        let _armed = Armed;
        run();
        FLIGHT_PROBE_BOOK.with_borrow_mut(|slot| slot.as_mut()?.draw.take())
    }

    fn note(&mut self, at: &'static Location<'static>, guarded: bool, begin: Instant, elapsed: Duration) {
        if self.entries.len() >= Self::LIMIT {
            self.dropped = self.dropped.saturating_add(1);
            return;
        }
        let Some(end) = begin.checked_add(elapsed) else {
            self.invalid = true;
            return;
        };
        if end <= begin || self.entries.last().is_some_and(|prev| prev.end > begin) {
            self.invalid = true;
        }
        self.entries.push(DrawSubmit { at, guarded, begin, end, finish: None });
    }
}

struct FlightProbeBook {
    draw: Option<DrawSubmits>,
    longest_share: Option<ShareTiming>,
    thread: String,
    rows: Vec<FlightProbeRow>,
    native_sites: Vec<FlightProbeRow>,
}

impl FlightProbeBook {
    fn new(thread: String) -> Self {
        Self { thread, rows: Vec::new(), native_sites: Vec::new(), longest_share: None, draw: None }
    }

    fn read_native_totals(&self) -> [(u64, u64); READ_NATIVE_STAGES.len()] {
        READ_NATIVE_STAGES.map(|kind| {
            self.rows.iter().filter(|row| row.kind == kind).fold((0u64, 0u64), |(calls, us), row| {
                (calls.saturating_add(row.calls), us.saturating_add(row.total_us))
            })
        })
    }

    fn guarded_submit_us(&self) -> u64 {
        self.rows.iter().find(|r| r.guarded && r.kind == FlightProbeKind::NativeSubmit).map_or(0, |r| r.total_us)
    }

    fn record(
        &mut self,
        kind: FlightProbeKind,
        guarded: bool,
        elapsed: Duration,
        at: &'static Location<'static>,
        clear_shape: Option<(usize, usize)>,
    ) {
        let us = u64::try_from(elapsed.as_micros()).unwrap_or(u64::MAX);
        // At most two rows per finite stage, regardless of thread life.
        Self::record_row(&mut self.rows, kind, guarded, None, us, at, clear_shape);
        if kind == FlightProbeKind::NativeSubmit {
            self.record_native_site(guarded, (at.file(), at.line(), at.column()), us, at);
        }
    }

    fn record_native_site(&mut self, guarded: bool, candidate: FlightSite, us: u64, at: &'static Location<'static>) {
        // Count actual attributed (caller, guard) rows globally. Existing
        // sites continue to accrue their own counts after the cap.
        let site = if self.native_sites.iter().any(|r| r.guarded == guarded && r.site == Some(candidate))
            || self.native_sites.iter().filter(|r| r.site.is_some()).count() < FLIGHT_SUBMIT_SITE_MAX
        {
            Some(candidate)
        } else {
            None
        };
        Self::record_row(&mut self.native_sites, FlightProbeKind::NativeSubmit, guarded, site, us, at, None);
    }

    fn record_row(
        rows: &mut Vec<FlightProbeRow>,
        kind: FlightProbeKind,
        guarded: bool,
        site: Option<FlightSite>,
        us: u64,
        at: &'static Location<'static>,
        clear_shape: Option<(usize, usize)>,
    ) {
        if let Some(row) = rows.iter_mut().find(|row| row.kind == kind && row.guarded == guarded && row.site == site) {
            row.observe(us, at, clear_shape);
        } else {
            let mut row = FlightProbeRow::new(kind, guarded, site, at);
            row.observe(us, at, clear_shape);
            rows.push(row);
        }
    }
}

impl Drop for FlightProbeBook {
    fn drop(&mut self) {
        use std::fmt::Write as _;
        use std::io::Write as _;
        let mut message = String::new();
        for row in &self.rows {
            let _ = writeln!(
                message,
                "FLIGHT TRACE {} guarded={} {:?}: calls={} total_ms={:.3} max_ms={:.3} jobs_ge_5ms={} max_at={}:{}",
                self.thread,
                row.guarded,
                row.kind,
                row.calls,
                row.total_us as f64 / 1000.0,
                row.max_us as f64 / 1000.0,
                row.long,
                row.max_at.file(),
                row.max_at.line()
            );
            if row.kind == FlightProbeKind::ClearSubmit {
                // Requested protective clear submission shape, not a
                // hardware completion receipt. This span includes the
                // native submit and its wrapper; do not add stage times.
                let _ = writeln!(
                    message,
                    "FLIGHT CLEAR SHAPE {} guarded={} calls={} buffers={} parts={} max_buffers={} max_parts={}",
                    self.thread,
                    row.guarded,
                    row.calls,
                    row.clear.buffers,
                    row.clear.parts,
                    row.clear.max_buffers,
                    row.clear.max_parts
                );
            }
        }
        if let Some(s) = &self.longest_share {
            // Same thread as the adjacent rows in this one locked write. Only numerical fields here.
            let _ = writeln!(
                message,
                "FLIGHT SHARE wall_ns={} prepare_ns={} ops_ns={} finish_ns={} guarded_native_us={} \
                 submissions={} passes={} stamps={} model_ms={} waits={} waited_ms={}",
                s.wall.as_nanos(),
                s.prepare.as_nanos(),
                s.ops.as_nanos(),
                s.finish.as_nanos(),
                s.native_us,
                s.work.submissions,
                s.work.passes,
                s.work.stamps,
                s.work.gpu_ms,
                s.work.waits,
                s.work.waited_ms
            );
        }
        for row in &self.native_sites {
            let site = row.site.map_or_else(|| "other".to_owned(), |(f, l, c)| format!("{f}:{l}:{c}"));
            let _ = writeln!(
                message,
                "FLIGHT SUBMIT SITE {} guarded={} source={} calls={} total_ms={:.3} max_ms={:.3} jobs_ge_5ms={}",
                self.thread,
                row.guarded,
                site,
                row.calls,
                row.total_us as f64 / 1000.0,
                row.max_us as f64 / 1000.0,
                row.long
            );
        }
        let _ = std::io::stderr().lock().write_all(message.as_bytes());
    }
}

thread_local! {
    static FLIGHT_PROBE_BOOK: std::cell::RefCell<Option<FlightProbeBook>> = const { std::cell::RefCell::new(None) };
}

// A separate numeric-only observer: readback stages never enter the generic
// flight book or create a thread label or source-location row.
#[derive(Clone, Copy, Debug)]
pub(crate) enum ReadStage {
    Layer,
    Buffer,
    Allocate,
    Encode,
    Submit,
    Scope,
    Map,
}

const READ_STAGES: [ReadStage; 7] = [
    ReadStage::Layer,
    ReadStage::Buffer,
    ReadStage::Allocate,
    ReadStage::Encode,
    ReadStage::Submit,
    ReadStage::Scope,
    ReadStage::Map,
];
const READ_NATIVE_STAGES: [FlightProbeKind; 5] = [
    FlightProbeKind::NativeSubmit,
    FlightProbeKind::ModelQueue,
    FlightProbeKind::PublishBook,
    FlightProbeKind::MarkerRegister,
    FlightProbeKind::ThrottleWall,
];
type ReadTotals = [(u64, u64); READ_STAGES.len()];
type ReadNativeTotals = [(u64, u64); READ_NATIVE_STAGES.len()];

struct ReadLot {
    prior: Duration,
    body: Duration,
    candidates: usize,
    reads: usize,
    totals: ReadTotals,
    native: ReadNativeTotals,
}

struct ReadLotBook {
    active: Option<ReadTotals>,
    longest: Option<ReadLot>,
}

impl Drop for ReadLotBook {
    fn drop(&mut self) {
        use std::fmt::Write as _;
        use std::io::Write as _;
        let Some(lot) = &self.longest else { return };
        let mut message = format!(
            "FLIGHT READ LOT prior_ns={} body_ns={} candidates={} reads={}",
            lot.prior.as_nanos(),
            lot.body.as_nanos(),
            lot.candidates,
            lot.reads
        );
        for (kind, (calls, us)) in READ_STAGES.into_iter().zip(lot.totals) {
            let _ = write!(message, " Read{kind:?}={calls}/{us}");
        }
        for (kind, (calls, us)) in READ_NATIVE_STAGES.into_iter().zip(lot.native) {
            let _ = write!(message, " {kind:?}={calls}/{us}");
        }
        message.push('\n');
        let _ = std::io::stderr().lock().write_all(message.as_bytes());
    }
}

thread_local! {
    static READ_LOT_BOOK: std::cell::RefCell<ReadLotBook> = const {
        std::cell::RefCell::new(ReadLotBook { active: None, longest: None })
    };
}

fn native_read_totals() -> Option<ReadNativeTotals> {
    // Read only the existing generic book, never create it for this observer.
    FLIGHT_PROBE_BOOK
        .try_with(|slot| {
            let slot = slot.try_borrow().ok()?;
            Some(slot.as_ref().map_or([(0, 0); READ_NATIVE_STAGES.len()], FlightProbeBook::read_native_totals))
        })
        .ok()?
}

pub(crate) struct ReadStageProbe {
    kind: ReadStage,
    began: Option<Instant>,
    _thread: std::marker::PhantomData<std::rc::Rc<()>>,
}

pub(crate) fn read_stage(kind: ReadStage) -> ReadStageProbe {
    let active = flight_enabled()
        && READ_LOT_BOOK.try_with(|slot| slot.try_borrow().is_ok_and(|book| book.active.is_some())).unwrap_or(false);
    ReadStageProbe { kind, began: active.then(Instant::now), _thread: std::marker::PhantomData }
}

impl Drop for ReadStageProbe {
    fn drop(&mut self) {
        let Some(began) = self.began else { return };
        let us = u64::try_from(began.elapsed().as_micros()).unwrap_or(u64::MAX);
        let _ = READ_LOT_BOOK.try_with(|slot| {
            let Ok(mut book) = slot.try_borrow_mut() else { return };
            let Some((calls, total)) = book.active.as_mut().and_then(|totals| totals.get_mut(self.kind as usize))
            else {
                return;
            };
            *calls = calls.saturating_add(1);
            *total = total.saturating_add(us);
        });
    }
}

struct ReadLotScope {
    before: ReadNativeTotals,
    active: bool,
    _thread: std::marker::PhantomData<std::rc::Rc<()>>,
}

impl ReadLotScope {
    fn finish(mut self, prior: Duration, body: Duration, candidates: usize, reads: usize) {
        let Some(mut native) = native_read_totals() else { return };
        for ((calls, us), (n, t)) in native.iter_mut().zip(self.before) {
            *calls = calls.saturating_sub(n);
            *us = us.saturating_sub(t);
        }
        let _ = READ_LOT_BOOK.try_with(|slot| {
            let Ok(mut book) = slot.try_borrow_mut() else { return };
            let Some(totals) = book.active.take() else { return };
            self.active = false;
            if book.longest.as_ref().is_some_and(|lot| lot.prior.saturating_add(lot.body) >= prior.saturating_add(body))
            {
                return;
            }
            book.longest = Some(ReadLot { prior, body, candidates, reads, totals, native });
        });
    }
}

impl Drop for ReadLotScope {
    fn drop(&mut self) {
        if self.active {
            let _ = READ_LOT_BOOK.try_with(|slot| {
                if let Ok(mut book) = slot.try_borrow_mut() {
                    book.active = None;
                }
            });
        }
    }
}

pub(crate) struct FlightProbeSpan {
    began: Option<Instant>,
    kind: FlightProbeKind,
    guarded: bool,
    at: &'static Location<'static>,
    clear_shape: Option<(usize, usize)>,
}

pub(crate) fn flight_enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var_os("PROCRAFT_FLIGHT_TRACE").is_some())
}

pub(crate) fn share_start() -> Option<(crate::WorkHere, u64)> {
    if !flight_enabled() {
        return None;
    }
    let us = FLIGHT_PROBE_BOOK.try_with(|slot| slot.borrow().as_ref().map_or(0, FlightProbeBook::guarded_submit_us));
    us.ok().map(|us| (crate::work_here(), us))
}

pub(crate) fn share_end(before: (crate::WorkHere, u64), start: Instant, ops: Instant, finish: Instant) {
    let end = Instant::now();
    let wall = end - start;
    let _ = FLIGHT_PROBE_BOOK.try_with(|slot| {
        let mut slot = slot.borrow_mut();
        // The final submit has already created this thread's book.
        let Some(book) = slot.as_mut() else { return };
        if book.longest_share.as_ref().is_none_or(|s| wall > s.wall) {
            book.longest_share = Some(ShareTiming {
                wall,
                prepare: ops - start,
                ops: finish - ops,
                finish: end - finish,
                native_us: book.guarded_submit_us().saturating_sub(before.1),
                work: crate::work_here().since(before.0),
            });
        }
    });
}

#[track_caller]
pub(crate) fn flight_probe(kind: FlightProbeKind) -> FlightProbeSpan {
    let enabled = flight_enabled();
    FlightProbeSpan {
        began: enabled.then(Instant::now),
        kind,
        guarded: enabled && waits_none(),
        at: Location::caller(),
        clear_shape: None,
    }
}

/// Optional diagnostic for the actual protective clear owner. No clocks,
/// TLS or allocation on the disabled path, and no native API calls here.
#[track_caller]
pub(crate) fn flight_clear_probe(buffers: usize, parts: usize) -> FlightProbeSpan {
    let mut span = flight_probe(FlightProbeKind::ClearSubmit);
    span.clear_shape = Some((buffers, parts));
    span
}

impl Drop for FlightProbeSpan {
    fn drop(&mut self) {
        let Some(began) = self.began else { return };
        let elapsed = began.elapsed();
        // Capture a printable thread identity while the thread is active;
        // TLS Drop prints it without calling thread::current at shutdown.
        let _ = FLIGHT_PROBE_BOOK.try_with(|slot| {
            let mut slot = slot.borrow_mut();
            let book = slot.get_or_insert_with(|| {
                let thread = std::thread::current();
                FlightProbeBook::new(format!("{} {:?}", thread.name().unwrap_or("unnamed"), thread.id()))
            });
            book.record(self.kind, self.guarded, elapsed, self.at, self.clear_shape);
            if self.kind == FlightProbeKind::NativeSubmit
                && let Some(draw) = book.draw.as_mut()
            {
                draw.note(self.at, self.guarded, began, elapsed);
            }
        });
    }
}

/// Sparse cumulative completion markers. The published counter stays exact even
/// after a timeout or a no-wait burst exceeds the marker budget. A marker can
/// prove a later prefix than the one requested (by at most three submissions
/// in the ordinary, non-overflowing case); only the requested prefix is
/// retired. Avoid a native callback and pending-writes flush on every submit.
const FLIGHT_MARK_EVERY: u128 = 4;
const FLIGHT_MARKS: usize = 2 * MOST_IN_FLIGHT;
const FLIGHT_LOOK: Duration = Duration::from_millis(1);

#[derive(Debug, Default)]
struct MarkSignal {
    observed: OnceLock<Instant>,
    abandoned: AtomicBool,
}

/// Owns one native callback slot until the closure is invoked or dropped.
/// Neither callback nor drop touches the book's mutex. A dropped callback
/// is not evidence of completion, including a closure lost in a failing poll.
struct FlightCallback {
    signal: Arc<MarkSignal>,
    live: Arc<AtomicUsize>,
}

impl FlightCallback {
    fn complete(self) {
        let _ = self.signal.observed.set(Instant::now());
    }
}

impl Drop for FlightCallback {
    fn drop(&mut self) {
        if self.signal.observed.get().is_none() {
            self.signal.abandoned.store(true, Ordering::Release);
        }
        self.live.fetch_sub(1, Ordering::AcqRel);
    }
}

#[derive(Debug)]
struct FlightMark {
    through: u128,
    due: Option<Instant>,
    signal: Arc<MarkSignal>,
}

/// Tickets count wrapper submissions *published after their native submit
/// returned*. They are not wgpu's opaque submission indices. Every native
/// submit in a published prefix happened before its callback is registered,
/// even if another sender returns or registers first. A callback can cover
/// extra native work, never less than this prefix. No lock spans a native
/// submit, callback registration, poll or sleep.
#[derive(Debug, Default)]
struct Flight {
    published: u128,
    proved: u128,
    retired: u128,
    due: Option<Instant>,
    marks: VecDeque<FlightMark>,
    live: Arc<AtomicUsize>,
}

impl Flight {
    fn len(&self) -> usize {
        usize::try_from(self.published - self.retired).unwrap_or(usize::MAX)
    }

    fn collect(&mut self, now: Instant) {
        for mark in &self.marks {
            if mark.signal.observed.get().is_some_and(|at| *at <= now) && mark.due.is_none_or(|due| due <= now) {
                self.proved = self.proved.max(mark.through);
            }
        }
        // A later acknowledged prefix proves every earlier submission.
        // live separately bounds closures which have not yet run/dropped.
        let proved = self.proved;
        self.marks.retain(|mark| mark.through > proved && !mark.signal.abandoned.load(Ordering::Acquire));
    }

    fn retire(&mut self, through: u128) -> bool {
        if through > self.proved {
            return false;
        }
        self.retired = self.retired.max(through);
        true
    }

    fn publish(&mut self, due: Option<Instant>, now: Instant) -> Option<FlightCallback> {
        self.published += 1;
        // A concurrently returning sender may have received its modelled
        // end before an already published sender. The prefix needs both.
        self.due = self.due.max(due);
        self.collect(now);
        self.reserve(false)
    }

    fn reserve(&mut self, force: bool) -> Option<FlightCallback> {
        let newest = self.marks.back().map_or(self.proved, |mark| mark.through);
        if self.published <= newest
            || (!force && self.published - newest < FLIGHT_MARK_EVERY)
            || self.marks.len() >= FLIGHT_MARKS
            || self.live.load(Ordering::Acquire) >= FLIGHT_MARKS
        {
            return None;
        }
        let signal = Arc::new(MarkSignal::default());
        self.live.fetch_add(1, Ordering::AcqRel);
        self.marks.push_back(FlightMark { through: self.published, due: self.due, signal: signal.clone() });
        Some(FlightCallback { signal, live: self.live.clone() })
    }

    fn covers(&self, through: u128) -> bool {
        self.marks.back().is_some_and(|mark| mark.through >= through)
    }

    fn due_for(&self, through: u128) -> Option<Instant> {
        // If the bounded book is full with older markers, wait on the last
        // one first. Once it is actually proved, another marker can recover
        // the later unmarked prefix without inventing a completed index.
        self.marks.iter().find(|mark| mark.through >= through).or_else(|| self.marks.back()).and_then(|mark| mark.due)
    }
}

/// How far the submissions reached into [`MOST_IN_FLIGHT`], and what they waited past it, since last
/// asked (see [`crate::Gpu::take_flight_notes`]).
#[derive(Debug, Default)]
struct FlightNotes {
    most: AtomicUsize,
    waits: AtomicU64,
    longest_us: AtomicU64,
    summed_us: AtomicU64,
}

impl FlightNotes {
    fn waited(&self, waited: Duration) {
        let us = u64::try_from(waited.as_micros()).unwrap_or(u64::MAX);
        self.waits.fetch_add(1, Ordering::Relaxed);
        self.longest_us.fetch_max(us, Ordering::Relaxed);
        self.summed_us.fetch_add(us, Ordering::Relaxed);
    }
}

/// Exact previously published prefix, borrowed from this queue *before* its
/// existing idle poll or explicit wait. A new submit after the capture is
/// not included, even if the actual observation sees its completion too.
pub(crate) struct FlightPrefix<'a> {
    owner: &'a Arc<Mutex<Flight>>,
    through: u128,
    due: Option<Instant>,
}

/// A device's queue (see the module's notes): wgpu's, each submission and write counted, and the
/// GPU kept within [`MOST_IN_FLIGHT`] submissions of what is sent.
#[derive(Clone, Debug)]
pub struct Queue {
    queue: wgpu::Queue,
    device: wgpu::Device,
    /// Exact published/unretired counts and bounded cumulative completion receipts.
    in_flight: Arc<Mutex<Flight>>,
    /// Shared native device loss flag; a known-lost device cannot add proof.
    lost: Arc<AtomicBool>,
    /// How many were, at most, and the submissions that waited for them, for measurements.
    notes: Arc<FlightNotes>,
    /// The last steps sent, for the log of the device lost.
    steps: Steps,
    /// Whether what is sent is left undone, as a test asks (see [`crate::Gpu::refuse_work`]).
    refuses: Arc<std::sync::atomic::AtomicBool>,
}

impl Queue {
    /// Test observer for a changed-layer lot. Report on its original thread
    /// after releasing the canvas; a dropped reporter cancels observation.
    #[doc(hidden)]
    pub fn read_lot_probe() -> Option<impl FnOnce(Duration, Duration, usize, usize)> {
        if !flight_enabled() || std::thread::current().name() != Some("autosave") {
            return None;
        }
        let before = native_read_totals()?;
        let active = READ_LOT_BOOK
            .try_with(|slot| {
                let Ok(mut book) = slot.try_borrow_mut() else { return false };
                if book.active.is_some() {
                    return false;
                }
                book.active = Some([(0, 0); READ_STAGES.len()]);
                true
            })
            .ok()?;
        if !active {
            return None;
        }
        let scope = ReadLotScope { before, active, _thread: std::marker::PhantomData };
        Some(move |prior, body, candidates, reads| scope.finish(prior, body, candidates, reads))
    }

    pub(crate) fn new(queue: wgpu::Queue, device: wgpu::Device, steps: Steps, lost: Arc<AtomicBool>) -> Queue {
        Queue { queue, device, in_flight: Arc::default(), lost, notes: Arc::default(), steps, refuses: Arc::default() }
    }

    /// Leaves what is sent from now on undone (`on`), see [`crate::Gpu::refuse_work`].
    pub(crate) fn refuse(&self, on: bool) {
        self.refuses.store(on, std::sync::atomic::Ordering::Relaxed);
    }

    /// Marks `what` (as "canvas made") among the steps sent (see [`Steps`]), with where in the code
    /// it was marked.
    #[track_caller]
    pub fn note_step(&self, what: &'static str) {
        self.steps.add(what, Location::caller());
    }

    /// The last steps sent and the marks among them, as the log of the device lost at `at` says them
    /// (see [`Steps::said`]).
    pub fn last_steps(&self, at: Instant) -> String {
        self.steps.said(at)
    }

    /// Diagnostic companion for a single encoder. Pair only with the sole new native event
    /// at this exact caller, on this thread. A nested submission invalidates the observation.
    #[doc(hidden)]
    #[track_caller]
    #[inline]
    pub fn submit_encoder(&self, encoder: wgpu::CommandEncoder) -> wgpu::SubmissionIndex {
        let before = if flight_enabled() {
            FLIGHT_PROBE_BOOK.with_borrow(|slot| slot.as_ref()?.draw.as_ref().map(|d| d.entries.len()))
        } else {
            None
        };
        let Some(before) = before else { return self.submit([encoder.finish()]) };
        let at = Location::caller();
        let begin = Instant::now();
        let command = encoder.finish();
        let end = Instant::now();
        let index = self.submit([command]);
        FLIGHT_PROBE_BOOK.with_borrow_mut(|slot| {
            let Some(draw) = slot.as_mut().and_then(|b| b.draw.as_mut()) else { return };
            if draw.entries.len() == before + 1
                && before.checked_sub(1).and_then(|n| draw.entries.get(n)).is_none_or(|prev| prev.end <= begin)
                && let Some(event) = draw.entries.last_mut()
                && event.at == at
                && event.finish.is_none()
                && begin < end
                && end <= event.begin
            {
                event.finish = Some((begin, end));
            } else {
                draw.invalid = true;
            }
        });
        index
    }

    /// [`wgpu::Queue::submit`], counted; past [`MOST_IN_FLIGHT`] submissions not known to be done,
    /// it waits for all but the newest half of them first (the GPU finishes them in order), so
    /// that a burst waits every so often rather than at each. Not on a thread that is to wait for
    /// none now (see [`waits_for_none`]).
    #[track_caller]
    pub fn submit<I: IntoIterator<Item = wgpu::CommandBuffer>>(&self, command_buffers: I) -> wgpu::SubmissionIndex {
        sent_here();
        crate::work_here::count(|w| w.submissions = w.submissions.wrapping_add(1));
        self.steps.add("submit", Location::caller());
        let index = {
            let _probe = flight_probe(FlightProbeKind::NativeSubmit);
            if self.refuses.load(std::sync::atomic::Ordering::Relaxed) {
                drop(command_buffers.into_iter().collect::<Vec<_>>());
                self.queue.submit([])
            } else {
                self.queue.submit(command_buffers)
            }
        };
        let due = crate::slow_model::submitted(&self.device, &index);
        let (in_flight, callback) = {
            let _probe = flight_probe(FlightProbeKind::PublishBook);
            let mut in_flight = self.in_flight.lock().unwrap_or_else(PoisonError::into_inner);
            let callback = in_flight.publish(due, Instant::now());
            (in_flight.len(), callback)
        };
        self.notes.most.fetch_max(in_flight, Ordering::Relaxed);
        self.register(callback);
        if !waits_none()
            && let Some(waited) = self.wait_past(MOST_IN_FLIGHT)
        {
            self.notes.waited(waited);
        }
        index
    }

    /// See [`crate::Gpu::take_flight_notes`].
    pub(crate) fn take_flight_notes(&self) -> (usize, u64, f64, f64) {
        let ms = |us: &AtomicU64| us.swap(0, Ordering::Relaxed) as f64 / 1000.0;
        let notes = &self.notes;
        let (most, waits) = (notes.most.swap(0, Ordering::Relaxed), notes.waits.swap(0, Ordering::Relaxed));
        (most, waits, ms(&notes.longest_us), ms(&notes.summed_us))
    }

    /// Waits as a submission past [`MOST_IN_FLIGHT`] does, if there are more: for a thread that sent
    /// some while it was to wait for none (see [`waits_for_none`]), once it holds nothing.
    pub fn within_most(&self) {
        self.wait_past(MOST_IN_FLIGHT);
    }

    /// Waits for all but the newest half of [`MOST_IN_FLIGHT`] submissions not known to be done,
    /// as a submission past them would: for a caller about to send some while holding what others
    /// wait on (a read, about to take the canvas), so that it waits here, holding nothing, and its
    /// own submissions then have room. A read waited in its hold of the canvas for the GPU's backlog
    /// (a weak GPU's frames), the touches and frames waiting behind it.
    pub fn catch_up(&self) {
        self.wait_past(MOST_IN_FLIGHT / 2);
    }

    /// Whether no more than a quarter of [`MOST_IN_FLIGHT`] submissions could be sent before one
    /// waits for those before it: a share of a canvas's work laid beside the frames ends there (see
    /// [`crate::Canvas::render_share`]), and none is begun before [`Queue::catch_up`].
    pub fn nearly_full(&self) -> bool {
        let in_flight = self.in_flight.lock().unwrap_or_else(PoisonError::into_inner).len();
        in_flight >= MOST_IN_FLIGHT - MOST_IN_FLIGHT / 4
    }

    /// Whether a quarter of [`MOST_IN_FLIGHT`] submissions or more could still be at work: a frame
    /// laying shares beside begins no other then. One share more may take the queue up to
    /// [`Queue::nearly_full`], and the frame's own render comes after.
    pub fn filling(&self) -> bool {
        self.in_flight.lock().unwrap_or_else(PoisonError::into_inner).len() >= MOST_IN_FLIGHT / 4
    }

    /// Capture before the existing native observation, never afterwards.
    pub(crate) fn before_completion(&self) -> Option<FlightPrefix<'_>> {
        if self.lost.load(Ordering::Acquire) {
            return None;
        }
        let flight = self.in_flight.lock().unwrap_or_else(PoisonError::into_inner);
        Some(FlightPrefix { owner: &self.in_flight, through: flight.published, due: flight.due })
    }

    /// Only the caller's actual successful QueueEmpty/WaitSucceeded result
    /// proves the prefix captured *before* that observation. An ordinary
    /// Poll, failed/timeout wait, foreign owner, or still-modelled work does
    /// not. This is queue backlog evidence, not an image/readback receipt.
    pub(crate) fn observed_completion(&self, prefix: Option<FlightPrefix<'_>>, status: wgpu::PollStatus) {
        let Some(prefix) = prefix else { return };
        let now = Instant::now();
        if self.lost.load(Ordering::Acquire)
            || !Arc::ptr_eq(prefix.owner, &self.in_flight)
            || !matches!(status, wgpu::PollStatus::QueueEmpty | wgpu::PollStatus::WaitSucceeded)
            || prefix.due.is_some_and(|due| due > now)
        {
            return;
        }
        let mut flight = self.in_flight.lock().unwrap_or_else(PoisonError::into_inner);
        if self.lost.load(Ordering::Acquire) || prefix.through > flight.published {
            return;
        }
        flight.proved = flight.proved.max(prefix.through);
        flight.collect(now);
    }

    /// Reconcile only evidence already received. In particular this path
    /// is called with the canvas held after Gpu::idle's native Poll, so it
    /// must not run a second Poll or register/flush a native callback.
    /// A stale earlier idle observation cannot retire a newer prefix.
    pub fn seen_idle(&self) {
        let _probe = flight_probe(FlightProbeKind::SeenIdleWall);
        if self.lost.load(Ordering::Acquire) {
            return;
        }
        let mut flight = self.in_flight.lock().unwrap_or_else(PoisonError::into_inner);
        if self.lost.load(Ordering::Acquire) {
            return;
        }
        flight.collect(Instant::now());
        let through = flight.proved;
        flight.retire(through);
    }

    /// Register only after the reservation mutex is released. All native
    /// submissions in this prefix have already returned from submit.
    fn register(&self, callback: Option<FlightCallback>) {
        if !self.lost.load(Ordering::Acquire)
            && let Some(callback) = callback
        {
            // MarkSignal::abandoned also covers a registration that unwinds
            // before storing the closure. A later valid prefix can recover.
            let _probe = flight_probe(FlightProbeKind::MarkerRegister);
            let _ = crate::caught(|| self.queue.on_submitted_work_done(move || callback.complete()));
        }
    }

    /// Preserve the half-queue admission threshold, but retire only a
    /// callback-proven prefix. A timeout deliberately leaves its count in
    /// the book. Never use PollType::Wait on a raw submission index here:
    /// concurrent maintain can see an empty queue with its older fence.
    #[track_caller]
    fn wait_past(&self, most: usize) -> Option<Duration> {
        self.wait_past_for(most, IN_FLIGHT_WAIT_MOST)
    }

    #[track_caller]
    fn wait_past_for(&self, most: usize, budget: Duration) -> Option<Duration> {
        if self.lost.load(Ordering::Acquire) {
            return None;
        }
        let target = {
            let flight = self.in_flight.lock().unwrap_or_else(PoisonError::into_inner);
            (flight.len() > most).then_some(flight.published.saturating_sub((MOST_IN_FLIGHT / 2) as u128))
        }?;
        let _probe = flight_probe(FlightProbeKind::ThrottleWall);
        let began = Instant::now();
        let deadline = began + budget;
        let mut kept = crate::KeptOut::none();
        loop {
            let now = Instant::now();
            if self.lost.load(Ordering::Acquire) {
                break;
            }
            let (callback, due) = {
                let mut flight = self.in_flight.lock().unwrap_or_else(PoisonError::into_inner);
                if self.lost.load(Ordering::Acquire) {
                    break;
                }
                flight.collect(now.min(deadline));
                if flight.retire(target) || now >= deadline {
                    break;
                }
                let callback = if flight.covers(target) { None } else { flight.reserve(true) };
                (callback, flight.due_for(target))
            };
            self.register(callback);
            // Only the optional simulated device timing sleeps here. Use
            // exactly the captured cumulative due and the one wall deadline.
            crate::slow_model::wait_receipt(due, deadline);
            if Instant::now() >= deadline {
                break;
            }
            let observed = {
                let _probe = flight_probe(FlightProbeKind::ThrottlePoll);
                crate::caught(|| self.device.poll(wgpu::PollType::Poll))
            };
            if !kept.still_waiting(&observed) && crate::told(observed).is_err() {
                break;
            }
            // A completed callback should not cost even one extra timer tick.
            {
                let mut flight = self.in_flight.lock().unwrap_or_else(PoisonError::into_inner);
                if !self.lost.load(Ordering::Acquire) {
                    flight.collect(Instant::now().min(deadline));
                    if flight.retire(target) {
                        break;
                    }
                }
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            std::thread::sleep(FLIGHT_LOOK.min(left));
        }
        {
            let mut flight = self.in_flight.lock().unwrap_or_else(PoisonError::into_inner);
            if !self.lost.load(Ordering::Acquire) {
                flight.collect(Instant::now().min(deadline));
                flight.retire(target);
            }
        }
        let waited = began.elapsed();
        crate::WAITED_HERE.with(|total| total.set(total.get().saturating_add(waited)));
        Some(waited)
    }

    /// [`wgpu::Queue::write_buffer`], counted.
    #[track_caller]
    pub fn write_buffer(&self, buffer: &wgpu::Buffer, offset: wgpu::BufferAddress, data: &[u8]) {
        sent_here();
        self.steps.add("buffer written", Location::caller());
        self.queue.write_buffer(buffer, offset, data);
    }

    /// [`wgpu::Queue::write_texture`], counted.
    #[track_caller]
    pub fn write_texture(
        &self,
        texture: wgpu::TexelCopyTextureInfo<'_>,
        data: &[u8],
        data_layout: wgpu::TexelCopyBufferLayout,
        size: wgpu::Extent3d,
    ) {
        sent_here();
        self.steps.add("texture written", Location::caller());
        self.queue.write_texture(texture, data, data_layout, size);
    }

    /// [`wgpu::Queue::present`], counted (a frame never drawn to is cleared as it is shown).
    #[track_caller]
    pub fn present(&self, frame: wgpu::SurfaceTexture) {
        sent_here();
        self.steps.add("frame shown", Location::caller());
        self.queue.present(frame);
    }
}

impl std::ops::Deref for Queue {
    type Target = wgpu::Queue;

    fn deref(&self) -> &wgpu::Queue {
        &self.queue
    }
}

#[cfg(test)]
mod tests {
    use super::{MOST_IN_FLIGHT, STEPS_KEPT, work_sent_here};
    use std::time::{Duration, Instant};

    /// The log of a device lost tells the last steps sent to the GPU (#592): each submission and
    /// write, and a mark of the app's own ("canvas made"), oldest first, with how long before the
    /// loss and where in the code each was sent from, the caller's line, not the queue's own; at most
    /// `STEPS_KEPT` of them.
    #[test]
    fn the_last_steps_sent_say_where_each_was_sent_from() {
        let Ok(gpu) = crate::Gpu::headless() else { return eprintln!("skipped: no GPU") };
        let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("steps"),
            size: 256,
            usage: wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        gpu.queue.note_step("canvas made");
        let marked = line!() - 1;
        gpu.queue.write_buffer(&buffer, 0, &[0; 4]);
        let written = line!() - 1;
        let encoder = gpu.device.create_command_encoder(&Default::default());
        gpu.queue.submit([encoder.finish()]);
        let submitted = line!() - 1;
        let lost = Instant::now();
        let said = gpu.queue.last_steps(lost);
        println!("{said}");
        let tail = [
            format!("canvas made sent.rs:{marked}"),
            format!("buffer written sent.rs:{written}"),
            format!("submit sent.rs:{submitted}"),
        ];
        let at: Vec<usize> = tail.iter().map(|t| said.find(t.as_str()).unwrap_or(usize::MAX)).collect();
        assert!(at.windows(2).all(|w| w[0] < w[1] && w[1] != usize::MAX), "{said}");
        assert!(said.ends_with(&format!("ms before: submit sent.rs:{submitted}")), "{said}");
        assert!(said.split("; ").count() <= STEPS_KEPT, "{said}");
        for _ in 0..2 * STEPS_KEPT {
            gpu.queue.note_step("filler");
        }
        assert_eq!(gpu.queue.last_steps(Instant::now()).split("; ").count(), STEPS_KEPT);
    }

    /// Submissions long done count as at work until the GPU is seen idle: then the queue is counted
    /// from none.
    #[test]
    fn a_queue_seen_idle_is_counted_from_none() {
        let Ok(gpu) = crate::Gpu::headless() else { return eprintln!("skipped: no GPU") };
        for _ in 0..MOST_IN_FLIGHT {
            gpu.queue.submit(std::iter::empty());
        }
        gpu.wait().unwrap();
        assert!(gpu.queue.nearly_full() && gpu.queue.filling());
        assert!(gpu.idle());
        gpu.queue.seen_idle();
        assert!(!gpu.queue.nearly_full() && !gpu.queue.filling());
    }

    /// Each submission and write is counted on the thread that makes it, and only there.
    #[test]
    fn what_a_thread_sends_is_counted_on_it_alone() {
        let Ok(gpu) = crate::Gpu::headless() else { return eprintln!("skipped: no GPU") };
        let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("counted"),
            size: 256,
            usage: wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let before = work_sent_here();
        gpu.queue.write_buffer(&buffer, 0, &[1; 16]);
        let encoder = gpu.device.create_command_encoder(&Default::default());
        gpu.queue.submit([encoder.finish()]);
        assert_eq!(work_sent_here() - before, 2);
        // another thread's work isn't this one's
        let elsewhere = {
            let (queue, buffer) = (gpu.queue.clone(), buffer.clone());
            std::thread::spawn(move || {
                let before = work_sent_here();
                queue.write_buffer(&buffer, 16, &[2; 16]);
                queue.submit(std::iter::empty());
                work_sent_here() - before
            })
            .join()
            .unwrap()
        };
        assert_eq!(elsewhere, 2);
        assert_eq!(work_sent_here() - before, 2);
        gpu.wait().unwrap();
        assert_eq!(gpu.errors(), 0);
    }

    /// Small submissions sent in a burst behind long work (copies to and fro of two big textures)
    /// leave the GPU at most [`MOST_IN_FLIGHT`] behind: one past them waits for the GPU. Before,
    /// all of them were left to it at once, wgpu keeping a command pool for each for good (with
    /// what the Adreno Vulkan driver keeps in it). Printed: the most found in flight, and how long
    /// the burst and the long work took. `LONG_WAIT_COPIES` (600) says how much work that is.
    #[test]
    fn a_burst_of_submissions_never_leaves_the_gpu_more_than_its_most_behind() {
        let Ok(gpu) = crate::Gpu::headless() else { return eprintln!("skipped: no GPU") };
        let copies: usize = std::env::var("LONG_WAIT_COPIES").ok().and_then(|v| v.parse().ok()).unwrap_or(600);
        let size = wgpu::Extent3d { width: 4096, height: 4096, depth_or_array_layers: 1 };
        let texture = |label| {
            gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            })
        };
        let (a, b) = (texture("a"), texture("b"));
        let small = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("small"),
            size: 256,
            usage: wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        // Independent real completion callbacks, not another racy index Wait.
        let done = |receipt: &crate::Sent| gpu.finished(receipt);
        gpu.wait().unwrap();
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        for _ in 0..copies {
            encoder.copy_texture_to_texture(a.as_image_copy(), b.as_image_copy(), size);
            encoder.copy_texture_to_texture(b.as_image_copy(), a.as_image_copy(), size);
        }
        gpu.queue.submit([encoder.finish()]);
        let long = gpu.sent();
        let started = Instant::now();
        // the burst: each looked at as it is sent, how many sent the GPU hasn't finished (it
        // finishes them in order)
        let (mut sent, mut first_left, mut most) = (Vec::new(), 0, 0);
        let mut behind_at_first = false;
        for k in 0..4 * MOST_IN_FLIGHT {
            let mut encoder = gpu.device.create_command_encoder(&Default::default());
            encoder.clear_buffer(&small, 0, None);
            gpu.queue.submit([encoder.finish()]);
            sent.push(gpu.sent());
            while sent.get(first_left).is_some_and(done) {
                first_left += 1;
            }
            if k == 0 {
                behind_at_first = !done(&long);
            }
            most = most.max(sent.len() - first_left);
        }
        let burst = started.elapsed();
        gpu.wait().unwrap();
        let worked = started.elapsed();
        println!(
            "{}: {} small submissions sent behind long copies in {} ms, all of it done in {} ms; the most the GPU was \
             behind: {most} (at most {MOST_IN_FLIGHT})",
            gpu.adapter.get_info().name,
            sent.len(),
            burst.as_millis(),
            worked.as_millis()
        );
        assert!(most <= MOST_IN_FLIGHT, "the GPU was {most} submissions behind");
        assert_eq!(gpu.errors(), 0);
        // (a GPU through the long work before the burst came near the most, as OpenGL ES on an
        // Adreno 750 was in 26 ms, has nothing to wait for: shown, not failed)
        if !behind_at_first || most < MOST_IN_FLIGHT / 2 {
            eprintln!("the GPU kept up with the burst: nothing waited");
        }
    }

    #[test]
    fn flight_trace_rows_keep_guarded_and_free_samples_distinct() {
        use super::{FlightProbeBook, FlightProbeKind};
        let mut book = FlightProbeBook::new("trace fixture".to_owned());
        let at = std::panic::Location::caller();
        book.record(FlightProbeKind::MarkerRegister, true, Duration::from_millis(7), at, None);
        book.record(FlightProbeKind::MarkerRegister, true, Duration::from_millis(2), at, None);
        book.record(FlightProbeKind::MarkerRegister, false, Duration::from_millis(3), at, None);
        book.record(FlightProbeKind::NativeSubmit, true, Duration::from_millis(4), at, None);
        assert_eq!(book.rows.len(), 3);
        let guarded = book.rows.iter().find(|r| r.kind == FlightProbeKind::MarkerRegister && r.guarded).unwrap();
        assert_eq!((guarded.calls, guarded.total_us, guarded.max_us, guarded.long), (2, 9000, 7000, 1));
        let free = book.rows.iter().find(|r| r.kind == FlightProbeKind::MarkerRegister && !r.guarded).unwrap();
        assert_eq!((free.calls, free.total_us, free.max_us, free.long), (1, 3000, 3000, 0));
    }

    #[test]
    fn flight_trace_native_submit_callers_and_clear_shapes_bounded_without_losing_aggregate() {
        use super::{FLIGHT_SUBMIT_SITE_MAX, FlightProbeBook, FlightProbeKind};
        let mut book = FlightProbeBook::new("site fixture".to_owned());
        let a = std::panic::Location::caller();
        let b = std::panic::Location::caller();
        book.record(FlightProbeKind::NativeSubmit, true, Duration::from_millis(8), a, None);
        book.record(FlightProbeKind::NativeSubmit, true, Duration::from_millis(6), b, None);
        book.record(FlightProbeKind::NativeSubmit, true, Duration::from_millis(1), a, None);
        let sum = book.rows.iter().find(|r| r.kind == FlightProbeKind::NativeSubmit).unwrap();
        assert_eq!((sum.calls, sum.total_us, sum.max_us), (3, 15000, 8000));
        assert_eq!(book.native_sites.len(), 2);
        let first = book.native_sites.iter().find(|r| r.site == Some((a.file(), a.line(), a.column()))).unwrap();
        assert_eq!((first.calls, first.total_us, first.max_us), (2, 9000, 8000));

        // Deterministic synthetic caller keys exercise only the diagnostic
        // cap (not a GPU or timing claim). Actual record() above proves
        // two language-provided source locations remain distinct.
        for line in 0..1000 {
            for guarded in [true, false] {
                book.record_native_site(guarded, ("site_fixture", line, 1), 5, a);
            }
        }
        assert_eq!(book.native_sites.iter().filter(|r| r.site.is_some()).count(), FLIGHT_SUBMIT_SITE_MAX);
        assert_eq!(book.native_sites.iter().filter(|r| r.site.is_none()).count(), 2);
        assert_eq!(book.native_sites.iter().map(|r| r.calls).sum::<u64>(), 2003);
        book.record(FlightProbeKind::NativeSubmit, true, Duration::from_millis(3), a, None);
        let first = book.native_sites.iter().find(|r| r.site == Some((a.file(), a.line(), a.column()))).unwrap();
        assert_eq!((first.calls, first.total_us), (3, 12000));

        book.record(FlightProbeKind::ClearSubmit, true, Duration::from_millis(2), a, Some((2, 64)));
        book.record(FlightProbeKind::ClearSubmit, true, Duration::from_millis(4), a, Some((1, 2)));
        book.record(FlightProbeKind::ClearSubmit, false, Duration::from_millis(1), a, Some((1, 8)));
        let clear = book.rows.iter().find(|r| r.kind == FlightProbeKind::ClearSubmit && r.guarded).unwrap();
        assert_eq!(
            (
                clear.calls,
                clear.total_us,
                clear.clear.buffers,
                clear.clear.parts,
                clear.clear.max_buffers,
                clear.clear.max_parts
            ),
            (2, 6000, 3, 66, 2, 64)
        );
        let clear = book.rows.iter().find(|r| r.kind == FlightProbeKind::ClearSubmit && !r.guarded).unwrap();
        assert_eq!((clear.calls, clear.clear.buffers, clear.clear.parts), (1, 1, 8));
    }

    /// A pending/dropped marker never proves the prefix, and model time
    /// still gates an actual callback. Even a stalled queue's unlimited
    /// no-wait sends retain the exact count in a bounded book/closure owner.
    #[test]
    fn flight_prefix_book_does_not_retire_timeout_and_bounds_unacknowledged_markers() {
        use super::{FLIGHT_MARKS, Flight};
        let now = Instant::now();
        let due = now + Duration::from_secs(100);
        let mut book = Flight::default();
        let mut callbacks = Vec::new();
        for _ in 0..4096 {
            if let Some(callback) = book.publish(Some(due), now) {
                callbacks.push(callback);
            }
        }
        assert_eq!(book.len(), 4096);
        assert_eq!(book.marks.len(), FLIGHT_MARKS);
        assert_eq!(book.live.load(std::sync::atomic::Ordering::Acquire), FLIGHT_MARKS);
        assert!(book.reserve(true).is_none());
        assert!(!book.retire(1));
        assert_eq!(book.retired, 0);

        // Dropped callback isn't a success. Completing every other older
        // callback is still not enough before the captured model deadline.
        drop(callbacks.pop().unwrap()); // drops one, while another earlier one remains
        for callback in callbacks {
            callback.complete();
        }
        book.collect(Instant::now());
        assert_eq!(book.proved, 0);
        assert_eq!(book.live.load(std::sync::atomic::Ordering::Acquire), 0);
        assert!(!book.retire(1));

        book.collect(due);
        assert!(book.proved > 0 && book.proved < book.published);
        let prior = book.proved;
        assert!(!book.retire(4096));
        let callback = book.reserve(true).unwrap();
        assert_eq!(book.marks.back().unwrap().through, 4096);
        callback.complete();
        book.collect(due);
        assert_eq!(book.proved, 4096);
        assert!(book.retire(4080));
        assert_eq!(book.len(), 16);
        assert!(book.retire(prior));
        assert_eq!(book.len(), 16, "a late older waiter cannot move retirement backward");
        assert_eq!(book.live.load(std::sync::atomic::Ordering::Acquire), 0);

        // Callback delivery can interleave across native poll threads. A
        // later cumulative proof is sufficient, but the earlier live closure
        // still consumes its bounded native slot until it runs or drops.
        let mut race = Flight::default();
        let mut callbacks = (0..8).filter_map(|_| race.publish(None, Instant::now())).collect::<Vec<_>>();
        callbacks.pop().unwrap().complete();
        race.collect(Instant::now());
        assert!(race.retire(8));
        assert_eq!(race.live.load(std::sync::atomic::Ordering::Acquire), 1);
        drop(callbacks);
        assert_eq!(race.live.load(std::sync::atomic::Ordering::Acquire), 0);
    }

    /// Multiple real submitters race actual safe polls and catch-up/idle
    /// observations on the same device. Proof is independently mapped
    /// bytes for each worker after all sends, not just tracker arithmetic.
    #[test]
    fn native_flight_callback_backpressure_concurrent_submit_and_poll_preserves_bytes() {
        use std::sync::Barrier;
        use std::sync::atomic::{AtomicUsize, Ordering};
        let gpu = crate::Gpu::headless().expect("actual native GPU required");
        gpu.wait().unwrap();
        gpu.queue.seen_idle();
        let base = gpu.queue.in_flight.lock().unwrap().published;
        const THREADS: usize = 3;
        const ROUNDS: u32 = 160;
        let ready = Barrier::new(THREADS + 1);
        let done = AtomicUsize::new(0);
        let reads = std::thread::scope(|scope| {
            let mut workers = Vec::new();
            for lane in 0..THREADS {
                let gpu = gpu.clone();
                let ready = &ready;
                let done = &done;
                workers.push(scope.spawn(move || {
                    let source = gpu.device.create_buffer(&wgpu::BufferDescriptor {
                        label: Some("flight source"),
                        size: u64::from(ROUNDS) * 4,
                        usage: wgpu::BufferUsages::COPY_SRC | wgpu::BufferUsages::COPY_DST,
                        mapped_at_creation: false,
                    });
                    let read = gpu.device.create_buffer(&wgpu::BufferDescriptor {
                        label: Some("flight result"),
                        size: u64::from(ROUNDS) * 4,
                        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                        mapped_at_creation: false,
                    });
                    ready.wait();
                    for step in 0..ROUNDS {
                        let offset = u64::from(step) * 4;
                        let bytes = ((lane as u32 + 1) * 10000 + step).to_le_bytes();
                        gpu.queue.write_buffer(&source, offset, &bytes);
                        let mut encoder = gpu.device.create_command_encoder(&Default::default());
                        encoder.copy_buffer_to_buffer(&source, offset, &read, offset, 4);
                        gpu.queue.submit([encoder.finish()]);
                    }
                    done.fetch_add(1, Ordering::Release);
                    read
                }));
            }
            ready.wait();
            // The same old race: concurrent submit and device maintenance.
            // This is an actual device poll, not a simulated completion.
            let deadline = Instant::now() + Duration::from_secs(30);
            while done.load(Ordering::Acquire) < THREADS && Instant::now() < deadline {
                gpu.queue.catch_up();
                if gpu.idle() {
                    gpu.queue.seen_idle();
                }
                std::thread::yield_now();
            }
            workers.into_iter().map(|worker| worker.join().unwrap()).collect::<Vec<_>>()
        });
        assert_eq!(done.load(Ordering::Acquire), THREADS);
        let book = gpu.queue.in_flight.lock().unwrap();
        assert_eq!(book.published - base, THREADS as u128 * u128::from(ROUNDS));
        assert!(book.retired <= book.proved && book.proved <= book.published);
        assert!(book.marks.len() <= super::FLIGHT_MARKS);
        assert!(book.live.load(Ordering::Acquire) <= super::FLIGHT_MARKS);
        drop(book);

        // No concurrent sender remains. Map actual buffers after the normal
        // device wait; complete every wrapper marker separately through idle.
        for read in &reads {
            read.slice(..).map_async(wgpu::MapMode::Read, |result| result.unwrap());
        }
        gpu.wait().unwrap();
        gpu.queue.seen_idle();
        assert!(!gpu.queue.nearly_full() && !gpu.queue.filling());
        for (lane, read) in reads.iter().enumerate() {
            let raw = read.slice(..).get_mapped_range().unwrap();
            let values = raw.as_chunks::<4>().0.iter().map(|v| u32::from_le_bytes(*v)).collect::<Vec<_>>();
            assert_eq!(values, (0..ROUNDS).map(|step| (lane as u32 + 1) * 10000 + step).collect::<Vec<_>>());
            drop(raw);
            read.unmap();
        }
        assert_eq!(gpu.errors(), 0);
        assert!(!gpu.is_lost());
        let book = gpu.queue.in_flight.lock().unwrap();
        assert_eq!(book.retired, book.published);
    }

    /// Use actual native QueueEmpty observations with explicit earlier
    /// snapshots. A stale or foreign observation cannot acknowledge a new
    /// unmarked wrapper ticket simply because its current queue is empty.
    #[test]
    fn native_idle_prefix_observation_does_not_retire_newer_or_foreign_native_work() {
        let gpu = crate::Gpu::headless().expect("actual native GPU required");
        let foreign = crate::Gpu::headless().expect("second native GPU required");
        for owner in [&gpu, &foreign] {
            owner.wait().unwrap();
            owner.queue.seen_idle();
        }
        let _guard = super::waits_for_none();
        // Capture after an actual wrapper submission, before a real poll.
        gpu.queue.submit([]);
        let captured = gpu.queue.before_completion().unwrap();
        let earlier = captured.through;
        let empty = |g: &crate::Gpu| {
            let deadline = Instant::now() + Duration::from_secs(5);
            loop {
                let status = g.device.poll(wgpu::PollType::Poll).unwrap();
                if matches!(status, wgpu::PollStatus::QueueEmpty) {
                    break status;
                }
                assert!(Instant::now() < deadline, "actual native queue did not become idle");
                std::thread::yield_now();
            }
        };
        let observed = empty(&gpu);
        // A second native submit returned after the actual observation.
        // Its ticket is present, but lacks an independent admitted proof.
        gpu.queue.submit([]);
        let latest = gpu.queue.in_flight.lock().unwrap().published;
        assert_eq!(latest, earlier + 1);
        gpu.queue.observed_completion(Some(captured), observed);
        gpu.queue.seen_idle();
        assert_eq!(gpu.queue.in_flight.lock().unwrap().retired, earlier);

        // Genuine empty result on a different native queue, but the
        // snapshot belongs to gpu: it is not an admissible foreign proof.
        gpu.queue.submit([]);
        let wrong = gpu.queue.before_completion().unwrap();
        foreign.queue.submit([]);
        let before = foreign.queue.in_flight.lock().unwrap().retired;
        let actual = empty(&foreign);
        foreign.queue.observed_completion(Some(wrong), actual);
        foreign.queue.seen_idle();
        assert_eq!(foreign.queue.in_flight.lock().unwrap().retired, before);
        assert!(foreign.idle());
        foreign.queue.seen_idle();
        assert_eq!(foreign.queue.in_flight.lock().unwrap().len(), 0);
        gpu.wait().unwrap();
        gpu.queue.seen_idle();
        assert_eq!(gpu.queue.in_flight.lock().unwrap().len(), 0);
        assert_eq!(gpu.errors(), 0);
        assert_eq!(foreign.errors(), 0);
    }

    /// The actual slow-model owner delays a native callback-proven prefix.
    /// A budget shorter than that due date must not pretend the GPU has
    /// caught up, nor silently lose its wait telemetry. The later real
    /// callback/due recovers the exact half-queue count.
    #[test]
    fn native_flight_callback_timeout_keeps_prefix_and_model_wait_telemetry() {
        let gpu = crate::Gpu::headless().expect("actual native GPU required");
        gpu.wait().unwrap();
        gpu.queue.seen_idle();
        let retired = gpu.queue.in_flight.lock().unwrap().retired;
        assert!(gpu.idle()); // observation from before the following sends
        crate::model_slow(
            &gpu.device,
            Some(crate::SlowModel {
                in_place_rate: 1.0,
                dry_rate: 1.0,
                render_ms: 0.0,
                pass_rate: f64::INFINITY,
                queue_ms: None,
            }),
        );
        crate::model_work(&gpu.device, 1500.0);
        {
            let _hold = super::waits_for_none();
            for _ in 0..MOST_IN_FLIGHT + 1 {
                gpu.queue.submit([]);
            }
        }
        let due = gpu.queue.in_flight.lock().unwrap().due.unwrap();
        assert!(
            due.saturating_duration_since(Instant::now()) > Duration::from_millis(100),
            "test must actually begin while the model is still busy"
        );
        // Deliberately use the earlier idle observation after publishing
        // new native work. A stale idle observation is not completion.
        gpu.queue.seen_idle();
        assert_eq!(gpu.queue.in_flight.lock().unwrap().retired, retired);
        assert!(gpu.queue.nearly_full());
        let prior = crate::work_here();
        let waited = crate::gpu_waited_here();
        let duration = gpu.queue.wait_past_for(MOST_IN_FLIGHT, Duration::from_millis(20)).unwrap();
        let after = crate::work_here().since(prior);
        assert!(duration >= Duration::from_millis(15));
        assert!(after.waits > 0 && after.waited_ms > 0.0);
        assert!(crate::gpu_waited_here().saturating_sub(waited) >= duration);
        assert_eq!(gpu.queue.in_flight.lock().unwrap().retired, retired);
        assert!(gpu.queue.nearly_full(), "timeout must not make the unproved prefix disappear");
        gpu.queue.wait_past_for(MOST_IN_FLIGHT, Duration::from_secs(5)).unwrap();
        assert_eq!(gpu.queue.in_flight.lock().unwrap().len(), MOST_IN_FLIGHT / 2);
        crate::model_slow(&gpu.device, None);
        gpu.wait().unwrap();
        gpu.queue.seen_idle();
        assert!(!gpu.queue.filling());
        assert_eq!(gpu.errors(), 0);
    }

    /// A queue caught up (as a read does before it takes the canvas) has room for half of
    /// [`MOST_IN_FLIGHT`] submissions more, none of which waits: before, a read's own submissions,
    /// sent in its hold of the canvas, waited there for the older half of the GPU's backlog.
    /// Printed: how many submissions were in flight before and after catching up.
    #[test]
    fn a_caught_up_queue_sends_half_its_most_without_a_wait() {
        let Ok(gpu) = crate::Gpu::headless() else { return eprintln!("skipped: no GPU") };
        let send = || gpu.queue.submit([gpu.device.create_command_encoder(&Default::default()).finish()]);
        let in_flight = || gpu.queue.in_flight.lock().unwrap().len();
        for _ in 0..MOST_IN_FLIGHT + 5 {
            send();
        }
        let before = in_flight();
        gpu.queue.catch_up();
        let after = in_flight();
        println!("in flight: {before} before catching up, {after} after");
        assert!(before <= MOST_IN_FLIGHT && after <= MOST_IN_FLIGHT / 2, "{before} in flight, then {after}");
        for i in 0..MOST_IN_FLIGHT / 2 {
            send();
            assert_eq!(in_flight(), after + i + 1, "submission {i} after catching up waited");
        }
    }
}
