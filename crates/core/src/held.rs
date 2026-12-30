//! Who holds a lock, and since when. A call that waits on one a long time (the app's own thread
//! waiting on the canvas would freeze the interface) says in the log what held it, on which thread
//! and for how long, so a log shared after a freeze names its cause.

use std::panic::Location;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// A wait on a lock longer than this goes in the log, with what held it.
pub(crate) const LONG_WAIT: Duration = Duration::from_secs(1);

/// A wait of the app's own thread for the canvas shorter than this isn't kept for a freeze's line
/// (see [`CanvasWait`]).
const WAIT_KEPT: Duration = Duration::from_millis(2);

/// The name of the thread that draws a window's frames on the tablets (no longer than the 15 bytes
/// Linux keeps of a thread's name).
pub(crate) const FRAME_THREAD: &str = "procraft-render";

#[cfg(test)]
std::thread_local! {
    /// How many times this thread has taken a lock told to a [`Holder`] (the canvas's): for the
    /// tests' look at what the app's thread takes.
    pub(crate) static TAKEN_HERE: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// A call kept from a lock this long goes before what takes the lock again and again (the frames),
/// with those its thread makes right after (see [`Holder::others_due`]).
const LONG_TURN: Duration = Duration::from_millis(30);

/// How soon after its last a thread's next call counts as right after it (a weak tablet is some
/// milliseconds at what each gave).
const NEXT_CALL: Duration = Duration::from_millis(8);

/// Where a lock was last taken, on which thread, and when; and which calls wait for it.
#[derive(Default)]
pub(crate) struct Holder {
    last: parking_lot::Mutex<Option<Taken>>,
    turns: parking_lot::Mutex<Turns>,
}

#[derive(Clone, Debug)]
struct Taken {
    at: &'static Location<'static>,
    thread: Arc<str>,
    #[cfg(test)]
    id: std::thread::ThreadId,
    since: Instant,
}

/// Since when each of the interface's calls waiting for the lock waits, and the thread whose call
/// last had it after a long wait ([`LONG_TURN`]), with when that thread last took it (whoever took
/// it since: the frames' loop does between any two frames).
#[derive(Default)]
struct Turns {
    waiting: Vec<Instant>,
    had: Option<RecentCall>,
}

struct RecentCall {
    thread: std::thread::ThreadId,
    last: Instant,
    offered: Option<crate::frame_loop::Generation>,
}

impl Holder {
    /// The lock was just taken at `at`, on this thread.
    pub(crate) fn took(&self, at: &'static Location<'static>) {
        #[cfg(test)]
        TAKEN_HERE.with(|n| n.set(n.get() + 1));
        let thread = THREAD.with(Arc::clone);
        let (id, since) = (std::thread::current().id(), Instant::now());
        *self.last.lock() = Some(Taken {
            at,
            thread,
            #[cfg(test)]
            id,
            since,
        });
        if let Some(call) = self.turns.lock().had.as_mut().filter(|call| call.thread == id) {
            call.last = since;
            call.offered = None;
        }
    }

    /// `take` waits for the lock and has it: known meanwhile to [`Holder::others_due`], if the
    /// calling thread is the interface's (work of our own beside the frames can wait for them).
    pub(crate) fn waiting<T>(&self, take: impl FnOnce() -> T) -> T {
        if !interface_s() {
            return take();
        }
        let since = Instant::now();
        self.turns.lock().waiting.push(since);
        let taken = take();
        let mut turns = self.turns.lock();
        if let Some(at) = turns.waiting.iter().position(|w| *w == since) {
            turns.waiting.swap_remove(at);
        }
        if since.elapsed() >= LONG_TURN {
            turns.had = Some(RecentCall { thread: std::thread::current().id(), last: Instant::now(), offered: None });
        }
        taken
    }

    /// A tool polling for the next frame would renew its own priority every 4 ms.
    /// Offer one turn from this caller's run of reads. Its next lock cancels any unused offer.
    pub(crate) fn offer_frame(&self, loops: &crate::frame_loop::DrawLoops, owner: std::thread::ThreadId) {
        let here = std::thread::current().id();
        if let Some(call) = self.turns.lock().had.as_mut().filter(|call| call.thread == here) {
            call.offered = loops.foreign(owner);
        }
    }

    /// Whether the thread asking, about to take the lock again, is to let others go first: a call
    /// has waited long for it, or the thread of one that did takes it still, one call right after
    /// another.
    pub(crate) fn others_due(&self, scope: &crate::frame_loop::DrawScope<'_>) -> bool {
        let mut turns = self.turns.lock();
        if turns.waiting.iter().any(|since| since.elapsed() >= LONG_TURN) {
            return true;
        }
        let Some(call) = turns.had.as_mut() else { return false };
        if call.thread == std::thread::current().id() || call.last.elapsed() >= NEXT_CALL {
            turns.had = None;
            return false;
        }
        if call.offered.as_ref().is_some_and(|offer| scope.accepts(offer)) {
            call.offered = None;
            return false;
        }
        true
    }

    /// How long ago the lock was last taken (not knowing whether it has been let go since).
    pub(crate) fn taken_ago(&self) -> Option<Duration> {
        self.last.lock().as_ref().map(|t| t.since.elapsed())
    }

    /// Whether the calling thread is the one that took the lock last: waiting for it while it is still
    /// held, it waits for itself.
    #[cfg(test)]
    pub(crate) fn is_own(&self) -> bool {
        self.last.lock().as_ref().is_some_and(|t| t.id == std::thread::current().id())
    }

    /// The thread that took the lock last (the tests put a wait on it down to that thread).
    #[cfg(test)]
    pub(crate) fn thread(&self) -> Option<Arc<str>> {
        self.last.lock().as_ref().map(|t| Arc::clone(&t.thread))
    }

    /// Who took the lock last, where and how long ago, as the log says it.
    pub(crate) fn said(&self) -> String {
        match self.last.lock().clone() {
            Some(t) => format!("taken at {} on {} {} ms before", place(t.at), t.thread, t.since.elapsed().as_millis()),
            None => "not taken yet".to_owned(),
        }
    }
}

/// A wait of the app's own thread for the canvas, for the line of the freeze it was part of (see
/// `watch_notes.rs`): where it waited, how long and until when, and who had the canvas last as the
/// wait ended, with how long they had had it.
#[derive(Clone, Debug)]
pub(crate) struct CanvasWait {
    at: &'static Location<'static>,
    pub(crate) long: Duration,
    pub(crate) ended: Instant,
    behind: Option<Taken>,
}

impl CanvasWait {
    /// Whether a frame had the canvas.
    pub(crate) fn behind_a_frame(&self) -> bool {
        self.behind.as_ref().is_some_and(|t| &*t.thread == FRAME_THREAD)
    }

    /// "`long` ms at `where`: taken at `where` on `thread` `ms` ms before", before the wait's end.
    pub(crate) fn said(&self) -> String {
        let behind = self.behind.as_ref().map_or_else(String::new, |t| {
            let held = self.ended.saturating_duration_since(t.since).as_millis();
            format!(": taken at {} on {} {held} ms before", place(t.at), t.thread)
        });
        format!("{} ms at {}{behind}", self.long.as_millis(), place(self.at))
    }

    /// A wait of `long` until `ended`, behind `thread`, which had had the canvas for `held`.
    #[cfg(test)]
    #[track_caller]
    pub(crate) fn made_up(long: Duration, ended: Instant, thread: &str, held: Duration) -> CanvasWait {
        let at = Location::caller();
        CanvasWait {
            at,
            long,
            ended,
            behind: Some(Taken { at, thread: thread.into(), id: std::thread::current().id(), since: ended - held }),
        }
    }
}

/// This thread waited `long` for the canvas at `at`, whether it then got it or gave up, `holder`
/// still naming who had it: kept for a freeze's line if this is the app's own thread.
pub(crate) fn note_wait(at: &'static Location<'static>, long: Duration, holder: &Holder) {
    if long >= WAIT_KEPT && APPS_OWN.with(|own| *own) {
        let behind = holder.last.lock().clone();
        crate::watch_notes::canvas_waited(CanvasWait { at, long, ended: Instant::now(), behind });
    }
}

/// Whether the calling thread is the interface's: one Rust didn't start (the tablets'), or the
/// program's first (the desktop's). Each thread of our own beside the frames has a name.
fn interface_s() -> bool {
    std::thread::current().name().is_none_or(|name| name == "main")
}

/// `at` as the log says it: the file in the crate and the line.
pub(crate) fn place(at: &Location<'_>) -> String {
    let file = at.file().rsplit(['/', '\\']).next().unwrap_or(at.file());
    format!("{file}:{}", at.line())
}

std::thread_local! {
    /// This thread's name, read once.
    static THREAD: Arc<str> = Arc::from(thread_name());
    /// Whether this is the app's own thread, looked at once (see [`apps_own_thread`]).
    static APPS_OWN: bool = apps_own_thread();
}

/// Whether the calling thread is the app's own, which the interface runs on: the process's first,
/// on every platform.
fn apps_own_thread() -> bool {
    #[cfg(target_os = "ios")]
    {
        objc2::MainThreadMarker::new().is_some()
    }
    #[cfg(not(target_os = "ios"))]
    {
        // (the desktop's, which Rust names; on Android Rust didn't start it, and it is the one
        // whose number is the process's)
        std::thread::current().name() == Some("main")
            || crate::device::proc_file("thread-self/stat").is_some_and(|stat| first_thread(&stat, std::process::id()))
    }
}

/// Whether the thread a `/proc/thread-self/stat` tells of (its number first) is the first of the
/// process `process`.
#[cfg_attr(target_os = "ios", allow(dead_code))]
fn first_thread(stat: &str, process: u32) -> bool {
    stat.split_whitespace().next().and_then(|n| n.parse().ok()) == Some(process)
}

#[cfg(test)]
std::thread_local! {
    /// This thread's longest wait on the canvas since it was last taken (see [`take_longest_wait`]).
    static LONGEST: std::cell::Cell<Option<(Duration, &'static Location<'static>)>> = const { std::cell::Cell::new(None) };
}

#[cfg(test)]
std::thread_local! {
    /// What held the canvas as this thread's longest wait on it ended (see [`longest_wait_behind`]).
    static BEHIND: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
}

/// This thread waited `long` for the canvas at `at`, `holder` still naming who had it before
/// (kept for the tests' look at what the app's thread waits on: see [`take_longest_wait`]).
#[cfg_attr(not(test), allow(unused_variables))]
pub(crate) fn waited(at: &'static Location<'static>, long: Duration, holder: &Holder) {
    #[cfg(test)]
    LONGEST.with(|most| {
        if most.get().is_none_or(|(was, _)| long > was) {
            most.set(Some((long, at)));
            BEHIND.with(|behind| *behind.borrow_mut() = holder.said());
        }
    });
}

/// Who held the canvas as this thread's longest wait on it ended (where it was taken, on which
/// thread and how long before): a test that finds the wait too long says what it was behind.
#[cfg(test)]
pub(crate) fn longest_wait_behind() -> String {
    BEHIND.with(|behind| behind.borrow().clone())
}

/// Observe the same record without changing which wait wins or clearing it.
#[cfg(test)]
pub(crate) fn longest_wait_so_far() -> Option<(Duration, &'static Location<'static>)> {
    LONGEST.get()
}

/// This thread's longest wait on the canvas since this was last asked, and where it waited.
#[cfg(test)]
pub(crate) fn take_longest_wait() -> Option<(Duration, &'static Location<'static>)> {
    LONGEST.with(std::cell::Cell::take)
}

/// The calling thread's name, as the log says it: the system's name for it where there is one
/// (the app's own thread, which Rust didn't start, has no name of Rust's).
pub(crate) fn thread_name() -> String {
    if let Some(name) = crate::device::proc_file("thread-self/comm")
        && !name.trim().is_empty()
    {
        return name.trim().to_owned();
    }
    let t = std::thread::current();
    t.name().map_or_else(|| format!("{:?}", t.id()), str::to_owned)
}

/// One disk-stall measurement thread, one canvas, and only its worst over-budget touch.
/// The preceding acquisition says who last took the lock. Its hold time is unknown.
#[cfg(test)]
pub(crate) mod disk_touch {
    use super::{Duration, Holder, Instant, Location, Taken};
    use std::cell::RefCell;

    #[derive(Default)]
    struct Group {
        count: usize,
        total: Duration,
        // Duration, wait start, caller and last recorded foreign acquisition at takeover.
        longest: Option<(Duration, Instant, &'static Location<'static>, Option<Taken>)>,
    }

    // Source locations may contain a build directory. Format only the existing basename/line,
    // column and bounded owner class, not the raw Location or arbitrary thread names.
    impl std::fmt::Debug for Group {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            let longest = self.longest.as_ref().map(|(duration, began, at, previous)| {
                let previous = previous.as_ref().map(|t| {
                    let owner = match t.thread.as_ref() {
                        "autosave" => "autosave",
                        "render" | super::FRAME_THREAD => "render",
                        _ => "other",
                    };
                    (super::place(t.at), t.at.column(), owner, t.id, t.since)
                });
                (*duration, *began, super::place(at), at.column(), previous)
            });
            f.debug_struct("Group")
                .field("count", &self.count)
                .field("total", &self.total)
                .field("longest", &longest)
                .finish()
        }
    }

    #[derive(Debug, Default)]
    struct Waits {
        blocking: Group,
        timed: Group,
        timeouts: Group,
    }

    struct Trace {
        holder: *const Holder,
        read_only: bool,
        ordinal: usize,
        active: Option<Waits>,
        worst: Option<(Duration, Instant, &'static str, f64, usize, Waits)>,
    }

    std::thread_local! {
        static TRACE: RefCell<Option<Box<Trace>>> = const { RefCell::new(None) };
    }

    // Borrow the holder for pointer comparison and keep cleanup on the measuring thread, even on unwind.
    pub(crate) struct Scope<'a>(&'a Holder, std::marker::PhantomData<std::rc::Rc<()>>);

    impl Drop for Scope<'_> {
        fn drop(&mut self) {
            TRACE.take();
        }
    }

    pub(crate) fn enable(holder: &Holder) -> Option<Scope<'_>> {
        if std::env::var("PROCRAFT_DISK_TOUCH_TRACE").as_deref() != Ok("1") {
            return None;
        }
        arm(holder, false)
    }

    // Reuse the exact blocking stamps recorded by Shared::lock, including on a cold view read.
    // One interface thread, one Holder, no last-holder lookup or timed-probe aggregation.
    pub(crate) fn reads(holder: &Holder) -> Option<Scope<'_>> {
        arm(holder, true)
    }

    fn arm(holder: &Holder, read_only: bool) -> Option<Scope<'_>> {
        TRACE.with_borrow_mut(|slot| {
            if slot.is_some() {
                return None;
            }
            let active = read_only.then(Waits::default);
            *slot = Some(Box::new(Trace { holder, ordinal: 0, active, worst: None, read_only }));
            Some(Scope(holder, std::marker::PhantomData))
        })
    }

    pub(crate) fn begin(holder: &Holder) {
        TRACE.with_borrow_mut(|slot| {
            if let Some(trace) = slot.as_mut().filter(|t| std::ptr::eq(t.holder, holder)) {
                trace.ordinal += 1;
                trace.active = Some(Waits::default());
            }
        });
    }

    pub(crate) fn end(
        holder: &Holder,
        event: &'static str,
        stroke: f64,
        started: Instant,
        elapsed: Duration,
        limit: Duration,
    ) {
        TRACE.with_borrow_mut(|slot| {
            let Some(trace) = slot.as_mut().filter(|t| std::ptr::eq(t.holder, holder)) else { return };
            if let Some(waits) = trace.active.take()
                && elapsed > limit
                && trace.worst.as_ref().is_none_or(|w| elapsed > w.0)
            {
                trace.worst = Some((elapsed, started, event, stroke, trace.ordinal, waits));
            }
        });
    }

    /// Called before Holder::took replaces the record. A timeout has no acquisition to attribute.
    pub(crate) fn record(
        holder: &Holder,
        at: &'static Location<'static>,
        began: Instant,
        long: Duration,
        timed: Option<bool>,
    ) {
        let _ = TRACE.try_with(|slot| {
            let mut slot = slot.borrow_mut();
            let Some(trace) = slot.as_mut().filter(|t| std::ptr::eq(t.holder, holder)) else { return };
            if trace.read_only {
                if timed.is_none()
                    && let Some(waits) = &mut trace.active
                    && waits.blocking.longest.as_ref().is_none_or(|w| long > w.0)
                {
                    waits.blocking.longest = Some((long, began, at, None));
                }
                return;
            }
            let Some(waits) = &mut trace.active else { return };
            let group = match timed {
                None => &mut waits.blocking,
                Some(true) => &mut waits.timed,
                Some(false) => &mut waits.timeouts,
            };
            group.count += 1;
            group.total += long;
            if group.longest.as_ref().is_none_or(|w| long > w.0) {
                let previous = if timed == Some(false) {
                    None
                } else {
                    holder.last.try_lock().and_then(|last| last.clone()).filter(|t| t.id != std::thread::current().id())
                };
                group.longest = Some((long, began, at, previous));
            }
        });
    }

    impl Scope<'_> {
        pub(crate) fn blocking_start(&self, wait: Duration, site: &Location<'_>) -> Option<Instant> {
            TRACE.with_borrow(|slot| {
                let trace = slot.as_ref().filter(|t| t.read_only && std::ptr::eq(t.holder, self.0))?;
                let (long, began, at, _) = trace.active.as_ref()?.blocking.longest.as_ref()?;
                (*long == wait && *at == site).then_some(*began)
            })
        }

        pub(crate) fn report(self, call: Duration) {
            if let Some(trace) = TRACE.take()
                && std::ptr::eq(trace.holder, self.0)
                && let Some((elapsed, started, event, stroke, ordinal, waits)) = trace.worst
                && elapsed == call
            {
                let event = match event {
                    "touch_down" | "touch_move" | "touch_tick" | "touch_up" => event,
                    _ => "other",
                };
                eprintln!(
                    "disk touch #{ordinal} {event} stroke_ms={stroke} started={started:?} elapsed={elapsed:?} {waits:?}"
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The app's own thread is known where Rust didn't start it (Android's), by its number.
    #[test]
    fn the_app_s_own_thread_is_the_process_s_first() {
        assert!(first_thread("11557 (oid.procraft) S 1071 1071 0 0 -1", 11557));
        assert!(!first_thread("11602 (procraft-render) S 1071 1071 0 0 -1", 11557));
        assert!(!first_thread("", 11557));
        assert!(FRAME_THREAD.len() <= 15, "Linux cuts a thread's name there");
    }

    #[test]
    fn the_holder_says_where_and_on_which_thread_the_lock_was_taken() {
        let h = Holder::default();
        assert_eq!(h.said(), "not taken yet");
        std::thread::Builder::new()
            .name("taker".into())
            .spawn({
                let h = std::sync::Arc::new(h);
                move || {
                    h.took(Location::caller());
                    let said = h.said();
                    assert!(said.starts_with("taken at held.rs:"), "{said}");
                    assert!(said.contains(" on taker "), "{said}");
                    assert!(said.ends_with(" ms before"), "{said}");
                }
            })
            .unwrap()
            .join()
            .unwrap();
    }

    /// A thread asking for the canvas it holds itself would wait for ever (an artwork's opening did, the
    /// lock taken twice in one line): the tests end there, both places named.
    #[test]
    fn a_thread_that_waits_for_itself_is_told() {
        let s = crate::CanvasSession::new(32, 32);
        let asked = std::thread::spawn(move || {
            let _held = s.shared.lock();
            let _again = s.shared.lock();
        });
        let said = asked.join().unwrap_err();
        let said = said.downcast_ref::<String>().unwrap();
        assert!(
            said.starts_with("the canvas is asked for at held.rs:") && said.contains("taken at held.rs:"),
            "{said}"
        );
    }

    /// The app's thread reads the canvas a dozen times as the layers change (as the tablet's
    /// `refresh` does, a call each, a moment between them), while every frame holds it 60 ms (as a
    /// weak tablet's do while its layers' cached pictures are made again: 200 to 700 ms each in the
    /// log of #644, where such reads kept the app from its input for 1 to 1.6 s and a second tap
    /// closed what the first had opened). They wait for the frame under way, not for one frame more
    /// at each read. Printed: how long the reads took, the frames meanwhile and the looks those were
    /// held back for. Bounds: half of the rounds within two frames and a half (a round may begin as
    /// one frame ends and have the next begin before its first), and at most three frames a round,
    /// not twelve.
    #[test]
    fn reads_one_after_another_wait_for_one_long_frame_not_one_each() {
        use std::sync::atomic::Ordering::Relaxed;
        const FRAME: u64 = 60;
        let Some(s) = crate::tests::session(64, 64) else { return };
        let running = crate::tests::run_loop(&s, crate::tests::READY);
        crate::tests::settled(&s);
        s.shared.frames_hold_ms.store(FRAME, Relaxed);
        s.shared.lock().needs_frame = true;
        s.shared.wake.notify_all();
        std::thread::sleep(Duration::from_millis(3 * FRAME));
        let before = s.activity().frames;
        s.shared.frames_held_back.store(0, Relaxed);
        let reads = |s: &crate::CanvasSession| {
            let pause = || std::thread::sleep(Duration::from_micros(300));
            let began = Instant::now();
            for _ in 0..3 {
                let _ = s.layers();
                pause();
                let _ = s.background();
                pause();
                let _ = s.has_selection();
                pause();
                let _ = s.transform_open();
                pause();
            }
            let took = began.elapsed();
            std::thread::sleep(Duration::from_millis(25));
            took
        };
        // (on a thread with no name, as the tablets' own is to Rust)
        let app = std::thread::scope(|threads| threads.spawn(|| (0..9).map(|_| reads(&s)).collect()).join());
        let mut rounds: Vec<Duration> = app.unwrap();
        let (frames, looks) = (s.activity().frames - before, s.shared.frames_held_back.load(Relaxed));
        s.shared.frames_hold_ms.store(0, Relaxed);
        drop(running);
        rounds.sort();
        println!(
            "12 reads while each frame holds the canvas {FRAME} ms: {rounds:?}; {frames} frames meanwhile, held back \
             for {looks} looks"
        );
        assert!(frames >= 5, "{frames} frames: the frames stopped");
        assert!(frames <= 9 * 3, "{frames} frames in 9 rounds of 12 reads");
        let middle = rounds[rounds.len() / 2];
        assert!(middle < Duration::from_millis(FRAME * 5 / 2), "{middle:?} for 12 reads");
    }

    /// A pen's stroke on a tablet whose frames hold the canvas 60 ms each, its touches handed over as
    /// they come (240 a second, for a second), is never held back for the app's other calls (see
    /// `Shared::others_first`): its own ask nothing of the canvas, and with the app's thread reading
    /// the layers meanwhile every 100 ms, which waits each time as long as lets its calls go first,
    /// the stroke's frames still come one right after another. Printed: the frames drawn and the looks
    /// they were held back for, the pen alone and with the reads. Bound: none held back.
    #[test]
    fn a_stroke_s_frames_are_never_held_back_for_other_calls() {
        use crate::PointerKind;
        use crate::tests::sample;
        use std::sync::atomic::Ordering::Relaxed;
        const FRAME: u64 = 60;
        let Some(s) = crate::tests::session(256, 256) else { return };
        s.shared.set_touch_mail_on(true);
        s.shared.set_frames_take_pen(true);
        let running = crate::tests::run_loop(&s, crate::tests::READY);
        crate::tests::settled(&s);
        let stroke = |from: f64, reading: bool| -> (u64, u64, u64) {
            let at = |k: u32| sample(20.0 + k as f32 * 0.9, 100.0, from + f64::from(k) * 1000.0 / 240.0);
            let began = Instant::now();
            drop(s.touch_down(1, PointerKind::Stylus, vec![at(0)]));
            // Each forced hold outlasts the touch mail's wait and requests another frame.
            // Admit the press first, keeping retries on its clock until the first move.
            while s.kept_input_due().is_some() && began.elapsed() < Duration::from_secs(5) {
                std::thread::sleep(Duration::from_millis(4));
                drop(s.touch_tick(from));
            }
            assert!(s.kept_input_due().is_none() && s.shared.pen_waits_for_frames(), "press did not open the stroke");
            {
                let mut st = s.shared.lock();
                assert!(st.stroke.is_some(), "no brush stroke for the press");
                s.shared.frames_hold_ms.store(FRAME, Relaxed);
                st.needs_frame = true;
            }
            s.shared.wake.notify_all();
            std::thread::sleep(Duration::from_millis(2));
            let (frames, _) = (s.activity().frames, s.shared.frames_held_back.swap(0, Relaxed));
            let mut reads = 0;
            for k in 1..240 {
                std::thread::sleep(Duration::from_secs_f64(1.0 / 240.0));
                drop(s.touch_move(1, vec![at(k)]));
                if s.kept_input_due().is_some() {
                    drop(s.touch_tick(at(k).time_ms + 1.0));
                }
                if reading && k % 24 == 0 {
                    let _ = (s.layers(), s.background(), s.has_selection());
                    reads += 1;
                }
            }
            let drawn = (s.activity().frames - frames, s.shared.frames_held_back.load(Relaxed), reads);
            assert!(s.shared.pen_waits_for_frames(), "the stroke is open all the while");
            drop(s.touch_up(1, vec![]));
            s.shared.frames_hold_ms.store(0, Relaxed);
            for k in 0..500 {
                if s.kept_input_due().is_none() && s.shared.lock().stroke.is_none() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(4));
                drop(s.touch_tick(at(240).time_ms + f64::from(k) * 4.0));
            }
            assert!(s.kept_input_due().is_none() && s.shared.lock().stroke.is_none(), "stroke did not drain");
            drawn
        };
        // (on a thread with no name, as the tablets' own is to Rust)
        let both = std::thread::scope(|t| t.spawn(|| [stroke(1e4, false), stroke(3e4, true)]).join()).unwrap();
        drop(running);
        println!("a stroke's frames, looks they were held back for, reads meanwhile: alone, beside reads {both:?}");
        for (frames, held_back, _) in both {
            assert!(frames >= 5, "{frames} frames: the frames stopped");
            assert_eq!(held_back, 0, "held back");
        }
    }
}
