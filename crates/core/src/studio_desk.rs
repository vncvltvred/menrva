//! The brush open in the brush studio as its controls see it, beside the canvas's lock: the app's
//! own thread reads and sets it as a slider moves, and never waits for the canvas. Free, the canvas
//! is read and set at once, and the brush copied here as it is then; held longer than a frame
//! usually holds it, the copy is read and set in its place, and the change is made to the brush
//! itself, in its turn, by whoever takes the canvas next (see [`Shared::do_later`]). A slider of
//! the studio's waited on an autosave that held the canvas more than ten seconds, and Android ended
//! the app as not responding.

use std::sync::atomic::Ordering;

use menrva_engine::brush::{Brush, FullGrain};

use crate::touch::mail::WAIT_MOST;
use crate::{CanvasSession, Shared, State};

/// Something set in the session once the canvas is free.
pub(crate) type Later = Box<dyn FnOnce(&mut State) + Send>;

/// The studio's brush as last seen or set, and what is set once the canvas is free, in order.
#[derive(Default)]
pub(crate) struct Desk {
    // (boxed: the session's shared part is kept small, see `stack_tests.rs`)
    open: Option<Box<OnDesk>>,
    later: Vec<Later>,
    /// The folder the brushes' big images are in.
    grains: Option<std::path::PathBuf>,
    #[cfg(test)]
    actual_copies: u64,
}

/// The studio's brush, whole, whether a dual brush's second is the part shown, the name it shows,
/// and the one it showed as the studio opened.
struct OnDesk {
    whole: Brush,
    second: bool,
    name: String,
    opened_name: String,
}

/// The studio's brush to read or set: the library's own, or the copy beside the canvas's lock.
pub(crate) struct Bench<'a> {
    pub(crate) whole: &'a mut Brush,
    pub(crate) second: &'a mut bool,
}

impl Bench<'_> {
    /// The part being edited: a dual brush's first or second, as shown.
    pub(crate) fn part(&mut self) -> Option<&mut Brush> {
        if *self.second { self.whole.secondary.as_deref_mut() } else { Some(&mut *self.whole) }
    }

    /// The part being edited, about to change: its preview is drawn afresh from now on.
    pub(crate) fn change(&mut self) -> Option<&mut Brush> {
        // a dual brush's shows both parts
        self.whole.thumbnail = None;
        let brush = self.part()?;
        brush.thumbnail = None;
        Some(brush)
    }
}

impl Shared {
    /// The studio's brush copied to the desk as it is in `st`, after it changed there (the desk
    /// cleared with the studio closed).
    pub(crate) fn desk_seen(&self, st: &mut State) {
        let name = st.studio_at().and_then(|at| st.brush_display_name(at));
        let mut desk = self.desk.lock();
        desk.grains = st.grain_store.folder().map(std::path::Path::to_path_buf);
        let opened_name = desk.open.take().map(|open| open.opened_name);
        if let (Some(name), Some(bench)) = (name, st.bench()) {
            let opened_name = opened_name.unwrap_or_else(|| name.clone());
            desk.open = Some(Box::new(OnDesk { whole: bench.whole.clone(), second: *bench.second, name, opened_name }));
            #[cfg(test)]
            {
                desk.actual_copies += 1;
            }
        }
    }

    /// `read` of the studio's brush, the canvas not waited for (see the module's notes); none with
    /// no studio open.
    #[track_caller]
    pub(crate) fn studio_read<T>(&self, read: impl Fn(&mut Bench<'_>) -> T) -> Option<T> {
        if let Some(mut st) = self.studio_lock() {
            return st.bench().map(|mut bench| read(&mut bench));
        }
        let mut desk = self.desk.lock();
        desk.open.as_mut().map(|open| read(&mut Bench { whole: &mut open.whole, second: &mut open.second }))
    }

    /// `edit` of the studio's brush, the canvas not waited for: made now where it is free, else to
    /// the copy, and to the brush itself once the canvas is free. What it gives; none with no
    /// studio open.
    #[track_caller]
    pub(crate) fn studio_edit<T>(&self, edit: impl Fn(&mut Bench<'_>) -> T + Send + 'static) -> Option<T> {
        self.studio_edit_with_origin(edit).map(|(value, _)| value)
    }

    /// As studio_edit, also marking a result from the provisional desk (true) rather
    /// than the actual State (false). Its queued replay and admission are unchanged.
    #[track_caller]
    pub(crate) fn studio_edit_with_origin<T>(
        &self,
        edit: impl Fn(&mut Bench<'_>) -> T + Send + 'static,
    ) -> Option<(T, bool)> {
        if let Some(mut st) = self.studio_lock() {
            let made = st.bench().map(|mut bench| edit(&mut bench));
            self.desk_seen(&mut st);
            return made.map(|value| (value, false));
        }
        let mut desk = self.desk.lock();
        let open = desk.open.as_mut()?;
        let made = edit(&mut Bench { whole: &mut open.whole, second: &mut open.second });
        let set = Box::new(move |st: &mut State| {
            if let Some(mut bench) = st.bench() {
                edit(&mut bench);
            }
        });
        self.keep_for_later(&mut desk, set);
        Some((made, true))
    }

    /// Like the ordinary owner admission, but its exact control edit reports whether it changed
    /// the actual/provisional brush. A no-op still returns its authoritative view receipt and
    /// origin; it needs neither a whole-brush desk refresh nor another boxed queued mutation.
    /// Real edits keep the existing ordered replay and refresh of the active owner.
    #[track_caller]
    pub(crate) fn studio_edit_if_changed<T>(
        &self,
        edit: impl Fn(&mut Bench<'_>) -> Option<(T, bool)> + Send + 'static,
    ) -> Option<(T, bool, bool)> {
        if let Some(mut st) = self.studio_lock() {
            let (value, changed) = {
                let mut bench = st.bench()?;
                edit(&mut bench)?
            };
            if changed {
                self.desk_seen(&mut st);
            }
            return Some((value, false, changed));
        }
        let mut desk = self.desk.lock();
        let (value, changed) = {
            let open = desk.open.as_mut()?;
            edit(&mut Bench { whole: &mut open.whole, second: &mut open.second })?
        };
        if changed {
            let set = Box::new(move |st: &mut State| {
                if let Some(mut bench) = st.bench() {
                    let _ = edit(&mut bench);
                }
            });
            self.keep_for_later(&mut desk, set);
        }
        Some((value, true, changed))
    }

    /// The studio's brush named `name` by `set` once the canvas is free, it being held now (see
    /// [`crate::CanvasSession::set_studio_name`]): the name shown meanwhile, the one it had as the
    /// studio opened for a name of nothing. None with no studio open.
    pub(crate) fn studio_name_later(&self, name: &str, set: Later) -> Option<String> {
        let mut desk = self.desk.lock();
        let open = desk.open.as_mut()?;
        open.name = if name.is_empty() { open.opened_name.clone() } else { name.to_owned() };
        let shown = open.name.clone();
        if !name.is_empty() {
            open.whole.name.clone_from(&shown);
            open.whole.stock_name = Some(false);
        }
        self.keep_for_later(&mut desk, set);
        Some(shown)
    }

    /// `set` in the session now if the canvas is free, else by whoever takes it next: never waited
    /// for.
    #[track_caller]
    pub(crate) fn set_soon(&self, set: impl FnOnce(&mut State) + Send + 'static) {
        match self.studio_lock() {
            Some(mut st) => set(&mut st),
            None => self.keep_for_later(&mut self.desk.lock(), Box::new(set)),
        }
    }

    /// The pixels of `grain`, a big image of the studio's brush: with the canvas held, from its file,
    /// as the session reads it. (One not in a file yet only the session has.)
    pub(crate) fn full_grain(&self, grain: &FullGrain) -> Option<std::sync::Arc<Vec<u8>>> {
        if let Some(mut st) = self.studio_lock() {
            return st.grain_store.pixels(grain);
        }
        let folder = self.desk.lock().grains.clone();
        let read = folder.and_then(|folder| crate::grain_store::read(&folder, grain));
        read.map(std::sync::Arc::new).or_else(|| self.lock().grain_store.pixels(grain))
    }

    fn keep_for_later(&self, desk: &mut Desk, set: Later) {
        desk.later.push(set);
        self.set_later.store(true, Ordering::Release);
    }

    /// What was set while the canvas was held, set now that it is (held as `st`), in order.
    pub(crate) fn do_later(&self, st: &mut State) {
        if !self.set_later.load(Ordering::Acquire) {
            return;
        }
        let later = {
            let mut desk = self.desk.lock();
            self.set_later.store(false, Ordering::Release);
            std::mem::take(&mut desk.later)
        };
        for set in later {
            set(st);
        }
    }

    /// The lock for the studio's controls: if the canvas is free, or comes free within a frame's
    /// usual hold.
    #[track_caller]
    pub(crate) fn studio_lock(&self) -> Option<parking_lot::MutexGuard<'_, State>> {
        // (as it was, the canvas waited for: the tests' comparison)
        #[cfg(test)]
        if self.studio_waits.load(Ordering::Relaxed) {
            return Some(self.lock());
        }
        self.lock_soon(WAIT_MOST)
    }
}

#[uniffi::export]
impl CanvasSession {
    /// Whether the canvas is free, or comes free within a frame's usual hold: asked on the app's own
    /// thread before what it does with the canvas in one go (a brush chosen, the studio opened),
    /// which it leaves until the canvas is free otherwise (see [`CanvasSession::await_canvas`]).
    pub fn canvas_free_soon(&self) -> bool {
        self.shared.free_soon(WAIT_MOST)
    }

    /// Waits until nothing holds the canvas: on a thread of the app's that may wait, never its own.
    pub fn await_canvas(&self) {
        drop(self.shared.lock());
    }
}

#[cfg(test)]
mod tests {
    // (the helpers too are the test's)
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]

    use std::sync::Arc;
    use std::sync::atomic::Ordering;
    use std::time::{Duration, Instant};

    use crate::CanvasSession;
    use crate::studio::SourceKind;

    /// The longest a call of the studio's may take with the canvas held.
    const CALL_MOST: Duration = Duration::from_millis(60);

    /// What the studio's controls do on the app's own thread with the canvas held by another for
    /// `held` (`waits`: waiting for it, as they did): the longest call and which it was, the values
    /// read back checked along the way, and the brush's own values once the canvas is free.
    fn with_the_canvas_held(held: Duration, waits: bool) -> (Duration, &'static str, Vec<f32>) {
        let s = CanvasSession::new(256, 256);
        s.shared.studio_waits.store(waits, Ordering::Relaxed);
        let opened = s.studio_begin();
        let keys = || vec!["flow".to_owned(), "spacing".to_owned(), "pressure_bleed_preserve".to_owned()];
        let before = s.studio_settings(keys());
        let taken = Arc::new(std::sync::Barrier::new(2));
        let holder = {
            let (s, taken) = (Arc::clone(&s), Arc::clone(&taken));
            std::thread::spawn(move || {
                let guard = s.shared.lock();
                taken.wait();
                std::thread::sleep(held);
                drop(guard);
            })
        };
        taken.wait();
        let (mut longest, mut at) = (Duration::ZERO, "");
        let mut timed = |name: &'static str, f: &mut dyn FnMut()| {
            let t = Instant::now();
            f();
            if t.elapsed() > longest {
                (longest, at) = (t.elapsed(), name);
            }
        };
        let flow = || s.studio_settings(vec!["flow".into()])[0];
        for k in 1..=5 {
            let value = 0.1 * k as f32;
            timed("set_studio_setting", &mut || s.set_studio_setting("flow".into(), value));
            timed("studio_settings", &mut || assert!((flow() - value).abs() < 1e-3, "{}", flow()));
        }
        let wanted = if before[2] >= 0.5 { 0.0 } else { 1.0 };
        timed("set pressure protection", &mut || s.set_studio_setting("pressure_bleed_preserve".into(), wanted));
        timed("read pressure protection", &mut || assert_eq!(s.studio_settings(keys())[2], wanted));
        let curve = vec![0.0, 0.0, 0.5, 0.8, 1.0, 1.0];
        timed("set_studio_curve", &mut || s.set_studio_curve(curve.clone()));
        timed("studio_curve", &mut || assert_eq!(s.studio_curve(), curve));
        timed("set_studio_slider_curve", &mut || s.set_studio_slider_curve("max_size".into(), curve.clone()));
        timed("studio_slider_curve", &mut || drop(s.studio_slider_curve("max_size".into())));
        timed("set_studio_name", &mut || assert_eq!(s.set_studio_name("  Held fast ".into()), "Held fast"));
        timed("set_studio_name", &mut || assert_eq!(s.set_studio_name(" ".into()), opened, "a blank name"));
        timed("set_studio_name", &mut || assert_eq!(s.set_studio_name("Held".into()), "Held"));
        timed("studio_about", &mut || drop(s.studio_about()));
        timed("studio_is_dual", &mut || assert!(!s.studio_is_dual()));
        timed("studio_show_second", &mut || s.studio_show_second(true));
        timed("studio_shows_second", &mut || assert!(!s.studio_shows_second(), "a plain brush keeps its one part"));
        timed("set_studio_combine_mode", &mut || s.set_studio_combine_mode(2));
        timed("studio_combine_mode", &mut || assert_eq!(s.studio_combine_mode(), 2));
        timed("studio_source", &mut || drop(s.studio_source(SourceKind::Shape)));
        timed("studio_source_picture", &mut || drop(s.studio_source_picture(SourceKind::Grain)));
        timed("set_input_settings", &mut || s.set_input_settings(0.3, 0.0, 0.0, 0.0, true, Vec::new()));
        timed("set_speed_distance", &mut || s.set_speed_distance(0.5));
        holder.join().unwrap();
        // the brush itself, the canvas free again: each change made, in order
        {
            let mut st = s.shared.lock();
            assert_eq!(st.studio_part(false).unwrap().name, "Held");
            assert!((st.input.stabilization - 0.3).abs() < 1e-6 && (st.input.speed_distance - 0.5).abs() < 1e-6);
        }
        assert_eq!(s.studio_curve(), curve);
        let after = s.studio_settings(keys());
        assert!((after[0] - 0.5).abs() < 1e-3, "{after:?}");
        assert_eq!(after[1], before[1], "what wasn't set stays");
        assert_eq!(after[2], wanted, "held-canvas edit reached the actual brush");
        // cancelled, the brush goes back to how it opened, whatever was set while the canvas was held
        s.studio_end(false);
        assert_eq!(s.studio_begin(), opened);
        assert_eq!(s.studio_settings(keys()), before);
        s.studio_end(false);
        (longest, at, after)
    }

    /// Exact owner/readback regression for the same desktop spacing method used by the Studio.
    /// Real native headless canvas, actual shipped dual brush, normal and deferred desk edits.
    /// This is deliberately not a frame-time assertion: the existing strict latency gates remain.
    #[test]
    fn desktop_spacing_readback_preserves_the_real_studio_owner() {
        let Some(s) = crate::tests::session(64, 64) else { return };
        use menrva_engine::brush::Brush;
        const SIZE_KEYS: [&str; 3] = ["max_size", "min_size", "most_size"];
        const ALL_KEYS: [&str; 5] = ["max_size", "min_size", "most_size", "spacing", "spacing_version"];
        let values = |brush: &Brush| ALL_KEYS.map(|key| brush.setting(key).to_bits());
        let sizes = |brush: &Brush| SIZE_KEYS.map(|key| brush.setting(key).to_bits());
        // Independent oracle: the preexisting two engine writes, then the same three reads.
        let write_spacing = |brush: &mut Brush, value: f32| {
            brush.set_setting("spacing", value);
            brush.set_setting("spacing_version", 1.0);
            sizes(brush)
        };
        let part = |second| s.shared.lock().studio_part(second).unwrap();
        let assert_part = |second, expected: &Brush| {
            assert_eq!(values(&part(second)), values(expected));
        };
        let read = || {
            s.studio_settings(ALL_KEYS.map(str::to_owned).to_vec()).into_iter().map(f32::to_bits).collect::<Vec<_>>()
        };

        // No open Studio: exactly the old missing-settings fallback.
        assert_eq!(s.set_studio_spacing(0.3).map(f32::to_bits), [0; 3]);
        // Plain brush also retains its single active part and the ordinary Cancel behavior.
        s.studio_begin();
        assert!(!s.studio_is_dual());
        s.studio_show_second(true);
        assert!(!s.studio_shows_second());
        let mut plain = part(false);
        assert_eq!(s.set_studio_spacing(0.17).map(f32::to_bits), write_spacing(&mut plain, 0.17));
        assert_part(false, &plain);
        s.studio_end(false);

        // Establish actual artwork undo/redo state, unrelated to brush-library edits.
        s.add_layer();
        s.add_layer();
        s.undo();
        let history = s.steps_ahead();
        assert!(history.0 > 0 && history.1 > 0, "fixture needs both undo and redo: {history:?}");

        let id = {
            let st = s.shared.lock();
            let at = st
                .library
                .iter()
                .enumerate()
                .find_map(|(set, entry)| {
                    entry.brushes.iter().position(|brush| brush.name == "Shorewalker").map(|index| (set, index))
                })
                .expect("shipped Shorewalker");
            st.brush_id(at)
        };
        assert!(s.select_brush_by_id(id));
        s.studio_begin();
        assert!(s.studio_is_dual());
        // Distinct persisted control positions, with a legacy spacing version in both parts.
        for (second, max, min) in [(false, 0.74, 0.21), (true, 0.42, 0.11)] {
            s.studio_show_second(second);
            s.set_studio_setting("spacing".into(), 0.3);
            s.set_studio_setting("spacing_version".into(), 0.0);
            s.set_studio_setting("max_size".into(), max);
            s.set_studio_setting("min_size".into(), min);
        }
        s.studio_end(true);
        s.studio_begin();
        let (first_before, second_before) = (part(false), part(true));
        let (mut first, mut second) = (first_before.clone(), second_before.clone());
        assert_ne!(sizes(&first), sizes(&second));
        assert_eq!(first.setting("spacing_version"), 0.0);
        assert_eq!(second.setting("spacing_version"), 0.0);

        // Ordinary free-canvas edit, compared as raw f32 bits.
        assert!(!s.studio_shows_second());
        assert_eq!(s.set_studio_spacing(0.09).map(f32::to_bits), write_spacing(&mut first, 0.09));
        assert!(s.shared.desk.lock().later.is_empty(), "free-canvas path");
        assert_part(false, &first);
        assert_part(true, &second);
        assert_eq!(read(), values(&first));

        // Keep the actual canvas locked until all queued operations have been inspected.
        // No sleep/timing oracle: the lock cannot be admitted, so the real desk path must run.
        let mut held = s.shared.lock();
        assert!(s.shared.desk.lock().later.is_empty());
        let held_first = held.studio_part(false).unwrap();
        let held_second = held.studio_part(true).unwrap();
        s.studio_show_second(true);
        assert_eq!(s.set_studio_spacing(f32::NAN).map(f32::to_bits), write_spacing(&mut second, f32::NAN));
        assert_eq!(s.set_studio_spacing(0.0).map(f32::to_bits), write_spacing(&mut second, 0.0));
        s.set_studio_setting("max_size".into(), 0.5);
        second.set_setting("max_size", 0.5);
        assert_eq!(s.set_studio_spacing(0.77).map(f32::to_bits), write_spacing(&mut second, 0.77));
        assert_eq!(read(), values(&second));
        s.studio_show_second(false);
        assert_eq!(s.set_studio_spacing(1.5).map(f32::to_bits), write_spacing(&mut first, 1.5));
        assert_eq!(read(), values(&first));
        {
            let desk = s.shared.desk.lock();
            assert_eq!(desk.later.len(), 7, "one queued owner mutation for each of seven writes");
            assert!(!desk.open.as_ref().unwrap().second);
        }
        assert_eq!(values(&held.studio_part(false).unwrap()), values(&held_first));
        assert_eq!(values(&held.studio_part(true).unwrap()), values(&held_second));
        drop(held);
        s.await_canvas();
        assert!(s.shared.desk.lock().later.is_empty());
        assert_part(false, &first);
        assert_part(true, &second);
        assert_eq!(read(), values(&first));

        // Cancel restores the original owner, both parts and spacing versions, and not the
        // artwork's undo/redo stacks. Reopen and Done retain both owners' changes instead.
        s.studio_end(false);
        s.studio_begin();
        assert!(!s.studio_shows_second());
        assert_part(false, &first_before);
        assert_part(true, &second_before);
        assert_eq!(s.steps_ahead(), history);
        let (mut first, mut second) = (first_before, second_before);
        assert_eq!(s.set_studio_spacing(0.18).map(f32::to_bits), write_spacing(&mut first, 0.18));
        s.studio_show_second(true);
        assert_eq!(s.set_studio_spacing(-0.2).map(f32::to_bits), write_spacing(&mut second, -0.2));
        s.studio_end(true);
        s.studio_begin();
        assert!(!s.studio_shows_second());
        assert_part(false, &first);
        assert_part(true, &second);
        s.studio_end(false);
        assert_eq!(s.steps_ahead(), history);
        assert_eq!(s.current_brush().id, id);
        assert_eq!(s.set_studio_spacing(0.3).map(f32::to_bits), [0; 3]);
        println!("native desktop spacing: exact owner, desk replay, Cancel, Done, and artwork history");
    }

    #[test]
    fn spacing_view_receipt_distinguishes_the_desk_from_the_real_owner() {
        let s = CanvasSession::new(64, 64);
        assert!(s.set_studio_spacing_view(0.5).is_none());
        s.studio_begin();
        let (value, sizes, deferred) = s.set_studio_spacing_view(0.31).unwrap();
        assert!(!deferred);
        let confirmed =
            s.studio_settings(vec!["spacing".into(), "max_size".into(), "min_size".into(), "most_size".into()]);
        assert_eq!(value.to_bits(), confirmed[0].to_bits());
        assert_eq!(sizes.map(f32::to_bits), [confirmed[1], confirmed[2], confirmed[3]].map(f32::to_bits));
        let mut held = s.shared.lock();
        let mut oracle = held.studio_part(false).unwrap();
        let before = oracle.setting("spacing").to_bits();
        let (value, sizes, deferred) = s.set_studio_spacing_view(1.4).unwrap();
        assert!(deferred);
        oracle.set_setting("spacing", 1.4);
        oracle.set_setting("spacing_version", 1.0);
        assert_eq!(value.to_bits(), oracle.setting("spacing").to_bits());
        assert_eq!(sizes.map(f32::to_bits), ["max_size", "min_size", "most_size"].map(|k| oracle.setting(k).to_bits()));
        let (unchanged, _, deferred) = s.set_studio_spacing_view(f32::NAN).unwrap();
        assert!(deferred);
        assert_eq!(unchanged.to_bits(), value.to_bits());
        // Receipt is the current Studio view, not a claim that State has been edited already.
        assert_eq!(held.studio_part(false).unwrap().setting("spacing").to_bits(), before);
        assert_eq!(
            s.shared.desk.lock().later.len(),
            1,
            "NaN did not change spacing or its already-current legacy version"
        );
        drop(held);
        s.await_canvas();
        assert_eq!(s.shared.lock().studio_part(false).unwrap().setting("spacing").to_bits(), value.to_bits());
        s.studio_end(false);
        assert!(s.set_studio_spacing_view(0.5).is_none());
    }

    #[test]
    fn desktop_size_receipt_confirms_the_coupled_pair_and_ordered_replay() {
        let s = CanvasSession::new(64, 64);
        const KEYS: [&str; 3] = ["max_size", "min_size", "most_size"];
        let bits = |brush: &menrva_engine::brush::Brush| KEYS.map(|key| brush.setting(key).to_bits());
        assert!(s.set_studio_size_view("max_size", 0.5).is_none());
        s.studio_begin();
        s.set_studio_setting("spacing".into(), 0.35);
        s.set_studio_setting("max_size".into(), 0.8);
        s.set_studio_setting("min_size".into(), 0.6);
        let mut oracle = s.shared.lock().studio_part(false).unwrap();
        let before = bits(&oracle);
        assert!(oracle.setting("min_size") > 0.5);
        oracle.set_setting("max_size", 0.2);
        let (sizes, deferred) = s.set_studio_size_view("max_size", 0.2).unwrap();
        assert!(!deferred);
        assert_eq!(sizes.map(f32::to_bits), bits(&oracle));
        assert_eq!(sizes[0].to_bits(), sizes[1].to_bits(), "lowering maximum clamps the other control");
        assert_ne!(sizes[1].to_bits(), before[1]);
        assert_eq!(s.studio_settings(KEYS.map(str::to_owned).to_vec()), sizes);
        let mut held = s.shared.lock();
        let held_before = bits(&held.studio_part(false).unwrap());
        assert!(s.set_studio_size_view("spacing", 0.1).is_none(), "no unrelated setting admission");
        for (key, value) in [("min_size", 1.0), ("max_size", 0.0), ("max_size", 0.4), ("min_size", f32::NAN)] {
            oracle.set_setting(key, value);
            let (sizes, deferred) = s.set_studio_size_view(key, value).unwrap();
            assert!(deferred);
            assert_eq!(sizes.map(f32::to_bits), bits(&oracle));
            assert!(sizes[1] <= sizes[0]);
            assert_eq!(s.studio_settings(KEYS.map(str::to_owned).to_vec()), sizes);
        }
        assert_eq!(bits(&held.studio_part(false).unwrap()), held_before);
        assert_eq!(s.shared.desk.lock().later.len(), 2, "the already-capped minimum and NaN made no effective write");
        drop(held);
        s.await_canvas();
        assert_eq!(bits(&s.shared.lock().studio_part(false).unwrap()), bits(&oracle));
        s.studio_end(false);
        assert!(s.set_studio_size_view("min_size", 0.3).is_none());
    }

    #[test]
    fn native_studio_properties_effective_clamps_preserve_dual_brush_and_discard_only_noop_work() {
        use menrva_engine::brush::Brush;
        let s = CanvasSession::new(64, 64);
        let id = s
            .brush_library()
            .into_iter()
            .flat_map(|set| set.brushes)
            .find(|b| b.name == "Shorewalker")
            .expect("actual stock dual brush")
            .id;
        assert!(s.select_brush_by_id(id));
        s.studio_begin();
        assert!(s.studio_is_dual());
        let baseline = s.saved_brush_library();

        // Give each actually edited part known physical starting extrema, a legacy spacing
        // value with its explicit version absent, and uninitialized Properties extra keys.
        // The old no-op-looking first write must still create the real stored extra/version.
        let prepare = |st: &mut crate::State| {
            let mut bench = st.bench().unwrap();
            let part = bench.part().unwrap();
            part.set_setting("spacing", 0.35);
            part.extra.remove("spacing_version");
            part.set_setting("max_size", 0.8);
            part.set_setting("min_size", 0.6);
            part.set_setting("max_opacity", 0.6);
            part.set_setting("min_opacity", 0.2);
            for key in ["smudge_pull", "orient_to_screen", "plugin:org.example.control"] {
                part.extra.remove(key);
            }
            bench.whole.thumbnail = Some(Arc::<[u8]>::from(vec![1, 2, 3]));
            bench.whole.secondary.as_mut().unwrap().thumbnail = Some(Arc::<[u8]>::from(vec![7, 8, 9]));
        };
        // Independent oracle: apply the old engine setter/spacing-version write to a complete
        // cloned test brush, compare the actual entire brush before invalidating thumbnails.
        // Production deliberately does *not* clone/compare a complete brush per input.
        let oracle_write = |b: &mut Brush, second: bool, key: &str, value: f32| {
            let before = b.clone();
            {
                let part = if second { b.secondary.as_deref_mut().unwrap() } else { &mut *b };
                part.set_setting(key, value);
                if key == "spacing" {
                    part.set_setting("spacing_version", 1.0);
                }
            }
            let changed = before != *b;
            if changed {
                b.thumbnail = None;
                if second {
                    b.secondary.as_deref_mut().unwrap().thumbnail = None;
                }
            }
            changed
        };
        let requests = [
            ("spacing", 0.35),
            ("spacing", 0.35),
            ("spacing", f32::NAN),
            ("max_size", 0.0),
            ("max_size", -0.4),
            ("max_size", 0.0000001),
            ("min_size", 1.0),
            ("min_size", 0.8),
            ("min_size", 0.0),
            ("min_size", 1.0),
            ("min_size", 0.9),
            ("max_size", 0.4),
            ("max_size", f32::NAN),
            ("max_opacity", 1.0),
            ("max_opacity", 1.3),
            ("max_opacity", 0.4),
            ("min_opacity", 0.0),
            ("min_opacity", -0.2),
            ("min_opacity", 0.25),
            ("smudge_pull", 0.0),
            ("smudge_pull", 0.0),
            ("smudge_pull", 1.0),
            ("smudge_pull", 1.7),
            ("smudge_pull", 0.3),
            ("orient_to_screen", 0.0),
            ("orient_to_screen", 0.0),
            ("orient_to_screen", 1.0),
            ("orient_to_screen", 1.0),
            ("plugin:org.example.control", 0.0),
            ("plugin:org.example.control", 0.4),
            ("plugin:org.example.control", 0.6),
            ("plugin:org.example.control", 1.0),
            ("spacing", 0.0),
            ("spacing", -1.0),
            ("spacing", 0.3),
        ];
        let send = |key: &str, value: f32| -> (bool, Option<bool>, Option<[f32; 3]>) {
            if key == "spacing" {
                let (_, sizes, deferred, changed) = s.set_studio_spacing_view_changed(value).unwrap();
                (changed, Some(deferred), Some(sizes))
            } else if matches!(key, "max_size" | "min_size") {
                let (sizes, deferred, changed) = s.set_studio_size_view_changed(key, value).unwrap();
                (changed, Some(deferred), Some(sizes))
            } else {
                (s.set_studio_setting_changed(key.into(), value), None, None)
            }
        };
        let check_sizes = |receipt: Option<[f32; 3]>, part: &Brush| {
            if let Some(sizes) = receipt {
                assert_eq!(
                    sizes.map(f32::to_bits),
                    ["max_size", "min_size", "most_size"].map(|k| part.setting(k).to_bits())
                );
            }
        };

        let mut first = {
            let mut st = s.shared.lock();
            prepare(&mut st);
            let whole = st.bench().unwrap().whole.clone();
            s.shared.desk_seen(&mut st);
            whole
        };
        let copies = s.shared.desk.lock().actual_copies;
        let mut real = 0;
        let mut skipped = 0;
        for (key, value) in requests {
            let expected = oracle_write(&mut first, false, key, value);
            let (changed, deferred, receipt) = send(key, value);
            assert_eq!(changed, expected, "free {key}={value}");
            assert!(deferred.is_none_or(|v| !v));
            check_sizes(receipt, &first);
            if expected {
                real += 1;
            } else {
                skipped += 1;
            }
            assert_eq!(
                s.shared.desk.lock().actual_copies,
                copies + real,
                "one full desk copy only per effective write"
            );
            assert!(s.shared.desk.lock().later.is_empty());
            assert_eq!(&*s.shared.lock().bench().unwrap().whole, &first, "preserve every physical and extra field");
        }
        assert!(real > 0 && skipped > 0);
        assert_eq!(
            first.secondary.as_ref().unwrap().thumbnail.as_deref(),
            Some([7u8, 8, 9].as_slice()),
            "first-part changes never invalidate the other part's own thumbnail"
        );

        // The second actual dual part through the held-canvas desk route: same oracle, exact
        // queue count and complete stored brush; do_later must still replay every genuine edit
        // in order, with no extra clone and no loss of the real first endpoint or reversal.
        s.studio_show_second(true);
        let mut held = s.shared.lock();
        prepare(&mut held);
        let untouched = held.bench().unwrap().whole.clone();
        let mut second = untouched.clone();
        s.shared.desk_seen(&mut held);
        let copies = s.shared.desk.lock().actual_copies;
        let mut pending = 0;
        let mut omitted = 0;
        for (key, value) in requests {
            let expected = oracle_write(&mut second, true, key, value);
            let (changed, deferred, receipt) = send(key, value);
            assert_eq!(changed, expected, "held {key}={value}");
            assert!(deferred.is_none_or(|v| v));
            check_sizes(receipt, second.secondary.as_deref().unwrap());
            if expected {
                pending += 1;
            } else {
                omitted += 1;
            }
            let desk = s.shared.desk.lock();
            assert_eq!(desk.later.len(), pending, "one boxed deferred mutation only per effective write");
            assert_eq!(desk.actual_copies, copies);
            assert_eq!(&desk.open.as_ref().unwrap().whole, &second);
        }
        assert!(pending > 0 && omitted > 0);
        assert_eq!(&*held.bench().unwrap().whole, &untouched, "provisional receipt never implies early State mutation");
        drop(held);
        s.await_canvas();
        assert_eq!(&*s.shared.lock().bench().unwrap().whole, &second);
        assert!(s.shared.desk.lock().later.is_empty());
        assert_eq!(s.shared.desk.lock().actual_copies, copies);
        s.studio_end(false);
        assert_eq!(s.saved_brush_library(), baseline, "Cancel is the historical exact library restore");
        assert!(!s.set_studio_setting_changed("smudge_pull".into(), 0.3), "no active owner");
        println!("NATIVE STUDIO PROPERTIES EXACT ENDPOINT NOOP DESK COPY QUEUE AND DUAL SMUDGE EXECUTED");
    }

    #[test]
    fn native_linked_taper_preserves_every_endpoint_with_one_real_desk_admission() {
        let s = CanvasSession::new(64, 64);
        let id = s
            .brush_library()
            .into_iter()
            .flat_map(|set| set.brushes)
            .find(|b| b.name == "Shorewalker")
            .expect("actual stock dual brush")
            .id;
        assert!(s.select_brush_by_id(id));
        // Actual varying interior values, both grabbed ends, both taper kinds and reversals.
        // The old path is run against the same brush, not a simulated counter.
        let steps = [
            ("pen_taper_start", "pen_taper_end", 0.18),
            ("pen_taper_start", "pen_taper_end", 0.34),
            ("pen_taper_start", "pen_taper_end", 0.61),
            ("pen_taper_start", "pen_taper_end", 0.43),
            ("pen_taper_end", "pen_taper_start", 0.73),
            ("pen_taper_end", "pen_taper_start", 0.29),
            ("touch_taper_end", "touch_taper_start", 0.35),
            ("touch_taper_end", "touch_taper_start", 0.76),
            ("touch_taper_start", "touch_taper_end", 0.54),
            ("touch_taper_start", "touch_taper_end", 0.21),
        ];
        s.studio_begin();
        assert!(s.studio_is_dual());
        for second in [false, true] {
            s.studio_show_second(second);
            for (key, value) in [
                ("pen_taper_start", 0.11),
                ("pen_taper_end", 0.22),
                ("touch_taper_start", 0.13),
                ("touch_taper_end", 0.24),
            ] {
                s.set_studio_setting(key.into(), value);
            }
        }
        s.studio_end(true);
        s.studio_begin();
        let baseline = s.saved_brush_library();
        let copy_count = || s.shared.desk.lock().actual_copies;
        let pair = |key: &str, other: &str| s.studio_settings(vec![key.into(), other.into()]);
        let run_free = |old: bool| {
            let copies = copy_count();
            for (i, (key, other, value)) in steps.into_iter().enumerate() {
                let prior = pair(key, other);
                assert!(prior.into_iter().any(|v| v != value), "fixture uses real changes");
                if old {
                    assert!(s.set_studio_setting_changed(key.into(), value));
                    assert!(s.set_studio_setting_changed(other.into(), value));
                } else {
                    assert!(s.set_studio_linked_taper_changed(key, value));
                }
                assert_eq!(pair(key, other), [value, value].to_vec());
                assert_eq!(copy_count() - copies, (i as u64 + 1) * if old { 2 } else { 1 });
                assert!(s.shared.desk.lock().later.is_empty());
            }
            let mut st = s.shared.lock();
            st.bench().unwrap().whole.clone()
        };
        let current = run_free(false);
        let copies = copy_count();
        assert!(!s.set_studio_linked_taper_changed("max_size", 0.7));
        assert!(!s.set_studio_linked_taper_changed("pen_taper_start", f32::NAN));
        assert_eq!(copy_count(), copies);
        assert_eq!(&*s.shared.lock().bench().unwrap().whole, &current);
        s.studio_end(false);
        assert_eq!(s.saved_brush_library(), baseline);
        s.studio_begin();
        let previous = run_free(true);
        assert_eq!(current, previous, "entire actual dual brush, not only the dragged values");
        s.studio_end(false);
        assert_eq!(s.saved_brush_library(), baseline);

        let run_held = |old: bool| {
            s.studio_begin();
            s.studio_show_second(true);
            let mut held = s.shared.lock();
            let untouched = held.bench().unwrap().whole.clone();
            let copies = copy_count();
            let mut states = Vec::new();
            for (i, (key, other, value)) in steps.into_iter().enumerate() {
                if old {
                    assert!(s.set_studio_setting_changed(key.into(), value));
                    assert!(s.set_studio_setting_changed(other.into(), value));
                } else {
                    assert!(s.set_studio_linked_taper_changed(key, value));
                }
                // An unrelated real mutation between successive pairs must keep its place.
                assert!(s.set_studio_setting_changed("pressure_flow".into(), value));
                assert_eq!(pair(key, other), [value, value].to_vec());
                let desk = s.shared.desk.lock();
                assert_eq!(desk.later.len(), (i + 1) * if old { 3 } else { 2 });
                assert_eq!(desk.actual_copies, copies);
                states.push(desk.open.as_ref().unwrap().whole.clone());
            }
            assert_eq!(&*held.bench().unwrap().whole, &untouched, "provisional edits haven't mutated live State early");
            drop(held);
            s.await_canvas();
            let actual = s.shared.lock().bench().unwrap().whole.clone();
            assert_eq!(&actual, states.last().unwrap());
            assert!(s.shared.desk.lock().later.is_empty());
            s.studio_end(false);
            assert_eq!(s.saved_brush_library(), baseline);
            (states, actual)
        };
        let (new_steps, new_final) = run_held(false);
        let (old_steps, old_final) = run_held(true);
        assert_eq!(new_steps, old_steps, "exact full dual brush after each real input sample");
        assert_eq!(new_final, old_final, "ordered replay retained every real edit and the other part");
        assert!(!s.set_studio_linked_taper_changed("touch_taper_end", 0.4), "no open owner");
        println!("NATIVE LINKED TAPER SAME BRUSH ONE DESK COPY ONE HELD ADMISSION PER GESTURE EXECUTED");
    }

    /// The studio's controls never wait for the canvas: with another thread holding it for two
    /// seconds (a tablet's autosave held it more than ten, and the app was ended as not responding),
    /// every call returns within [`CALL_MOST`] and reads what was last set, and the brush has every
    /// change, in order, once the canvas is free, as after calls that waited (as they did: two
    /// seconds for the first).
    #[test]
    fn the_studio_s_controls_never_wait_for_a_held_canvas() {
        let held = Duration::from_secs(2);
        let (waited, first, as_waited) = with_the_canvas_held(held, true);
        let (longest, at, kept) = with_the_canvas_held(held, false);
        println!("the canvas held 2 s: the studio's longest call {waited:?} ({first}) waiting, {longest:?} ({at}) now");
        assert!(waited >= Duration::from_millis(1800), "the calls that waited weren't held up: {waited:?}");
        assert!(longest <= CALL_MOST, "{at} took {longest:?}");
        assert_eq!(kept, as_waited);
    }
}
