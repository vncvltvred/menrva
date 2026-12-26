//! What a session does by itself: counted, so that a test (and the log, as the app goes away and
//! comes back) can tell that it does nothing while nothing changes; and the changes told to the
//! autosave, which waits for one rather than looking every few seconds.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Condvar, Mutex, PoisonError};
use std::time::Duration;

/// A session's own work since it began, as [`crate::CanvasSession::activity`] tells it.
#[derive(uniffi::Record, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Activity {
    /// Frames drawn into the window.
    pub frames: u64,
    /// Times the render thread woke to see whether to draw.
    pub wakeups: u64,
    /// Window images it couldn't have, or a surface that couldn't be configured, tried again.
    pub retries: u64,
    /// Times the autosave looked for changes to save.
    pub autosave_looks: u64,
    /// Frames that waited for the GPU to get through the frame before (see `frame_loop.rs`).
    pub coalesced: u64,
}

impl Activity {
    /// What was done between `before` and this.
    pub fn since(&self, before: &Activity) -> Activity {
        Activity {
            frames: self.frames.saturating_sub(before.frames),
            wakeups: self.wakeups.saturating_sub(before.wakeups),
            retries: self.retries.saturating_sub(before.retries),
            autosave_looks: self.autosave_looks.saturating_sub(before.autosave_looks),
            coalesced: self.coalesced.saturating_sub(before.coalesced),
        }
    }
}

/// The counts behind [`Activity`], each moved by the thread doing the work.
#[derive(Default)]
pub(crate) struct Counts {
    pub(crate) frames: AtomicU64,
    pub(crate) wakeups: AtomicU64,
    pub(crate) retries: AtomicU64,
    pub(crate) autosave_looks: AtomicU64,
    pub(crate) coalesced: AtomicU64,
    /// What the autosave waited for or did, one after another, and since when: for a test to say.
    #[cfg(test)]
    saver: std::sync::Mutex<Vec<(&'static str, std::time::Instant)>>,
}

impl Counts {
    #[cfg(test)]
    pub(crate) fn saver_at(&self, what: &'static str) {
        let mut steps = self.saver.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        steps.push((what, std::time::Instant::now()));
    }

    /// What the autosave has been at: each step, when it began and ended (the last, now).
    #[cfg(test)]
    pub(crate) fn saver_steps(&self) -> Vec<(&'static str, std::time::Instant, std::time::Instant)> {
        let steps = self.saver.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        let ends = steps.iter().skip(1).map(|s| s.1).chain([std::time::Instant::now()]);
        steps.iter().zip(ends).map(|(&(what, began), ended)| (what, began, ended)).collect()
    }

    pub(crate) fn add(counter: &AtomicU64) {
        counter.fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn now(&self) -> Activity {
        Activity {
            frames: self.frames.load(Ordering::Relaxed),
            wakeups: self.wakeups.load(Ordering::Relaxed),
            retries: self.retries.load(Ordering::Relaxed),
            autosave_looks: self.autosave_looks.load(Ordering::Relaxed),
            coalesced: self.coalesced.load(Ordering::Relaxed),
        }
    }
}

/// Sessions alive now (see [`live_sessions`]).
static LIVE: AtomicU64 = AtomicU64::new(0);

/// How many sessions are alive: made and not yet let go, counting what their own threads still
/// hold of them (the autosave, a fill, the render thread). With no artwork open and none being
/// made, exported or previewed, none: the apps check it once a canvas is left, as a session kept
/// alive keeps all its state (its brushes, its document) for as long as the app runs.
#[uniffi::export]
pub fn live_sessions() -> u64 {
    LIVE.load(Ordering::Relaxed)
}

/// One session alive while this is: kept in the session's shared state, so it counts until the
/// last of whatever holds that state lets go.
pub(crate) struct Alive(());

impl Alive {
    pub(crate) fn new() -> Alive {
        LIVE.fetch_add(1, Ordering::Relaxed);
        Alive(())
    }
}

impl Drop for Alive {
    fn drop(&mut self) {
        LIVE.fetch_sub(1, Ordering::Relaxed);
    }
}

/// Changes to the session, told to whoever waits for one (the autosave) without the canvas's lock:
/// a count that moves with each, and whether the session has gone.
#[derive(Default)]
pub(crate) struct Nudge {
    // Changes, closed, and the generation of the current autosave.
    state: Mutex<(u64, bool, u64)>,
    changed: Condvar,
}

impl Nudge {
    /// Something changed.
    pub(crate) fn nudge(&self) {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.0 = state.0.wrapping_add(1);
        self.changed.notify_all();
    }

    /// The session has gone: waits end, and none waits again.
    pub(crate) fn close(&self) {
        self.state.lock().unwrap_or_else(PoisonError::into_inner).1 = true;
        self.changed.notify_all();
    }

    /// The count as it is.
    pub(crate) fn seen(&self) -> u64 {
        self.state.lock().unwrap_or_else(PoisonError::into_inner).0
    }

    /// Starts or invalidates a saver. Called under the saving lock, with that lock's generation.
    /// Both the idle wait and the delay gathering changes (even a long failure backoff) end.
    pub(crate) fn saver_generation(&self, mine: u64) {
        self.state.lock().unwrap_or_else(PoisonError::into_inner).2 = mine;
        self.changed.notify_all();
    }

    /// Waits until the count has moved from `seen` (at most `timeout`, if given): the count then,
    /// or none once the session or this saver has gone. At the timeout without changes, `seen` again.
    pub(crate) fn wait_past(&self, mine: u64, seen: u64, timeout: Option<Duration>) -> Option<u64> {
        let state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let unchanged = |s: &mut (u64, bool, u64)| s.0 == seen && !s.1 && s.2 == mine;
        let state = match timeout {
            Some(t) => self.changed.wait_timeout_while(state, t, unchanged).unwrap_or_else(PoisonError::into_inner).0,
            None => self.changed.wait_while(state, unchanged).unwrap_or_else(PoisonError::into_inner),
        };
        (!state.1 && state.2 == mine).then_some(state.0)
    }

    /// Coalesces ordinary changes until the original delay ends, not restarting or shortening
    /// it with each change. Stopping/replacing the saver or closing the session ends it early.
    pub(crate) fn saver_delay(&self, mine: u64, delay: Duration) -> Option<u64> {
        let state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let state = self.changed.wait_timeout_while(state, delay, |s| !s.1 && s.2 == mine)
            .unwrap_or_else(PoisonError::into_inner).0;
        (!state.1 && state.2 == mine).then_some(state.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wait_ends_with_a_change_or_the_session_going_and_never_by_itself() {
        let nudge = std::sync::Arc::new(Nudge::default());
        let seen = nudge.seen();
        // nothing changes: a wait with a limit ends at it, unchanged
        let started = std::time::Instant::now();
        assert_eq!(nudge.wait_past(0, seen, Some(Duration::from_millis(30))), Some(seen));
        assert!(started.elapsed() >= Duration::from_millis(30));
        // a change from another thread ends a wait without a limit
        let other = std::sync::Arc::clone(&nudge);
        let changer = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(20));
            other.nudge();
        });
        assert_eq!(nudge.wait_past(0, seen, None), Some(seen + 1));
        changer.join().unwrap();
        // the session going ends it too, and says so
        let other = std::sync::Arc::clone(&nudge);
        let closer = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(20));
            other.close();
        });
        assert_eq!(nudge.wait_past(0, seen + 1, None), None);
        closer.join().unwrap();
        assert_eq!(nudge.wait_past(0, 0, None), None);
    }

    #[test]
    fn saver_stop_or_replacement_interrupts_both_waits_and_not_ordinary_edits() {
        use std::sync::{Arc, Barrier, mpsc};
        let nudge = Arc::new(Nudge::default());
        nudge.saver_generation(1);
        // Regular edits still coalesce for the original delay; no early return.
        let start = std::time::Instant::now();
        let other = Arc::clone(&nudge);
        let edit = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(5));
            other.nudge();
        });
        assert_eq!(nudge.saver_delay(1, Duration::from_millis(40)), Some(1));
        assert!(start.elapsed() >= Duration::from_millis(40));
        edit.join().unwrap();

        // The stopped generation can't wait for an edit or a 30-second backoff again. The
        // barrier and initial timeout ensure we observe cancellation of outstanding waits.
        let ready = Arc::new(Barrier::new(3));
        let (tx, rx) = mpsc::channel();
        let mut workers = Vec::new();
        for delay in [false, true] {
            let (nudge, ready, tx) = (Arc::clone(&nudge), Arc::clone(&ready), tx.clone());
            workers.push(std::thread::spawn(move || {
                ready.wait();
                let result = if delay {
                    nudge.saver_delay(1, Duration::from_secs(30))
                } else {
                    nudge.wait_past(1, 1, None)
                };
                tx.send((delay, result)).unwrap();
            }));
        }
        ready.wait();
        assert!(matches!(rx.recv_timeout(Duration::from_millis(50)), Err(mpsc::RecvTimeoutError::Timeout)));
        nudge.saver_generation(2);
        let first = rx.recv_timeout(Duration::from_secs(2)).expect("stopped saver exits promptly");
        let second = rx.recv_timeout(Duration::from_secs(2)).expect("both waits were stopped");
        assert_ne!(first.0, second.0);
        assert_eq!((first.1, second.1), (None, None));
        for worker in workers {
            worker.join().unwrap();
        }
        // Stop/start before the worker enters its wait is not lost either.
        assert_eq!(nudge.wait_past(1, nudge.seen(), None), None);
        assert_eq!(nudge.saver_delay(1, Duration::from_secs(30)), None);
        assert_eq!(nudge.saver_delay(2, Duration::ZERO), Some(1));
    }
}
