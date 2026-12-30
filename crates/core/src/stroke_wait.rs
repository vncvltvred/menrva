//! Unit tests only. Build with MENRVA_STROKE_WAIT_TRACE=1 for numeric rows at
//! the existing off-owner flush log. Ordinals group calls, never certify work.
use crate::State;
use std::cell::Cell;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

pub(super) fn enabled() -> bool {
    option_env!("MENRVA_STROKE_WAIT_TRACE") == Some("1")
}

#[derive(Clone, Copy)]
pub(super) enum Exit {
    Stop = 1,
    NoForeignFrame = 2,
    NoUsableGpu = 4,
    NoReportedWork = 8,
    Deadline = 16,
}

#[derive(Clone, Copy)]
struct Row {
    tool: u8,
    epoch: usize,
    state: *const State,
    canvas: Option<u64>,
    start: Instant,
    exit: u8,
    flags: u8,
    frames: u64,
    phase: u8,
    direct: u8,
    // Cumulative microseconds from wait start and cumulative queued stamps.
    left: (u128, u64),
    finished: (u128, u64),
    settled: (u128, u64),
}

std::thread_local! {
    static ACTIVE: Cell<Option<Row>> = const { Cell::new(None) };
}

// Declared before the State guard. Restore the outer scope on every return,
// including refusal or unwind. The address is compared only and never logged.
pub(super) struct Scope(Option<Row>);

pub(super) fn scope(tool: u8) -> Option<Scope> {
    static NEXT: AtomicUsize = AtomicUsize::new(1);
    if !enabled() {
        return None;
    }
    let row = Row {
        tool,
        epoch: NEXT.fetch_add(1, Ordering::Relaxed),
        state: std::ptr::null(),
        canvas: None,
        start: Instant::now(),
        exit: 0,
        flags: 0,
        frames: 0,
        phase: 0,
        direct: 0,
        left: (0, 0),
        finished: (0, 0),
        settled: (0, 0),
    };
    Some(Scope(ACTIVE.replace(Some(row))))
}

impl Drop for Scope {
    fn drop(&mut self) {
        ACTIVE.set(self.0);
    }
}

fn sample(st: &State, start: Instant) -> (u128, u64) {
    (start.elapsed().as_micros(), st.canvas.as_ref().map_or(0, |c| c.stamps_queued()))
}

pub(super) fn leave(st: &State, start: Instant, exit: Exit) {
    if enabled()
        && let Some(mut row) = ACTIVE.get()
    {
        row.start = start;
        row.state = st;
        row.canvas = st.canvas.as_ref().map(|c| c.id());
        row.left = sample(st, start);
        row.exit = exit as u8;
        row.flags = u8::from(st.hidden)
            | (u8::from(st.holding_frames) << 1)
            | (u8::from(st.needs_frame) << 2)
            | (u8::from(st.stroke.is_some()) << 3)
            | (u8::from(st.frame_thread.is_none()) << 4)
            | (u8::from(st.gpu.is_none()) << 5)
            | (u8::from(st.canvas.is_none()) << 6);
        row.frames = st.frames;
        row.phase = 1;
        ACTIVE.set(Some(row));
    }
}

fn current(st: &State) -> Option<Row> {
    if !enabled() {
        return None;
    }
    ACTIVE.get().filter(|r| std::ptr::eq(r.state, st) && r.canvas == st.canvas.as_ref().map(|c| c.id()))
}

pub(super) fn finished(st: &State) {
    if let Some(mut row) = current(st) {
        row.finished = sample(st, row.start);
        row.phase = 2;
        ACTIVE.set(Some(row));
    }
}

pub(super) fn settled(st: &State) {
    if let Some(mut row) = current(st) {
        row.settled = sample(st, row.start);
        row.phase = 3;
        ACTIVE.set(Some(row));
    }
}

// Attribute only the immediately following flush. Any nested flush gets 0.
pub(super) fn direct(st: &State, which: u8) {
    if let Some(mut row) = current(st) {
        row.direct = which;
        ACTIVE.set(Some(row));
    }
}

pub(super) struct Flush(Option<(Row, (u128, u64))>);

pub(super) fn entering(st: &State) -> Flush {
    Flush(current(st).map(|mut row| {
        let here = (row, sample(st, row.start));
        row.direct = 0;
        ACTIVE.set(Some(row));
        here
    }))
}

impl Flush {
    pub(super) fn report(self, stamps: u64, age: Option<Duration>) {
        let age = age.map_or(u128::MAX, |d| d.as_micros());
        if let Some((r, entered)) = self.0 {
            let (wait, q0) = r.left;
            let (finish, q1) = r.finished;
            let (settle, q2) = r.settled;
            let (flush, q3) = entered;
            let after = r.start.elapsed().as_micros();
            eprintln!(
                "stroke_wait_v1 {} {} {} {} {} {} {} {wait} {finish} {settle} {flush} {after} {q0} {q1} {q2} {q3} {age} {stamps}",
                r.tool, r.epoch, r.exit, r.flags, r.frames, r.phase, r.direct
            );
        } else {
            eprintln!("stroke_wait_v1 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 {age} {stamps}");
        }
    }
}
