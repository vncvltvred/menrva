//! The undo history kept with an artwork (see `project/history_file.rs`): small, each save writing
//! only what is new of it, and every step back as it was after the artwork is opened again, whatever
//! was done, however a save ended and whatever version saved it.

use std::collections::BTreeSet;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::PoisonError;

use menrva_gpu::Gpu;
use serde_json::Value;

use crate::history_size_tests::{
    AIRBRUSH, Cost, Dice, INK, LINE, PAINT, PENCIL, autosave, folder, gpu, held, laid, new_canvas, opened, pick,
    sketch_stroke, stroke, text, told,
};
use crate::project::history_file::{FOLDER, OLD_FILE, tests_only};
use crate::project::{cut_short, pixels_hash};
use crate::storage::{FullDisk, simulated};
use crate::{CanvasSession, ToolKind};

/// What an artwork shows: its size, its layers (each its name, whether it shows and a hash of its
/// pixels) and its selection.
fn look(s: &CanvasSession) -> Value {
    let mut guard = s.shared.lock();
    let st = &mut *guard;
    let (canvas, gpu) = (st.canvas.as_mut().unwrap(), st.gpu.as_ref().unwrap());
    canvas.render(gpu, &mut st.doc, None);
    let selection = canvas.selection().map(pixels_hash).map(|h| format!("{h:016x}"));
    let layers: Vec<_> = st
        .doc
        .layers()
        .iter()
        .map(|l| {
            let pixels = canvas.read_layer(gpu, l.id).map(|p| format!("{:016x}", pixels_hash(&p)));
            serde_json::json!([l.id.0, l.name, l.visible, pixels.unwrap_or_default()])
        })
        .collect();
    serde_json::json!({ "size": [st.doc.width(), st.doc.height()], "layers": layers, "selection": selection })
}

/// Current native history and runtime list after a save, without
/// relying on a displayed or localized history label for provenance.
type SelectionSaveSnapshot = ((usize, usize, u64), Vec<(u64, u64)>, Vec<Vec<u8>>, Option<Vec<u8>>, Vec<u8>);
fn session_selection_save_snapshot(s: &CanvasSession) -> SelectionSaveSnapshot {
    let mut st = s.shared.lock();
    st.flush();
    let (c, g) = (st.canvas.as_ref().unwrap(), st.gpu.as_ref().unwrap());
    (
        c.history_at(),
        st.session_only_saved_selection_steps(),
        st.saved_selections.iter().map(|m| m.mask.data.clone()).collect(),
        c.selection().map(|p| p.to_vec()),
        c.read_layer(g, st.doc.current()).unwrap(),
    )
}

#[test]
fn actual_session_saved_selection_delete_history_boundary_keeps_nearer_undo_and_redo_after_reopen() {
    use crate::SelectionJoin;
    let gpu = gpu().expect("native session selection saved-history boundary requires GPU"); // i18n: literal
    for redo in [false, true] {
        let dir = folder(if redo { "session-selection-redo" } else { "session-selection-undo" });
        let s = new_canvas(&gpu, 32, 32);
        let owner = s.shared.lock().doc.current();
        let fill = |rgb: [f32; 3]| {
            s.set_color(rgb[0], rgb[1], rgb[2]);
            assert!(s.fill_layer(owner.0));
        };
        fill([1., 0., 0.]);
        s.select_shape(false, 4., 4., 12., 12., SelectionJoin::Add);
        assert_eq!(s.save_selection(), 1);
        s.select_none();
        fill([0., 1., 0.]);
        s.delete_saved_selection(0);
        fill([0., 0., 1.]);
        if redo {
            assert!(s.undo().is_some()); // blue
            assert!(s.undo().is_some()); // exact session deletion, restore saved selection
            assert!(s.undo().is_some()); // green
            assert_eq!(s.saved_selection_count(), 1);
        } else {
            assert_eq!(s.saved_selection_count(), 0);
        }
        let before = session_selection_save_snapshot(&s);
        assert_eq!(before.1.len(), 1);
        assert!(s.save_if_idle(text(&dir)).unwrap());
        assert_eq!(session_selection_save_snapshot(&s), before);
        drop(s);
        let opened = opened(&dir, &gpu);
        assert_eq!(opened.saved_selection_count(), 0);
        let image = || session_selection_save_snapshot(&opened).4;
        if redo {
            assert_eq!(image(), [255, 0, 0, 255].repeat(32 * 32));
            assert!(opened.redo().is_some());
            assert_eq!(image(), [0, 255, 0, 255].repeat(32 * 32));
            // Only the nearer genuine green edit is persistable on this
            // side: neither its later deletion nor blue beyond it.
            assert!(opened.redo().is_none());
            assert!(opened.undo().is_some());
            assert_eq!(image(), [255, 0, 0, 255].repeat(32 * 32));
            // The other side's older genuine selection/paint history
            // was not blanket-cleared by a redo-only boundary.
            assert!(opened.info().can_undo);
        } else {
            assert_eq!(image(), [0, 0, 255, 255].repeat(32 * 32));
            assert!(opened.undo().is_some());
            assert_eq!(image(), [0, 255, 0, 255].repeat(32 * 32));
            assert!(opened.undo().is_none());
            assert!(opened.redo().is_some());
            assert_eq!(image(), [0, 0, 255, 255].repeat(32 * 32));
            assert!(opened.redo().is_none());
        }
        assert_eq!(gpu.errors(), 0);
        drop(opened);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

#[test]
fn actual_session_saved_selection_history_boundary_respects_crop_owner_and_reopen_reachability() {
    use crate::SelectionJoin;
    let gpu = gpu().expect("native cropped session selection saved-history boundary GPU"); // i18n: literal
    for active_boundary in [false, true] {
        let dir =
            folder(if active_boundary { "session-selection-active-crop" } else { "session-selection-retained-crop" });
        let s = new_canvas(&gpu, 32, 32);
        let owner = s.shared.lock().doc.current();
        let fill = |rgb: [f32; 3]| {
            s.set_color(rgb[0], rgb[1], rgb[2]);
            assert!(s.fill_layer(owner.0));
        };
        let remove_saved = || {
            s.select_shape(false, 4., 4., 12., 12., SelectionJoin::Add);
            assert_eq!(s.save_selection(), 1);
            s.select_none();
            s.delete_saved_selection(0);
            assert_eq!(s.saved_selection_count(), 0);
        };
        fill([1., 0., 0.]);
        if !active_boundary {
            remove_saved();
            fill([0., 1., 0.]);
        }
        assert!(s.crop_canvas(0., 0., 24., 24., 0., false, 0, 0));
        if active_boundary {
            remove_saved();
        }
        fill([0., 0., 1.]);
        let before = session_selection_save_snapshot(&s);
        assert_eq!(before.1.len(), 1);
        let across_before = {
            let st = s.shared.lock();
            let (c, doc) = st.crop_undo.as_ref().unwrap();
            (c.id(), c.history_at(), doc.clone())
        };
        assert!(s.save_if_idle(text(&dir)).unwrap());
        assert_eq!(session_selection_save_snapshot(&s), before);
        {
            let st = s.shared.lock();
            let (c, doc) = st.crop_undo.as_ref().unwrap();
            assert_eq!((c.id(), c.history_at(), doc.clone()), across_before);
        }
        drop(s);
        let opened = opened(&dir, &gpu);
        let image = || session_selection_save_snapshot(&opened).4;
        assert_eq!((opened.info().width, opened.info().height), (24, 24));
        assert_eq!(image(), [0, 0, 255, 255].repeat(24 * 24));
        assert!(opened.undo().is_some());
        if active_boundary {
            assert_eq!(image(), [255, 0, 0, 255].repeat(24 * 24));
            // Crop lies past the omitted current native deletion, so
            // reopening must not jump across that missing step.
            assert!(opened.undo().is_none());
            assert_eq!((opened.info().width, opened.info().height), (24, 24));
        } else {
            assert_eq!(image(), [0, 255, 0, 255].repeat(24 * 24));
            // Retained crop side independently keeps its genuine
            // nearer green edit, stopping before its own deletion.
            assert!(opened.undo().is_some());
            assert_eq!((opened.info().width, opened.info().height), (32, 32));
            assert_eq!(image(), [0, 255, 0, 255].repeat(32 * 32));
            assert!(opened.undo().is_some());
            assert_eq!(image(), [255, 0, 0, 255].repeat(32 * 32));
            assert!(opened.undo().is_none());
            assert!(opened.redo().is_some());
            assert_eq!(image(), [0, 255, 0, 255].repeat(32 * 32));
            assert!(opened.redo().is_some());
            assert_eq!((opened.info().width, opened.info().height), (24, 24));
        }
        assert!(opened.redo().is_some());
        assert_eq!(image(), [0, 0, 255, 255].repeat(24 * 24));
        assert_eq!(opened.saved_selection_count(), 0);
        assert!(opened.redo().is_none());
        assert_eq!(gpu.errors(), 0);
        drop(opened);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

/// The artwork as it is, then after each step undone, and then after each redone.
fn trail(s: &CanvasSession) -> Vec<Value> {
    let mut out = vec![look(s)];
    while let Some(name) = s.undo() {
        out.push(serde_json::json!(["undone", name, look(s)]));
    }
    while let Some(name) = s.redo() {
        out.push(serde_json::json!(["redone", name, look(s)]));
    }
    out
}

/// How many steps a [`trail`] undoes.
fn undone(trail: &[Value]) -> usize {
    trail.iter().filter(|t| t[0] == "undone").count()
}

/// What a [`look`] shows of the art: the selection is the history's, and goes with it.
fn art(look: &Value) -> Value {
    let mut look = look.clone();
    look["selection"] = Value::Null;
    look
}

fn same_trail(got: &[Value], want: &[Value], what: &str) {
    for (n, (got, want)) in got.iter().zip(want).enumerate() {
        assert_eq!(got, want, "{what}: look {n}");
    }
    assert_eq!(got.len(), want.len(), "{what}: how many steps");
}

/// The folder `from` copied, every file of it, to a folder of its own.
fn copied(from: &Path, name: &str) -> PathBuf {
    fn walk(from: &Path, to: &Path) {
        std::fs::create_dir_all(to).unwrap();
        for entry in std::fs::read_dir(from).unwrap().flatten() {
            let to = to.join(entry.file_name());
            if entry.path().is_dir() {
                walk(&entry.path(), &to);
            } else {
                std::fs::copy(entry.path(), to).unwrap();
            }
        }
    }
    let to = folder(name);
    walk(from, &to);
    to
}

/// The files in an artwork's history folder, those of `kind` (an extension) if there is one.
fn history_files(dir: &Path, kind: &str) -> BTreeSet<PathBuf> {
    let files = std::fs::read_dir(dir.join(FOLDER)).into_iter().flatten().flatten().map(|e| e.path());
    files.filter(|p| kind.is_empty() || p.extension().is_some_and(|e| e == kind)).collect()
}

/// Only what the artwork and its kept version name is in the history's folder.
fn tidy(dir: &Path, what: &str) {
    let named: BTreeSet<PathBuf> = tests_only::named(dir).into_iter().collect();
    assert_eq!(history_files(dir, ""), named, "{what}: the files in the history's folder");
    assert!(!dir.join(OLD_FILE).exists(), "{what}");
}

fn current(s: &CanvasSession) -> u64 {
    s.shared.lock().doc.current().0
}

/// One of the things people do to a canvas, by the dice.
fn something(s: &CanvasSession, dice: &mut Dice) {
    let size = {
        let st = s.shared.lock();
        [st.window_size.0 as f32, st.window_size.1 as f32]
    };
    let place = |dice: &mut Dice| [size[0] * dice.within(0.1, 0.9), size[1] * dice.within(0.1, 0.9)];
    let draw = |dice: &mut Dice| {
        let (from, length, angle) = (place(dice), dice.within(20.0, 170.0), dice.within(0.0, 6.2));
        let (bend, press) = (dice.within(-2.0, 2.0), dice.within(0.4, 1.0));
        stroke(s, from, length, angle, bend, press);
    };
    s.set_color(dice.roll(), dice.roll(), dice.roll());
    let layers = s.layers().len();
    match dice.within(0.0, 32.0) as u32 {
        0..=3 => {
            pick(s, PENCIL, 7.0);
            draw(dice);
        }
        4..=6 => {
            pick(s, INK, 5.0);
            draw(dice);
        }
        7..=9 => {
            pick(s, AIRBRUSH, 90.0);
            draw(dice);
        }
        10 | 11 => {
            pick(s, PAINT, 30.0);
            draw(dice);
        }
        12 | 13 => {
            s.set_tool(if dice.roll() < 0.5 { ToolKind::Erase } else { ToolKind::Smudge });
            s.set_brush_size(0.2);
            draw(dice);
            s.set_tool(ToolKind::Paint);
        }
        14 | 15 if layers < 5 => {
            s.add_layer();
        }
        16 if layers < 5 => {
            s.duplicate_layer(current(s));
        }
        17 if layers > 1 => {
            s.delete_layer(current(s));
        }
        18 if layers > 1 => {
            s.merge_down(current(s));
        }
        19 => s.flip_canvas(dice.roll() < 0.5),
        20 => {
            s.fill_layer(current(s));
        }
        21 => s.clear_layer(),
        22 => {
            s.invert_layer(current(s));
        }
        23 if s.adjust_begin() => {
            s.adjust_swipe(crate::adjust::SwipeAdjustment::GaussianBlur, dice.within(0.05, 0.3));
            s.adjust_end(true);
        }
        24 if s.transform_begin().is_some() => {
            let [x, y] = place(dice);
            s.transform_grab(crate::transform::TransformHandle::Move, x, y);
            s.transform_drag(x + dice.within(-40.0, 40.0), y + dice.within(-40.0, 40.0));
            s.transform_release();
            s.transform_end(true);
        }
        25 => {
            let ([x0, y0], [x1, y1]) = (place(dice), place(dice));
            s.select_shape(dice.roll() < 0.5, x0, y0, x1, y1, crate::selection::SelectionJoin::Add);
        }
        26 => s.select_none(),
        27 => {
            let (id, shown) = s.layers().first().map(|l| (l.id, l.visible)).unwrap();
            s.set_layer_visible(id, !shown);
        }
        28 | 29 => {
            for _ in 0..dice.within(1.0, 7.0) as u32 {
                s.undo();
            }
        }
        30 => {
            s.redo();
        }
        31 if dice.roll() < 0.4 => {
            let (w, h) = {
                let st = s.shared.lock();
                (st.doc.width() as f32, st.doc.height() as f32)
            };
            assert!(s.crop_canvas(5.0, 8.0, w - 16.0, h - 14.0, 0.0, false, 0, 0));
        }
        _ => {}
    }
    laid(s);
}

/// A canvas with its layers' textures held to a tablet's budget, its history's older steps kept
/// packed off the GPU.
fn like_a_tablet(s: &CanvasSession) {
    let mut guard = s.shared.lock();
    let st = &mut *guard;
    let per = u64::from(st.doc.width()) * u64::from(st.doc.height()) * 4;
    let (canvas, gpu) = (st.canvas.as_mut().unwrap(), st.gpu.as_ref().unwrap());
    canvas.set_resident_budget(per * 2);
    canvas.keep_recent_history(Some(0));
    canvas.pack_history_now(gpu);
    canvas.render(gpu, &mut st.doc, None);
}

/// Whatever is done to a canvas (strokes of every kind, layers made, merged and taken away, flips,
/// fills, adjustments, transforms, selections, crops, steps undone and redone), saved now and then
/// meanwhile: opened again, each step undone and redone shows what it did before it was saved, on a
/// computer's budget and a tablet's, going on from the artwork as it was or as it was opened.
#[test]
fn every_step_comes_back_as_it_was_whatever_was_done() {
    let Some(gpu) = gpu() else { return };
    let mut all_steps = 0;
    for seed in [5, 24, 71, 104] {
        let tablet = seed % 2 == 0;
        let dir = folder(&format!("whatever-{seed}"));
        let mut s = new_canvas(&gpu, 300, 220);
        let mut dice = Dice(seed);
        let (mut steps, mut opens) = (0, 0);
        for n in 0..75 {
            something(&s, &mut dice);
            if tablet {
                like_a_tablet(&s);
            }
            if n % 3 == 2 {
                assert!(s.save_if_idle(text(&dir)).unwrap());
                tidy(&dir, &format!("seed {seed}, after {n}"));
            }
            if n % 15 == 14 {
                let o = opened(&dir, &gpu);
                if tablet {
                    like_a_tablet(&o);
                }
                let (got, want) = (trail(&o), trail(&s));
                same_trail(&got, &want, &format!("seed {seed}, after {n}"));
                steps = undone(&got);
                opens += 1;
                // (all of it undone and redone since: saved so, and gone on from either)
                assert!(s.save_if_idle(text(&dir)).unwrap());
                if opens % 2 == 1 {
                    drop(o);
                    s = opened(&dir, &gpu);
                }
            }
        }
        let (all, history) = held(&dir);
        println!("seed {seed}: {steps} steps back in the end, {history} bytes of history in {all}");
        all_steps += steps;
        assert_eq!(gpu.errors(), 0, "GPU validation errors");
        drop(s);
        std::fs::remove_dir_all(&dir).unwrap();
    }
    assert!(all_steps >= 100, "{all_steps} steps");
}

/// A sketch on a large tablet's canvas, saved as it goes on as the autosave does: its history takes
/// little, and a save after one stroke writes next to nothing of it (all of it was written again by
/// each, and a sketch took 24.81 MB: Discord, 12-19), with one piece of it at most read while the
/// canvas is held. Each bound is broken with what keeps it turned off.
#[test]
fn a_sketch_s_history_takes_little_and_a_save_writes_only_what_is_new() {
    /// The history of 100 steps, and what of it a save after a stroke writes: bytes.
    const HISTORY_MOST: u64 = 256 << 10;
    const SAVE_MOST: u64 = 32 << 10;
    const HELD_MOST: std::time::Duration = std::time::Duration::from_millis(50);
    let Some(gpu) = gpu() else { return };
    let dir = folder("small");
    let s = new_canvas(&gpu, 2732, 2048);
    let mut dice = Dice(7);
    // (a sketch of some strokes already: what a step's rectangle holds is mostly others' lines)
    for k in 0..280 {
        sketch_stroke(&s, k, &mut dice);
        if k % 20 == 19 {
            autosave(&s, &dir);
        }
    }
    told("a sketch of 280 strokes", &dir);
    let history = held(&dir).1;
    let mut one = Cost::default();
    let mut read = 0;
    for k in 280..288 {
        sketch_stroke(&s, k, &mut dice);
        one.add(autosave(&s, &dir));
        read = read.max(crate::project::tests_took::history_started());
    }
    one.told("a stroke more");
    assert!(history <= HISTORY_MOST, "the history takes {history} bytes");
    assert!(one.history <= u64::from(one.saves) * SAVE_MOST, "{} bytes in {} saves", one.history, one.saves);
    assert!(read <= 1, "{read} pieces of the history read while the canvas was held");
    assert!(one.history_held_most <= HELD_MOST, "the canvas held {:?} for the history", one.history_held_most);

    // each save writing all of it, and each step whole: past the bounds
    for (off, most) in [(tests_only::Off::OnlyNew, SAVE_MOST), (tests_only::Off::OnlyWhatDiffers, HISTORY_MOST)] {
        tests_only::OFF.set(Some(off));
        let whole = folder("small-without");
        sketch_stroke(&s, 288, &mut dice);
        autosave(&s, &whole);
        sketch_stroke(&s, 289, &mut dice);
        let save = autosave(&s, &whole).history;
        let history = held(&whole).1;
        tests_only::OFF.set(None);
        println!("without {off:?}: {history} bytes of history, {save} written by a save after one stroke");
        let without = if off == tests_only::Off::OnlyNew { save } else { history };
        assert!(without > most, "{off:?} makes no difference: {without} bytes");
        std::fs::remove_dir_all(&whole).unwrap();
    }

    // and it all comes back
    assert!(s.save_if_idle(text(&dir)).unwrap());
    let o = opened(&dir, &gpu);
    let (got, want) = (trail(&o), trail(&s));
    same_trail(&got, &want, "the sketch");
    assert_eq!(undone(&got), 100);
    drop((s, o));
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A small artwork with a few steps of several kinds (11 to undo, the last a layer deleted, and one to
/// redo), saved into `dir`.
fn small_artwork(gpu: &Gpu, dir: &Path) {
    let s = new_canvas(gpu, 260, 180);
    let mut dice = Dice(9);
    pick(&s, INK, 8.0);
    let mut draw = || {
        s.set_color(dice.roll(), dice.roll(), dice.roll());
        stroke(&s, [dice.within(20.0, 200.0), dice.within(20.0, 150.0)], 120.0, dice.within(0.0, 6.0), 1.0, 1.0);
    };
    let first = current(&s);
    (0..5).for_each(|_| draw());
    s.add_layer();
    (0..4).for_each(|_| draw());
    assert!(s.delete_layer(first));
    draw();
    assert!(s.undo().is_some());
    laid(&s);
    assert!(s.save_if_idle(text(dir)).unwrap());
}

/// What is done to it once it is opened again, before it is saved: 12 steps to undo then.
fn go_on(s: &CanvasSession) {
    pick(s, LINE, 9.0);
    s.set_color(0.9, 0.2, 0.1);
    assert!(s.undo().is_some());
    stroke(s, [60.0, 60.0], 130.0, 0.4, 0.8, 1.0);
    stroke(s, [160.0, 120.0], 90.0, 2.4, -0.8, 1.0);
}

/// A save ended (the app stopped) after each of its steps in turn, the file it was at cut short too:
/// the artwork opens as it was before or as it was saved, with the history that goes with it or
/// none, never another; and the next save leaves only its own files there.
#[test]
fn a_save_cut_short_anywhere_leaves_the_old_history_or_the_new() {
    let Some(gpu) = gpu() else { return };
    let base = folder("cut-base");
    small_artwork(&gpu, &base);
    let old = trail(&opened(&base, &gpu));
    let whole = copied(&base, "cut-whole");
    let s = opened(&whole, &gpu);
    go_on(&s);
    s.save(text(&whole)).unwrap();
    drop(s);
    let new = trail(&opened(&whole, &gpu));
    assert_eq!((undone(&old), undone(&new)), (11, 12));
    let (mut as_old, mut as_new, mut without) = (0, 0, 0);
    for step in 0.. {
        let dir = copied(&base, "cut");
        let before = history_files(&dir, "");
        let s = opened(&dir, &gpu);
        go_on(&s);
        cut_short::after(Some(step));
        let ended = catch_unwind(AssertUnwindSafe(|| s.save(text(&dir)))).is_err();
        cut_short::after(None);
        drop(s);
        if !ended {
            same_trail(&trail(&opened(&dir, &gpu)), &new, "not ended");
            println!("{step} steps: {as_old} left it as it was, {as_new} as saved, {without} without its history");
            break;
        }
        // the file it was writing as it ended, cut short
        let named = tests_only::named(&dir);
        let written = |p: &PathBuf| std::fs::metadata(p).and_then(|m| m.modified()).unwrap();
        let after = history_files(&dir, "");
        if let Some(last) = after.difference(&before).filter(|p| !named.contains(p)).max_by_key(|p| written(p)) {
            let bytes = std::fs::read(last).unwrap();
            std::fs::write(last, &bytes[..bytes.len() / 2]).unwrap();
        }
        let o = opened(&dir, &gpu);
        let got = trail(&o);
        if got == old {
            as_old += 1;
        } else if got == new {
            as_new += 1;
        } else {
            // (ended while its layers' files were put in place: the history goes with neither)
            assert_eq!(got.len(), 1, "ended after step {step}: steps of neither save");
            without += 1;
        }
        stroke(&o, [100.0, 90.0], 60.0, 1.0, 0.0, 1.0);
        o.save(text(&dir)).unwrap();
        tidy(&dir, &format!("ended after step {step}, saved again"));
    }
    assert!(as_old >= 5 && without <= 8, "{as_old} as it was, {without} without");
    for dir in [base, whole, folder("cut")] {
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// Every new immutable history piece and the index is flushed on the native
/// save route before the document naming that index is flushed and published.
#[test]
fn new_history_index_and_pieces_are_flushed_before_artwork_publication() {
    let Some(gpu) = gpu() else { return };
    let dir = folder("history-flush-order");
    small_artwork(&gpu, &dir);
    let before = history_files(&dir, "");
    let s = opened(&dir, &gpu);
    go_on(&s);
    laid(&s);
    crate::storage::FLUSHED.take();
    s.save(text(&dir)).unwrap();
    let flushed = crate::storage::FLUSHED.take();
    let doc_at = flushed
        .iter()
        .position(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("artwork.json.")))
        .unwrap();
    let after = history_files(&dir, "");
    let new = after.difference(&before).collect::<Vec<_>>();
    assert!(new.iter().any(|p| p.extension().is_some_and(|e| e == "index")), "{new:?}");
    assert!(new.iter().any(|p| p.extension().is_some_and(|e| e == "step")), "{new:?}");
    for path in new {
        assert!(flushed[..doc_at].contains(path), "{path:?} not synced before document: {flushed:?}");
    }
    same_trail(&trail(&opened(&dir, &gpu)), &trail(&s), "flushed history reopened");
    tidy(&dir, "flushed history exact inventory");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The storage full at any byte of a save: a save that works has the art as painted, with its history
/// or (there being no room for that) none; one that fails leaves the last save and its history. And
/// on a device nearly full, as the system tells, no history is written at all until there is room.
#[test]
fn a_full_storage_keeps_the_history_from_being_saved_never_the_art() {
    let _one = simulated::ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
    simulated::fresh();
    let Some(gpu) = gpu() else { return };
    let base = folder("full-base");
    small_artwork(&gpu, &base);
    let old = trail(&opened(&base, &gpu));
    let save_with = |room: u64| {
        let dir = copied(&base, "full");
        let s = opened(&dir, &gpu);
        go_on(&s);
        let disk = FullDisk::at(&dir, room);
        let saved = s.save(text(&dir)).is_ok();
        let painted = look(&s);
        let taken = disk.taken();
        drop((disk, s));
        simulated::fresh();
        (dir, saved, painted, taken)
    };
    let (dir, saved, painted, all) = save_with(u64::MAX);
    assert!(saved);
    let new = trail(&opened(&dir, &gpu));
    assert_eq!(new[0], painted);
    let (mut failed, mut without, mut with) = (0, 0, 0);
    // room for more and more of the art, then for less and less of the history, and (a save's names
    // pack to a few bytes more or less) a little more than that save took
    let rooms = (0..20).map(|n| all * n / 20).chain((0..=32).map(|k| all.saturating_sub(k * 64))).chain([all + 1024]);
    for room in rooms {
        let (dir, saved, painted, _) = save_with(room);
        let got = trail(&opened(&dir, &gpu));
        if !saved {
            same_trail(&got, &old, &format!("{room} bytes of room, not saved"));
            failed += 1;
        } else if got.len() == 1 {
            assert_eq!(got[0], art(&painted), "{room} bytes of room, saved without its history");
            // (but the version kept as it was opened has its own there)
            tidy(&dir, "saved without its history");
            without += 1;
        } else {
            same_trail(&got, &new, &format!("{room} bytes of room, saved"));
            with += 1;
        }
    }
    println!("a save of {all} bytes with less room: {failed} not saved, {without} without its history, {with} with it");
    assert!(failed >= 1 && without >= 1 && with >= 1);

    // nearly full, told by the system
    let dir = folder("full");
    small_artwork(&gpu, &dir);
    let disk = FullDisk::at(&dir, 100 << 20);
    disk.say(true);
    let s = opened(&dir, &gpu);
    go_on(&s);
    s.save(text(&dir)).unwrap();
    assert!(tests_only::undo_files(&dir).is_empty() && disk.refused() == 0);
    assert_eq!(trail(&opened(&dir, &gpu)).len(), 1);
    disk.make_room(1 << 30);
    stroke(&s, [100.0, 90.0], 60.0, 1.0, 0.0, 1.0);
    s.save(text(&dir)).unwrap();
    let (got, want) = (trail(&opened(&dir, &gpu)), trail(&s));
    same_trail(&got, &want, "room again");
    drop((disk, s));

    // no room for the art: a history worth it goes, and the save is tried once more
    let dir = copied(&base, "full");
    std::fs::write(dir.join(FOLDER).join("old.step"), vec![0; 2 << 20]).unwrap();
    let s = opened(&dir, &gpu);
    go_on(&s);
    let disk = FullDisk::at(&dir, 0);
    assert!(s.save(text(&dir)).is_err());
    assert!(disk.refused() >= 2, "tried again");
    assert!(!dir.join(FOLDER).exists());
    assert_eq!(trail(&opened(&dir, &gpu)), [art(&old[0])], "the last save's art, with no history");
    drop((disk, s));
    simulated::fresh();
    for dir in [base, dir] {
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// Files of the history gone or damaged: the steps nearer than the first of them come back as they
/// were, nothing beyond; with its index gone there is none, and the art opens.
#[test]
fn a_damaged_step_takes_only_those_beyond_it() {
    let Some(gpu) = gpu() else { return };
    let base = folder("damaged-base");
    small_artwork(&gpu, &base);
    let want = trail(&opened(&base, &gpu));
    let count = tests_only::undo_files(&base).len();
    assert_eq!(count, undone(&want));
    for (n, damage) in [(0, "gone"), (3, "zeroed"), (count - 1, "cut"), (count / 2, "a bit")] {
        let dir = copied(&base, "damaged");
        let file = tests_only::undo_files(&dir)[n].clone();
        let mut bytes = std::fs::read(&file).unwrap();
        match damage {
            "gone" => std::fs::remove_file(&file).unwrap(),
            "zeroed" => std::fs::write(&file, vec![0; bytes.len()]).unwrap(),
            "cut" => std::fs::write(&file, &bytes[..bytes.len() - 9]).unwrap(),
            _ => {
                let at = bytes.len() / 2;
                bytes[at] ^= 1;
                std::fs::write(&file, &bytes).unwrap();
            }
        }
        let got = trail(&opened(&dir, &gpu));
        let left = undone(&got);
        assert_eq!(left, count - 1 - n, "step {n} {damage}");
        assert_eq!(got[..=left], want[..=left], "step {n} {damage}");
    }
    // the index, and the deleted layer's pixels, which every step up to its deleting needs
    for kind in ["index", "layer"] {
        let dir = copied(&base, "damaged");
        let files = history_files(&dir, kind);
        assert_eq!(files.len(), 1, "{kind}");
        files.iter().for_each(|p| std::fs::remove_file(p).unwrap());
        let got = trail(&opened(&dir, &gpu));
        assert_eq!((&got[0], undone(&got)), (&want[0], 0), "{kind}");
    }
    for dir in [base, folder("damaged")] {
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// An artwork saved by version 0.0.9 (`testdata/history-0.0.9`, its history whole in one file) opens
/// with every step it had, and is saved the new way: the old file gone, the steps the same, in less.
/// That version opening what this one saved finds no history it knows of, and what it leaves behind
/// goes with the next save here.
#[test]
fn an_earlier_version_s_history_opens_and_is_kept_the_new_way_from_then_on() {
    let Some(gpu) = gpu() else { return };
    let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata").join("history-0.0.9");
    let want: Vec<Value> = serde_json::from_slice(&std::fs::read(from.join("trail.json")).unwrap()).unwrap();
    assert!(undone(&want) >= 10, "{}", undone(&want));
    let dir = copied(&from, "earlier");
    let before = std::fs::metadata(dir.join(OLD_FILE)).unwrap().len();
    let s = opened(&dir, &gpu);
    same_trail(&trail(&s), &want, "opened");
    drop(s);
    // saved as it is, before its canvas is made and after
    for shown in [false, true] {
        let dir = copied(&from, "earlier");
        let s = CanvasSession::open(text(&dir)).unwrap();
        if shown {
            crate::history_size_tests::show(&s, &gpu);
        }
        s.save(text(&dir)).unwrap();
        drop(s);
        tidy(&dir, "saved the new way");
        let history = held(&dir).1;
        println!("{before} bytes as 0.0.9 kept it, {history} now (shown: {shown})");
        assert!(history < before);
        let s = opened(&dir, &gpu);
        same_trail(&trail(&s), &want, &format!("saved the new way (shown: {shown}) and opened"));
        drop(s);

        // as an earlier version leaves it once it has saved: its file names no history it knows of
        let doc = dir.join("artwork.json");
        let mut json: Value = serde_json::from_slice(&std::fs::read(&doc).unwrap()).unwrap();
        assert!(json.get("history").is_none(), "nothing an earlier version would take for its own");
        assert!(json.as_object_mut().unwrap().remove("undo_history").is_some());
        std::fs::write(&doc, serde_json::to_vec(&json).unwrap()).unwrap();
        let s = opened(&dir, &gpu);
        assert_eq!(trail(&s), [art(&want[0])]);
        stroke(&s, [100.0, 90.0], 60.0, 1.0, 0.0, 1.0);
        s.save(text(&dir)).unwrap();
        drop(s);
        tidy(&dir, "after an earlier version");
        assert_eq!(undone(&trail(&opened(&dir, &gpu))), 1);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// A history past what is kept: it stays within the bound, the newest steps in it as they were; what
/// was left out comes back into it as the artwork is undone towards it.
#[test]
fn the_newest_steps_are_kept_within_the_bound() {
    const STEPS: usize = 40;
    let Some(gpu) = gpu() else { return };
    let dir = folder("bound");
    let s = new_canvas(&gpu, 700, 500);
    pick(&s, AIRBRUSH, 150.0);
    let mut dice = Dice(31);
    let mut bound = u64::MAX;
    let mut most = 0;
    for k in 0..STEPS {
        s.set_color(dice.roll(), dice.roll(), dice.roll());
        stroke(&s, [dice.within(50.0, 650.0), dice.within(50.0, 450.0)], 300.0, dice.within(0.0, 6.0), 1.0, 1.0);
        assert!(s.save_if_idle(text(&dir)).unwrap());
        let history = held(&dir).1;
        if k == STEPS / 2 - 1 {
            // half of them all kept: no more room than for half of those from here on
            bound = history / 2;
            tests_only::MOST_HERE.set(Some(bound));
        } else if k >= STEPS / 2 {
            most = most.max(history);
            // (the index besides the steps: a little more)
            assert!(history <= bound + (8 << 10), "{history} bytes, within {bound}");
        }
    }
    let (got, want) = (trail(&opened(&dir, &gpu)), trail(&s));
    let kept = undone(&got);
    println!("{kept} of {} steps kept in {most} bytes, within {bound}", undone(&want));
    assert!((3..STEPS * 3 / 4).contains(&kept) && most > bound / 2, "{kept} steps, {most} bytes");
    assert_eq!(got[..=kept], want[..=kept], "the newest, as they were");
    // undone past what was kept: those there are kept now, in both directions
    for _ in 0..kept + 5 {
        assert!(s.undo().is_some());
    }
    laid(&s);
    for _ in 0..2 {
        assert!(s.save_if_idle(text(&dir)).unwrap());
    }
    let o = opened(&dir, &gpu);
    assert_eq!(look(&o), look(&s));
    let (mut back, mut on) = (0, 0);
    while let Some(name) = o.undo() {
        assert_eq!(Some(name), s.undo());
        assert_eq!(look(&o), look(&s), "{back} steps back");
        back += 1;
    }
    for _ in 0..back {
        assert_eq!(o.redo(), s.redo());
    }
    while let Some(name) = o.redo() {
        assert_eq!(Some(name), s.redo());
        assert_eq!(look(&o), look(&s), "{on} steps on");
        on += 1;
    }
    println!("undone past them: {back} steps back and {on} on again kept");
    assert!(back >= 1 && on >= 1);
    tests_only::MOST_HERE.set(None);
    drop((s, o));
    std::fs::remove_dir_all(&dir).unwrap();
}

/// The version of an artwork kept as it is opened shares its history's files, none copied (each
/// artwork opened again held its history twice over), and restored it has every step it had; once
/// there is no room for both within the bound, the artwork's own stays.
#[test]
fn the_version_kept_before_shares_the_history() {
    let Some(gpu) = gpu() else { return };
    let root = folder("shared");
    let store = crate::gallery::ArtworkStore::open(text(&root));
    let dir = PathBuf::from(store.new_folder(None));
    small_artwork(&gpu, &dir);
    let old = trail(&opened(&dir, &gpu));
    let before = held(&dir).1;
    let s = opened(&dir, &gpu);
    go_on(&s);
    s.save(text(&dir)).unwrap();
    let kept = dir.join(crate::previous::FOLDER);
    assert!(kept.join("artwork.json").is_file() && !kept.join(FOLDER).exists() && !kept.join(OLD_FILE).exists());
    let after = held(&dir).1;
    println!("{before} bytes of history, {after} with the kept version's");
    assert!(after < before * 2, "{before} then {after}");
    // more steps, saves, and its own still there
    for k in 0..4 {
        stroke(&s, [60.0 + k as f32 * 30.0, 90.0], 70.0, 1.0, 0.0, 1.0);
        s.save(text(&dir)).unwrap();
    }
    tidy(&dir, "both");
    let new = trail(&s);
    drop(s);
    assert!(store.restore_previous_version(text(&dir)));
    same_trail(&trail(&opened(&dir, &gpu)), &old, "restored");
    assert!(store.restore_previous_version(text(&dir)));
    same_trail(&trail(&opened(&dir, &gpu)), &new, "the restore undone");

    // no room for both: the artwork's own, and the kept version opens without
    let s = opened(&dir, &gpu);
    pick(&s, INK, 12.0);
    tests_only::MOST_HERE.set(Some(held(&dir).1));
    for k in 0..8 {
        stroke(&s, [20.0, 30.0 + k as f32 * 12.0], 120.0, 0.0, 0.0, 1.0);
        s.save(text(&dir)).unwrap();
    }
    tests_only::MOST_HERE.set(None);
    tidy(&dir, "no room for both");
    drop(s);
    assert!(undone(&trail(&opened(&dir, &gpu))) >= 1);
    assert!(store.restore_previous_version(text(&dir)));
    assert_eq!(undone(&trail(&opened(&dir, &gpu))), 0);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn earlier_version_history_survives_transient_document_and_index_read_refusal_and_exact_retry() {
    use crate::project::recovery_read_hook::with_error;
    use std::{fs, io::ErrorKind};
    let gpu = gpu().expect("native GPU for exact earlier history retention"); // i18n: literal — native fixture
    for fault_document in [false, true] {
        let root = folder(if fault_document { "earlier-document-read-refused" } else { "earlier-index-read-refused" });
        let store = crate::gallery::ArtworkStore::open(text(&root));
        let dir = PathBuf::from(store.new_folder(None));
        small_artwork(&gpu, &dir);
        let old = trail(&opened(&dir, &gpu));
        let originals: std::collections::BTreeMap<_, _> = tests_only::named(&dir)
            .into_iter()
            .map(|path| {
                let bytes = fs::read(&path).unwrap();
                (path, bytes)
            })
            .collect();
        let saved_index = |marker: &Path| {
            let document: Value = serde_json::from_slice(&fs::read(marker).unwrap()).unwrap();
            let save = document["undo_history"].as_str().expect("actual named undo index"); // i18n: literal — native fixture
            dir.join(FOLDER).join(format!("{save}.index"))
        };
        let original_index = saved_index(&dir.join("artwork.json"));
        assert!(originals.contains_key(&original_index) && originals.len() > 1);
        let previous_marker = dir.join(crate::previous::FOLDER).join("artwork.json");
        let s = opened(&dir, &gpu);
        go_on(&s);

        // This actual save first keeps the original earlier-version
        // document, and writes a new current index. A transient read
        // refusal while resolving the earlier dependencies is not a
        // failed artwork save and is not authority to reclaim them.
        let fault_at = if fault_document { &previous_marker } else { &original_index };
        with_error(fault_at, 0, ErrorKind::PermissionDenied, || {
            s.save(text(&dir)).unwrap();
        });
        assert_eq!(s.edits_saved(), Some(s.edits()));
        assert_eq!(saved_index(&previous_marker), original_index);
        assert_ne!(saved_index(&dir.join("artwork.json")), original_index);
        for (path, bytes) in &originals {
            assert_eq!(&fs::read(path).unwrap(), bytes, "retained earlier history {}", path.display());
        }

        if !fault_document {
            // Even genuine absence of this already named index cannot
            // prove no dependencies. A temporarily displaced index and
            // the rest of its exact native bodies must survive until retry.
            let displaced = root.join("temporarily-displaced-index");
            fs::rename(&original_index, &displaced).unwrap();
            assert!(s.set_name("Current during earlier-index absence".into())); // i18n: literal — native fixture title
            s.save(text(&dir)).unwrap();
            assert!(!original_index.exists());
            for (path, bytes) in &originals {
                if path != &original_index {
                    assert_eq!(&fs::read(path).unwrap(), bytes);
                }
            }
            assert_eq!(&fs::read(&displaced).unwrap(), &originals[&original_index]);
            fs::rename(displaced, &original_index).unwrap();
        }

        // The refusal must not have been cached as an empty dependency
        // list: a later successful save re-resolves it and can prune only
        // genuinely unreferenced files, keeping the actual earlier trail.
        assert!(s.set_name("Current after earlier-history retry".into())); // i18n: literal — native fixture title
        s.save(text(&dir)).unwrap();
        for (path, bytes) in &originals {
            assert_eq!(&fs::read(path).unwrap(), bytes);
        }
        assert_eq!(saved_index(&previous_marker), original_index);
        tidy(&dir, "earlier history retry retains both"); // i18n: literal — native fixture
        let current = trail(&s);
        drop(s);
        assert!(store.restore_previous_version(text(&dir)));
        same_trail(&trail(&opened(&dir, &gpu)), &old, "exact earlier undo/redo after read refusal"); // i18n: literal — native fixture
        assert!(store.restore_previous_version(text(&dir)));
        same_trail(&trail(&opened(&dir, &gpu)), &current, "exact current undo/redo after earlier restore"); // i18n: literal — native fixture
        drop(store);
        fs::remove_dir_all(root).unwrap();
    }
    assert_eq!(gpu.errors(), 0);
}

#[test]
fn interrupted_previous_restore_retains_shared_earlier_undo_through_current_save_and_recovery() {
    use std::{collections::BTreeMap, fs};
    let gpu = gpu().expect("actual native GPU for interrupted earlier-history custody"); // i18n: literal — native fixture
    let root = folder("interrupted-previous-shared-history");
    let store = crate::gallery::ArtworkStore::open(text(&root));
    let dir = PathBuf::from(store.new_folder(None));
    small_artwork(&gpu, &dir);
    let old = trail(&opened(&dir, &gpu));
    let a_marker = fs::read(dir.join("artwork.json")).unwrap();
    let a_dependencies: BTreeMap<_, _> = tests_only::named(&dir)
        .into_iter()
        .map(|file| {
            let bytes = fs::read(&file).unwrap();
            (file, bytes)
        })
        .collect();
    let saved_index = |marker: &Path| {
        let document: Value = serde_json::from_slice(&fs::read(marker).unwrap()).unwrap();
        dir.join(FOLDER).join(format!("{}.index", document["undo_history"].as_str().unwrap()))
    };
    let a_index = saved_index(&dir.join("artwork.json"));
    assert!(a_dependencies.contains_key(&a_index) && a_dependencies.len() > 1);

    let b = opened(&dir, &gpu);
    go_on(&b);
    b.save(text(&dir)).unwrap();
    drop(b);
    let previous = dir.join(crate::previous::FOLDER);
    let restoring = dir.join("previous.restoring");
    assert_eq!(fs::read(previous.join("artwork.json")).unwrap(), a_marker);
    assert_ne!(saved_index(&dir.join("artwork.json")), a_index);

    // Real Gallery restore interrupts after replacing previous with B.
    // A's marker is now solely in the stage, and its undo bodies are
    // still shared, not duplicated into that directory.
    cut_short::after(Some(0));
    let interrupted = catch_unwind(AssertUnwindSafe(|| store.restore_previous_version(text(&dir))));
    cut_short::after(None);
    assert!(interrupted.err().is_some_and(|e| e.is::<cut_short::Ended>()));
    assert_eq!(fs::read(restoring.join("artwork.json")).unwrap(), a_marker);
    assert!(!restoring.join(FOLDER).exists());
    assert_ne!(saved_index(&previous.join("artwork.json")), a_index);
    drop(store);
    let restarted = crate::gallery::ArtworkStore::open(text(&root));
    assert!(!restarted.restore_previous_version(text(&dir)));

    // A legitimate edit/save of the visible B must remain possible,
    // even though the old A stage is not ready to be automatically used.
    // A new current and previous B would ordinarily reclaim A's index.
    let b = opened(&dir, &gpu);
    go_on(&b);
    b.save(text(&dir)).unwrap();
    assert_eq!(b.edits_saved(), Some(b.edits()));
    assert_ne!(saved_index(&dir.join("artwork.json")), a_index);
    assert_ne!(saved_index(&previous.join("artwork.json")), a_index);
    assert_eq!(fs::read(restoring.join("artwork.json")).unwrap(), a_marker);
    for (file, expected) in &a_dependencies {
        assert_eq!(&fs::read(file).unwrap(), expected, "exact retained A dependency {}", file.display());
    }
    let newer = trail(&b);
    drop(b);

    // Explicit synthetic recovery of the known A stage: retain the B
    // previous separately, then admit A through the ordinary Restore.
    // This fixture does not pretend an unknown stage may be auto-promoted.
    fs::rename(&previous, dir.join("previous.displaced-test")).unwrap();
    fs::rename(&restoring, &previous).unwrap();
    assert!(restarted.restore_previous_version(text(&dir)));
    same_trail(&trail(&opened(&dir, &gpu)), &old, "exact A undo after interrupted restore and B save"); // i18n: literal — native fixture
    assert!(restarted.restore_previous_version(text(&dir)));
    same_trail(&trail(&opened(&dir, &gpu)), &newer, "exact B undo after explicit A recovery"); // i18n: literal — native fixture

    // With the ambiguous operation now resolved, ordinary history
    // dependency pruning is again allowed on a subsequent whole save.
    assert!(!crate::previous::unresolved_version_stages(&dir).unwrap());
    let b = opened(&dir, &gpu);
    assert!(b.set_name("Current after earlier recovery".into())); // i18n: literal — native fixture title
    b.save(text(&dir)).unwrap();
    tidy(&dir, "ordinary prune after explicit recovery"); // i18n: literal — native fixture
    drop(b);
    drop(restarted);
    assert_eq!(gpu.errors(), 0);
    fs::remove_dir_all(root).unwrap();
}

/// What a layer keeps for wet brushes between strokes (its store), dried by a step, comes back with it
/// after the artwork is opened again; and one the layer has still is kept once, with the layer.
#[test]
fn a_store_a_step_dried_comes_back_with_it() {
    use menrva_engine::document::LayerId;
    let Some(gpu) = gpu() else { return };
    let dir = folder("store");
    let s = new_canvas(&gpu, 64, 48);
    let layer = LayerId(current(&s));
    let planes: Vec<Vec<u8>> = (1..3u8).map(|k| (0..64 * 48 * 4).map(|i| (i % 241) as u8 / k).collect()).collect();
    let store_of = |s: &CanvasSession| {
        let mut guard = s.shared.lock();
        let st = &mut *guard;
        let (canvas, gpu) = (st.canvas.as_mut().unwrap(), st.gpu.as_ref().unwrap());
        canvas.render(gpu, &mut st.doc, None);
        let planes = canvas.store(layer)?.planes.clone();
        Some(planes.iter().map(|p| canvas.read_layer(gpu, *p).unwrap()).collect::<Vec<_>>())
    };
    pick(&s, INK, 9.0);
    stroke(&s, [10.0, 20.0], 40.0, 0.2, 0.0, 1.0);
    {
        let mut guard = s.shared.lock();
        let st = &mut *guard;
        let (canvas, gpu) = (st.canvas.as_mut().unwrap(), st.gpu.as_ref().unwrap());
        assert!(canvas.put_store(gpu, layer, menrva_gpu::STORE_LIT, &planes));
        canvas.mark_changed([layer]);
    }
    assert!(s.save_if_idle(text(&dir)).unwrap());
    assert!(history_files(&dir, "layer").is_empty(), "kept with the layer");
    let o = opened(&dir, &gpu);
    assert!(store_of(&o).as_ref() == Some(&planes), "opened");
    drop(o);
    s.clear_layer();
    assert!(store_of(&s).is_none());
    assert!(s.save_if_idle(text(&dir)).unwrap());
    assert_eq!(history_files(&dir, "layer").len(), 2, "its planes, which no other file has now");
    let o = opened(&dir, &gpu);
    assert!(store_of(&o).is_none());
    assert!(o.undo().is_some());
    assert!(store_of(&o).as_ref() == Some(&planes), "undone");
    assert!(o.undo().is_some());
    drop((s, o));
    std::fs::remove_dir_all(&dir).unwrap();
}
// Append to crates/core/src/history_kept_tests.rs; relies on its existing native helpers.
#[test]
fn actual_oil_backend_checkpoint_and_saved_undo_restore_the_material() {
    use menrva_engine::{document::LayerId, geom::Vec2, stroke::Stamp};
    use menrva_gpu::{StrokeStyle, StrokeTool, TipKind};
    let Some(gpu) = gpu() else {
        eprintln!("SKIPPED OIL CARRIER");
        return;
    };
    let dir = folder("oil-live-carrier");
    let s = new_canvas(&gpu, 64, 48);
    assert!(s.set_new_profile("Display P3".into()));
    assert!(s.change_profile("sRGB IEC61966-2.1".into()));
    let layer = LayerId(current(&s));
    let state = |session: &CanvasSession| {
        let mut guard = session.shared.lock();
        let st = &mut *guard;
        let (canvas, gpu) = (st.canvas.as_mut().unwrap(), st.gpu.as_ref().unwrap());
        canvas.render(gpu, &mut st.doc, None);
        let visible = canvas.read_layer(gpu, layer).unwrap();
        let planes = canvas.store(layer).map(|store| {
            assert_eq!(store.kind, menrva_gpu::STORE_OIL_RELIEF);
            store.planes.iter().map(|p| canvas.read_layer(gpu, *p).unwrap()).collect::<Vec<_>>()
        });
        (visible, planes)
    };
    let paint = |session: &CanvasSession, colour: [f32; 3], amount: f32| {
        let mut guard = session.shared.lock();
        let st = &mut *guard;
        let (canvas, gpu) = (st.canvas.as_mut().unwrap(), st.gpu.as_ref().unwrap());
        let mut style = StrokeStyle::new(StrokeTool::Paint, colour, 1.0);
        let tip = vec![255_u8; 32 * 32];
        canvas.use_tip_set(gpu, &mut style, 0xfa65, 32, &[&tip], TipKind::Mask);
        assert!(canvas.begin_oil_relief(&st.doc, style));
        let mut dab = Stamp::round(Vec2::new(24.0, 24.0), 8.0, 1.0);
        dab.alpha = 0.7;
        assert!(canvas.add_oil_dabs(&[dab], amount, 0.8));
        canvas.name_next_step("Oil deposit proof");
        canvas.end_stroke();
        canvas.render(gpu, &mut st.doc, None);
        canvas.mark_changed([layer]);
        assert!(!canvas.take_smudge_refused());
    };
    let blank = state(&s);
    paint(&s, [0.7, 0.2, 0.4], 0.4);
    let first = state(&s);
    assert!(first.1.is_some());
    assert_ne!(first.0, blank.0);
    paint(&s, [0.3, 0.4, 0.7], 0.8);
    let last = state(&s);
    assert_ne!(first, last);
    assert!(!s.change_profile("Display P3".to_owned()), "no reinterpretation while relief or its history exists");
    assert!(!s.set_new_profile("Display P3".to_owned()));
    assert!(s.save_if_idle(text(&dir)).unwrap());
    let store_file = crate::layer_store::store_path(&dir, layer);
    let bytes = std::fs::read(&store_file).unwrap();
    let decoded = crate::layer_store::decode(&bytes, (64, 48)).unwrap();
    assert_eq!(decoded.kind, menrva_gpu::STORE_OIL_RELIEF);
    assert_eq!(Some(decoded.planes.clone()), last.1);
    let mut trailing = bytes.clone();
    trailing.push(0);
    assert!(crate::layer_store::decode(&trailing, (64, 48)).is_none());
    let mut malformed = decoded.planes;
    let at = malformed[1].as_chunks_mut::<4>().0.iter_mut().find(|q| q[3] >= 8).unwrap();
    at[0] = 0;
    let bytes =
        crate::layer_store::encode(menrva_gpu::STORE_OIL_RELIEF, (64, 48), decoded.layer_hash, &malformed).unwrap();
    assert!(crate::layer_store::decode(&bytes, (64, 48)).is_none(), "non-scalar premult amount");
    drop(s);
    let o = opened(&dir, &gpu);
    assert_eq!(state(&o), last);
    // Genuine checkpoint retained history including amount plane and visible halo.
    assert!(o.undo().is_some());
    assert_eq!(state(&o), first);
    assert!(o.undo().is_some());
    assert_eq!(state(&o), blank);
    assert!(!o.change_profile("Display P3".to_owned()), "redo still holds oil material");
    // Save while only redo owns the oil. A newly opened, not-yet-shown canvas
    // must not reinterpret those pixels even before its asynchronous history
    // carrier is installed in the GPU.
    assert!(o.save_if_idle(text(&dir)).unwrap());
    assert!(!store_file.exists(), "blank visible layer has no active material");
    let unshown = CanvasSession::open(text(&dir)).unwrap();
    assert!(unshown.shared.lock().history_reading.is_some());
    assert!(!unshown.set_new_profile("Display P3".to_owned()));
    assert!(!unshown.change_profile("Display P3".to_owned()));
    assert_eq!(unshown.profile(), o.profile());
    drop(unshown);
    assert!(o.redo().is_some());
    assert_eq!(state(&o), first);
    assert!(o.redo().is_some());
    assert_eq!(state(&o), last);
    assert!(o.undo().is_some());
    assert!(o.undo().is_some());
    assert_eq!(state(&o), blank);
    assert!(o.undo().is_some(), "ordinary older profile must still be retained");
    assert_eq!(o.profile(), "Display P3");
    assert!(o.redo().is_some());
    assert_eq!(o.profile(), "sRGB IEC61966-2.1");
    assert!(o.redo().is_some());
    assert!(o.redo().is_some());
    assert_eq!(state(&o), last);
    assert_eq!(gpu.errors(), 0);
    eprintln!("LIVE OIL CARRIER EXECUTED: actual checkpoint, durable undo/redo and scalar/profile refusal");
    drop(o);
    std::fs::remove_dir_all(&dir).unwrap();
}

// Append to crates/core/src/history_kept_tests.rs.
#[test]
fn first_party_live_oil_actual_pen_path_pressure_preset_and_explicit_exit() {
    use crate::{PenSample, PointerKind, ToolKind, live_oil::OilReliefPreset};
    let Some(gpu) = gpu() else {
        eprintln!("SKIPPED FIRST PARTY LIVE OIL PEN");
        return;
    };
    let s = new_canvas(&gpu, 64, 64);
    pick(&s, INK, 9.0);
    s.set_brush_size(0.30);
    s.set_brush_opacity(0.6);
    s.set_color(0.7, 0.3, 0.4);
    let chosen = s.current_brush();
    let recipes = s.brush_library();
    let layer = menrva_engine::document::LayerId(current(&s));
    let actual = |s: &CanvasSession| {
        let mut guard = s.shared.lock();
        let st = &mut *guard;
        let (c, g) = (st.canvas.as_mut().unwrap(), st.gpu.as_ref().unwrap());
        c.render(g, &mut st.doc, None);
        let visible = c.read_layer(g, layer).unwrap();
        let planes = c.store(layer).map(|o| {
            assert_eq!(o.kind, menrva_gpu::STORE_OIL_RELIEF);
            o.planes.iter().map(|p| c.read_layer(g, *p).unwrap()).collect::<Vec<_>>()
        });
        (visible, planes)
    };
    let sample = |x: f32, y: f32, pressure: f32, time_ms: f64| PenSample {
        x,
        y,
        pressure,
        time_ms,
        tilt: 0.0,
        orientation: 0.0,
        roll: 0.0,
    };
    let tap = |x: f32, y: f32, p: f32, t: f64| {
        s.stroke_begin(PointerKind::Stylus, vec![sample(x, y, p, t)]);
        s.stroke_add(vec![sample(x + 0.2, y, p, t + 5.)]);
        s.stroke_end(vec![sample(x + 0.3, y, p, t + 10.)]);
    };
    let initial = actual(&s);
    assert_eq!(s.live_oil_preset(), None);
    assert!(s.set_live_oil_preset(Some(OilReliefPreset::Low)));
    assert_eq!(s.current_brush(), chosen);
    assert_eq!(s.brush_library(), recipes);
    assert_eq!(actual(&s), initial, "mode does not make paint");
    assert_eq!(s.live_oil_preset(), Some(OilReliefPreset::Low));
    let _ = s.take_live_oil_notice();
    tap(16., 20., 0.20, 10.);
    tap(46., 20., 0.90, 30.);
    let low = actual(&s);
    let mask = low.1.as_ref().unwrap().get(1).unwrap();
    let maximum = |p: &[u8], x0: usize, x1: usize, y0: usize, y1: usize| {
        (y0..y1).flat_map(|y| (x0..x1).map(move |x| p[(y * 64 + x) * 4])).max().unwrap()
    };
    let p_low = maximum(mask, 5, 27, 8, 31);
    let p_high = maximum(mask, 35, 58, 8, 31);
    assert!(p_high > p_low && p_low > 0, "real native pen pressure {p_low} vs {p_high}");
    assert!(s.set_live_oil_preset(Some(OilReliefPreset::Ridge)));
    s.stroke_begin(PointerKind::Stylus, vec![sample(16., 46., 0.9, 50.)]);
    s.stroke_predict(vec![sample(56., 58., 0.9, 55.)]);
    s.stroke_add(vec![sample(16.2, 46., 0.9, 56.)]);
    s.stroke_end(vec![sample(16.3, 46., 0.9, 60.)]);
    let ridge = actual(&s);
    let amounts = ridge.1.as_ref().unwrap().get(1).unwrap();
    assert!(maximum(amounts, 5, 27, 35, 58) > p_high, "actual preset deposit stronger");
    assert_eq!(maximum(amounts, 49, 63, 50, 64), 0, "prediction not persistent material");
    s.set_tool(ToolKind::Erase);
    tap(16., 46., 1.0, 70.);
    assert_eq!(actual(&s), ridge, "unsupported tool cannot silently flatten");
    assert!(s.take_live_oil_notice().is_some_and(|(_, warning)| warning));
    s.set_tool(ToolKind::Paint);
    assert!(s.set_live_oil_preset(None));
    assert_eq!(actual(&s), ridge, "exit alone is not flatten");
    tap(16., 46., 0.9, 90.);
    assert!(actual(&s).1.is_none(), "normal edit follows original flatten policy");
    assert!(s.undo().is_some());
    assert_eq!(actual(&s), ridge);
    assert_eq!(gpu.errors(), 0);
    eprintln!(
        "FIRST PARTY LIVE OIL PEN EXECUTED: actual user-path pressure, presets, prediction, refusal, exit and undo"
    );
}

#[test]
fn actual_live_bristle_pen_footprints_and_prediction() {
    use crate::{PenSample, PointerKind, live_oil::OilReliefPreset};
    let Some(gpu) = gpu() else {
        eprintln!("SKIPPED ACTUAL BRISTLE PEN");
        return;
    };
    let s = new_canvas(&gpu, 192, 192);
    s.set_brush_size(0.23);
    s.set_brush_opacity(0.8);
    s.set_color(0.56, 0.18, 0.09);
    let layer = menrva_engine::document::LayerId(current(&s));
    let original_brush = s.current_brush();
    let actual = || {
        let mut guard = s.shared.lock();
        let st = &mut *guard;
        let (c, g) = (st.canvas.as_mut().unwrap(), st.gpu.as_ref().unwrap());
        c.render(g, &mut st.doc, None);
        let visible = c.read_layer(g, layer).unwrap();
        let planes = c.store(layer).map(|o| o.planes.iter().map(|p| c.read_layer(g, *p).unwrap()).collect::<Vec<_>>());
        (visible, planes)
    };
    let initial = actual();
    let tap = |p: OilReliefPreset, pressure: f32, tilt: f32, orientation: f32, predict: bool| {
        assert!(s.set_live_oil_preset(Some(p)));
        assert_eq!(s.current_brush(), original_brush);
        let sample = |x, y, time_ms| PenSample { x, y, pressure, tilt, orientation, roll: 0.0, time_ms };
        s.stroke_begin(PointerKind::Stylus, vec![sample(88., 88., 10.)]);
        if predict {
            s.stroke_predict(vec![sample(170., 170., 12.)]);
        }
        s.stroke_add(vec![sample(88.4, 88., 15.)]);
        s.stroke_end(vec![sample(88.8, 88., 20.)]);
        let (visible, planes) = actual();
        let planes = planes.unwrap();
        assert_ne!(visible, initial.0);
        assert!(planes[1].as_chunks::<4>().0.iter().any(|p| p[0] > 0), "actual material deposited");
        assert!(
            (145..192).all(|y| (145..192).all(|x| planes[1][(y * 192 + x) * 4] == 0)),
            "prediction must not deposit"
        );
        assert!(s.undo().is_some());
        assert_eq!(actual(), initial, "undo restores both visible and material owner");
        planes[1].clone()
    };
    let round = tap(OilReliefPreset::BristleRound, 0.90, 0., 0.7, false);
    let light = tap(OilReliefPreset::BristleRound, 0.20, 0., 0.7, false);
    let flat = tap(OilReliefPreset::BristleFlat, 0.90, 0., 0.7, false);
    let fan = tap(OilReliefPreset::BristleFan, 0.90, 0., 0.7, false);
    let leaned = tap(OilReliefPreset::BristleFlat, 0.90, 1.20, 0.7, true);
    assert!(
        round.iter().max() > light.iter().max(),
        "actual gentle pressure remains nonzero, strong pressure increases deposit"
    );
    assert_ne!(round, flat);
    assert_ne!(flat, fan);
    assert_ne!(round, fan);
    assert_ne!(flat, leaned);
    assert_eq!(gpu.errors(), 0);
    eprintln!(
        "LIVE BRISTLE NATIVE PEN EXECUTED: real material footprints for three layouts, pressure, lean, prediction and undo"
    );
}

#[test]
fn actual_continuous_wet_pressure_ramp_event_density_conserved_geometry() {
    use crate::{
        PenSample, PointerKind, oil_transport_planes as planes,
        wet_material::{WetReceipt, WetSettings},
    };
    let Some(gpu) = gpu() else {
        eprintln!("SKIPPED CONTINUOUS CADENCE NATIVE");
        return;
    };
    let extent = planes::Extent::new(96, 96).unwrap();
    let full = planes::Rect::new(extent, 0, 0, 96, 96).unwrap();
    // Same virtual material source, input trajectory and explicit lift for all
    // cadences. Isolate direct deposition here; separate full wet native tests
    // cover pickup and transport. These controls are normal public WetSettings.
    let settings = WetSettings {
        continuous_contact: true,
        stroke_load: 350_000,
        deposit: 32,
        mobility: 0,
        drag: 0,
        leveling: 0,
        pickup: 0,
        ..WetSettings::default()
    };
    let sample = |t: u32, ramp: bool| {
        let p = if !ramp {
            if t <= 240 { 0.20 } else { 0.20 * (256 - t) as f32 / 16. }
        } else if t <= 128 {
            0.20 + 0.70 * t as f32 / 128.
        } else if t <= 192 {
            0.90 - 0.50 * (t - 128) as f32 / 64.
        } else if t <= 240 {
            0.40
        } else {
            0.40 * (256 - t) as f32 / 16.
        };
        PenSample {
            x: 24. + 32. * t as f32 / 256.,
            y: 40.,
            pressure: p,
            tilt: 0.5,
            orientation: 0.7,
            roll: 0.,
            time_ms: 100. + f64::from(t),
        }
    };
    #[derive(Debug, PartialEq, Eq)]
    struct Run {
        raw: Vec<Vec<u8>>,
        receipt: WetReceipt,
        x: [u64; 96],
        y: [u64; 96],
        mass: u64,
    }
    let run = |ms: u32, batched: bool, ramp: bool| {
        let s = new_canvas(&gpu, 96, 96);
        s.set_brush_size(0.19);
        s.set_brush_opacity(0.8);
        assert!(s.set_wet_material_settings(Some(settings)));
        let points: Vec<_> = (ms..256).step_by(ms as usize).map(|t| sample(t, ramp)).collect();
        s.stroke_begin(PointerKind::Stylus, vec![sample(0, ramp)]);
        if batched {
            // Deliberately impossible prediction is not an admitted sample.
            s.stroke_predict(vec![PenSample { x: 90., y: 90., ..sample(ms, ramp) }]);
            s.stroke_add(points);
        } else {
            for point in points {
                s.stroke_add(vec![point]);
            }
        }
        // Pressure is exactly zero at the same real lift event, not one more
        // invented high-pressure endpoint. Pen-down samples include all knots.
        s.stroke_end(vec![sample(256, ramp)]);
        let receipt = s.wet_material_receipt().expect("actual continuous pen receipt");
        assert!(receipt.continuous_dabs > 0 && receipt.deposited > 0);
        assert_eq!(receipt.introduced, settings.stroke_load);
        assert_eq!((receipt.picked, receipt.moved, receipt.fixed), (0, 0, 0));
        let raw = {
            let mut guard = s.shared.lock();
            let st = &mut *guard;
            let layer = st.doc.current();
            let (c, g) = (st.canvas.as_mut().unwrap(), st.gpu.as_ref().unwrap());
            c.render(g, &mut st.doc, None);
            let store = c.store(layer).expect("actual native material carrier");
            assert_eq!(store.kind, menrva_gpu::STORE_OIL_MATERIAL);
            store.planes.iter().map(|id| c.read_layer(g, *id).unwrap()).collect::<Vec<_>>()
        };
        let stock = planes::validate_full(extent, &raw).unwrap();
        for i in 0..5 {
            assert_eq!(
                stock.mobile[i] + stock.fixed[i] + u64::from(receipt.returned_stock[i]),
                u64::from(receipt.source[i]),
                "exact channel custody at {ms}ms"
            );
        }
        let film = planes::extract(extent, full, &raw).unwrap().film().unwrap();
        let mut x = [0_u64; 96];
        let mut y = [0_u64; 96];
        let mut mass = 0u64;
        for (i, c) in film.cells().iter().enumerate() {
            let m = u64::from(c.height());
            x[i % 96] += m;
            y[i / 96] += m;
            mass += m;
        }
        assert_eq!(mass, receipt.deposited);
        assert_eq!(mass + u64::from(receipt.returned), u64::from(receipt.introduced));
        assert!(mass > 0 && mass < u64::from(receipt.introduced), "finite stock not saturated");
        assert!(x[22..29].iter().sum::<u64>() > 0, "actual faint early ramp contact");
        assert!(x[38..45].iter().sum::<u64>() > 0, "actual strong interior ramp contact");
        assert!(x[82..].iter().all(|&v| v == 0) && y[82..].iter().all(|&v| v == 0), "prediction not committed");
        Run { raw, receipt, x, y, mass }
    };
    let dense = run(4, false, true);
    let dense_replay = run(4, true, true);
    assert_eq!(dense_replay, dense);
    // Derive allowable raster location error from the actual native view's
    // largest coarse event displacement, plus one pixel of cell quantization.
    // This is an explicit visual acceptance envelope, not a claim of exact
    // cadence invariance or a theorem for nonlinear wet transport.
    let tolerance = {
        let s = new_canvas(&gpu, 96, 96);
        let st = s.shared.lock();
        let pair = st.to_canvas(&[sample(0, true), sample(16, true)]);
        assert_eq!(pair.len(), 2);
        f64::from(pair[0].pos.distance(pair[1].pos)) + 1.
    };
    // Wasserstein-1 along each native axis in pixels (integral of absolute
    // cumulative probability difference). Normalization uses actual conserved
    // deposited volume; total charge/returned amount is separately tested and
    // printed, not silently equated across different sampled dynamics.
    let w1 = |a: &[u64; 96], ma: u64, b: &[u64; 96], mb: u64| {
        let (mut ca, mut cb) = (0_u64, 0_u64);
        a.iter()
            .zip(b)
            .map(|(&u, &v)| {
                ca += u;
                cb += v;
                (ca as f64 / ma as f64 - cb as f64 / mb as f64).abs()
            })
            .sum::<f64>()
    };
    for ms in [8, 16] {
        let a = run(ms, false, true);
        assert_eq!(run(ms, true, true), a, "identical admitted samples replay exactly at {ms}ms");
        let dx = w1(&a.x, a.mass, &dense.x, dense.mass);
        let dy = w1(&a.y, a.mass, &dense.y, dense.mass);
        eprintln!(
            "CONTINUOUS CADENCE {ms}ms vs 4ms: W1 x={dx:.5}px y={dy:.5}px ceiling={tolerance:.5}px; actual dabs {} vs {}; deposited {} vs {} (exact conserved per run)",
            a.receipt.continuous_dabs, dense.receipt.continuous_dabs, a.mass, dense.mass
        );
        assert!(
            dx <= tolerance && dy <= tolerance,
            "actual path distribution displaced beyond coarse event and pixel envelope"
        );
    }
    // Negative control against a cadence-stable implementation that ignores
    // the actual pressure curve: same path/charge/cadence/tilt, all-light.
    let light = run(4, false, false);
    assert_ne!(light.raw, dense.raw);
    assert!(light.mass < dense.mass, "real high pressure portion must change native transfer");
    assert_eq!(gpu.errors(), 0);
    eprintln!(
        "CONTINUOUS NATIVE CADENCE EXECUTED: 4/8/16ms real pen, constant path and ramp, exact custody and replay, bounded geometric delta"
    );
}

#[test]
#[ignore = "requires actual GPU and original local CIE D65 and CIE1931 2 degree files via PROCRAFT_PIGMENT_D65_CSV and PROCRAFT_PIGMENT_CMF_CSV"]
fn actual_bound_spectral_native_pen_distinguishes_equal_representative_bands_and_reopens() {
    use crate::{
        PenSample, PointerKind,
        oil_render::spectral_fixture_pair,
        oil_transport as transport, oil_transport_planes as planes,
        spectral_palette::Palette,
        wet_material::{WetPigment, WetReceipt, WetSettings},
    };
    use menrva_engine::material_binding::MaterialBinding;
    let gpu = gpu().expect("actual native GPU required for explicit spectral pen witness");
    let dir = folder("bound-spectral-native-pen");
    let [a, b] = spectral_fixture_pair();
    assert_ne!(a.id(), b.id());
    let ca = a.slots().first().unwrap().coefficients();
    let cb = b.slots().first().unwrap().coefficients();
    for nm in [460, 550, 610] {
        let i = (nm - 380) / 5;
        assert_eq!(ca.absorption().get(i), cb.absorption().get(i));
        assert_eq!(ca.scattering().get(i), cb.scattering().get(i));
    }
    assert_ne!(ca.absorption().get((500 - 380) / 5), cb.absorption().get((500 - 380) / 5));
    let extent = planes::Extent::new(96, 96).unwrap();

    #[derive(Debug, PartialEq, Eq)]
    struct Snapshot {
        visible: Vec<u8>,
        kind: Option<u32>,
        raw: Option<Vec<Vec<u8>>>,
        binding: Option<MaterialBinding>,
    }
    fn actual(s: &CanvasSession) -> Snapshot {
        let mut guard = s.shared.lock();
        let st = &mut *guard;
        let id = st.doc.current();
        let (c, g) = (st.canvas.as_mut().unwrap(), st.gpu.as_ref().unwrap());
        c.render(g, &mut st.doc, None);
        let visible = c.read_layer(g, id).unwrap();
        let Some(store) = c.store(id) else {
            return Snapshot { visible, kind: None, raw: None, binding: None };
        };
        let raw = store.planes.iter().map(|p| c.read_layer(g, *p).unwrap()).collect();
        Snapshot { visible, kind: Some(store.kind), raw: Some(raw), binding: store.material.clone() }
    }
    fn steps(s: &CanvasSession) -> u64 {
        s.shared.lock().canvas.as_ref().unwrap().steps_made()
    }
    fn exact_bound(s: &Snapshot, p: &Palette, revision: u64) {
        assert_eq!(s.kind, Some(menrva_gpu::STORE_OIL_BOUND));
        let bound = s.binding.as_ref().expect("real current bound metadata");
        assert_eq!(bound.revision(), revision);
        assert_eq!(bound.palette().bytes(), Some(p.wire()));
        assert!(bound.cohorts().is_none(), "this is palette-only, never a fabricated age book");
        assert_eq!(Palette::decode(bound.palette().bytes().unwrap()).unwrap().id(), p.id());
    }
    fn conserved(extent: planes::Extent, old: Option<&Snapshot>, new: &Snapshot, r: WetReceipt) {
        let current = planes::validate_full(extent, new.raw.as_ref().unwrap()).unwrap();
        let prior = old.map(|s| planes::validate_full(extent, s.raw.as_ref().unwrap()).unwrap());
        for i in 0..5 {
            let initial = prior.as_ref().map_or(0, |stock| stock.mobile[i] + stock.fixed[i]);
            assert_eq!(
                current.mobile[i] + current.fixed[i] + u64::from(r.returned_stock[i]),
                initial + u64::from(r.source[i])
            );
        }
        assert!(r.deposited > 0);
    }
    let prepare_canvas = |s: &CanvasSession, color: [f32; 3]| {
        s.set_brush_size(0.19);
        s.set_brush_opacity(0.8);
        s.set_color(color[0], color[1], color[2]);
    };
    let paint = |s: &CanvasSession, from: [f32; 2], to: [f32; 2], time: f64, predict: bool| {
        let sample = |i: u32| {
            let t = i as f32 / 12.;
            PenSample {
                x: from[0] + (to[0] - from[0]) * t,
                y: from[1] + (to[1] - from[1]) * t,
                pressure: 0.85,
                tilt: 0.4,
                orientation: 0.6,
                roll: 0.,
                time_ms: time + f64::from(i) * 4.,
            }
        };
        s.stroke_begin(PointerKind::Stylus, vec![sample(0)]);
        if predict {
            s.stroke_predict(vec![PenSample { x: 90., y: 90., ..sample(2) }]);
        }
        s.stroke_add((1..12).map(sample).collect());
        s.stroke_end(vec![sample(12)]);
        s.wet_material_receipt().expect("real native material stroke receipt")
    };
    let settings = WetSettings {
        material: WetPigment::WarmEarth,
        continuous_contact: false,
        stroke_load: 2_000_000,
        binder_share: 256,
        viscosity: 0,
        drag: 0,
        leveling: 0,
        pickup: 0,
        deposit: transport::ONE,
        ..WetSettings::default()
    };
    let first_path = ([25., 40.], [59., 40.]);
    let s = new_canvas(&gpu, 96, 96);
    prepare_canvas(&s, [0.8, 0.2, 0.1]);
    let layer = menrva_engine::document::LayerId(current(&s));
    let before = actual(&s);
    let old_brush = s.current_brush();
    let old_color = s.color();
    assert!(!s.has_private_oil_material_for_export());
    let opening_steps = steps(&s);
    assert!(s.set_bound_wet_material_settings(settings, Some(a.clone()), None));
    assert_eq!(actual(&s), before, "preparing a mode cannot install a store or paint");
    assert_eq!(steps(&s), opening_steps);
    assert_eq!(s.current_brush(), old_brush);
    assert_eq!(s.color(), old_color);
    let pending = PenSample { x: 25., y: 40., pressure: 0.85, tilt: 0.4, orientation: 0.6, roll: 0., time_ms: 1. };
    s.stroke_begin(PointerKind::Stylus, vec![pending]);
    assert!(!s.save_if_idle(text(&dir)).unwrap(), "uncommitted spectral pen may not save partial material");
    s.stroke_cancel();
    assert_eq!(actual(&s), before);
    let r_a = paint(&s, first_path.0, first_path.1, 100., true);
    let first = actual(&s);
    exact_bound(&first, &a, 1);
    assert!(s.has_private_oil_material_for_export(), "actual native bound owner requires compatible-export disclosure");
    assert!(r_a.full_spectral);
    assert_eq!(r_a.palette, Some(a.id()));
    conserved(extent, None, &first, r_a);
    assert!(
        (82..96).all(|y| (82..96).all(|x| first.visible[(y * 96 + x) * 4 + 3] == 0)),
        "prediction must not deposit"
    );
    assert_ne!(first.visible, before.visible);
    let info = s.bound_wet_material_info().unwrap();
    assert_eq!(info.palette.wire(), a.wire());
    assert_eq!(info.revision, 1);
    assert!(!info.aged);

    // A second actual canvas, same physical contact and source quanta but
    // different independent immutable K/S table. Ordinary selected RGB is
    // intentionally different and cannot define either material composition.
    let other = new_canvas(&gpu, 96, 96);
    prepare_canvas(&other, [0.1, 0.8, 0.1]);
    assert!(other.set_bound_wet_material_settings(settings, Some(b.clone()), None));
    let r_b = paint(&other, first_path.0, first_path.1, 100., false);
    let distinct = actual(&other);
    exact_bound(&distinct, &b, 1);
    assert!(r_b.full_spectral);
    assert_eq!(r_b.palette, Some(b.id()));
    conserved(extent, None, &distinct, r_b);
    assert_eq!(first.raw, distinct.raw, "same actual raw film for equal settled pen/stock");
    assert_eq!(
        WetReceipt { palette: None, ..r_a },
        WetReceipt { palette: None, ..r_b },
        "same real material receipt except palette identity"
    );
    assert_ne!(
        first.visible, distinct.visible,
        "differing only outside the three old sample bands must change actual native pixels"
    );
    drop(other);

    // Existing kind4 must refuse both a foreign palette and old kind3 mode.
    let unchanged_steps = steps(&s);
    assert!(!s.set_bound_wet_material_settings(settings, Some(b.clone()), None));
    assert!(!s.set_wet_material_settings(Some(settings)));
    assert_eq!(actual(&s), first);
    assert_eq!(steps(&s), unchanged_steps);
    assert_eq!(s.bound_wet_material_info().unwrap().palette.id(), a.id());
    // Pen-down receipt cannot be rebound while its real stroke is unsettled.
    s.stroke_begin(PointerKind::Stylus, vec![PenSample { time_ms: 160., ..pending }]);
    assert!(!s.set_bound_wet_material_settings(settings, Some(b.clone()), None));
    s.stroke_cancel();
    assert_eq!(actual(&s), first);
    assert_eq!(steps(&s), unchanged_steps);
    // Second same-owner actual pen stroke, using another already bound slot.
    let second_settings = WetSettings { material: WetPigment::DeepBlue, ..settings };
    assert!(s.set_bound_wet_material_settings(second_settings, None, None));
    let r_second = paint(&s, [40., 24.], [40., 60.], 200., false);
    let second = actual(&s);
    exact_bound(&second, &a, 2);
    assert!(r_second.full_spectral && r_second.source[1] > 0);
    assert_eq!(r_second.palette, Some(a.id()));
    conserved(extent, Some(&first), &second, r_second);
    assert_ne!(first.raw, second.raw);
    assert!(s.undo().is_some());
    assert_eq!(actual(&s), first);
    assert!(s.redo().is_some());
    assert_eq!(actual(&s), second);
    assert!(!s.change_profile("Display P3".into()));
    assert_eq!(s.current_brush(), old_brush);
    assert_eq!(s.color(), old_color);

    // Both native carriers retain the actual exact new recipe and private
    // planes; historical before/after on the reopened document is not an
    // inferred current recipe. The palette blob is shared in history.
    assert!(s.save_if_idle(text(&dir)).unwrap());
    let bytes = std::fs::read(crate::layer_store::store_path(&dir, layer)).unwrap();
    let saved = crate::layer_store::decode(&bytes, (96, 96)).expect("valid actual bound PCSTORE/3");
    assert!(
        crate::saved_artwork_has_oil_store(&dir.to_string_lossy()),
        "actual native bound save requires Gallery export disclosure"
    );
    assert_eq!(saved.kind, menrva_gpu::STORE_OIL_BOUND);
    assert_eq!(saved.bound_owner, Some(layer));
    assert_eq!(Some(saved.planes), second.raw.clone());
    assert_eq!(saved.material, second.binding);
    let indices = history_files(&dir, "index");
    assert_eq!(indices.len(), 1);
    let index = std::fs::read(indices.iter().next().unwrap()).unwrap();
    assert_eq!(
        index.windows(a.wire().len()).filter(|w| *w == a.wire()).count(),
        1,
        "actual history retains one canonical source body for separate exact revisions"
    );

    drop(s);
    let o = opened(&dir, &gpu);
    assert!(o.wet_material_settings().is_none());
    assert_eq!(actual(&o), second);
    let info = o.bound_wet_material_info().unwrap();
    assert_eq!(info.palette.wire(), a.wire());
    assert_eq!(info.revision, 2);
    assert!(!info.aged);
    assert!(o.undo().is_some());
    assert_eq!(actual(&o), first);
    assert!(o.redo().is_some());
    assert_eq!(actual(&o), second);
    let reentered_steps = steps(&o);
    assert!(!o.set_bound_wet_material_settings(settings, Some(b.clone()), None));
    assert_eq!(steps(&o), reentered_steps);
    assert_eq!(actual(&o), second);
    // No external CIE picker, prepared draft, or replacement coefficients
    // are supplied: native continuation selects the actual persisted palette.
    assert!(o.set_bound_wet_material_settings(settings, None, None));
    let r_third = paint(&o, [24., 64.], [54., 64.], 300., false);
    let third = actual(&o);
    exact_bound(&third, &a, 3);
    assert!(r_third.full_spectral);
    assert_eq!(r_third.palette, Some(a.id()));
    conserved(extent, Some(&second), &third, r_third);
    assert!(o.undo().is_some());
    assert_eq!(actual(&o), second);
    drop(o);

    // Legacy ordinary Wet Material still uses the prior kind3 route, with
    // the same native custody and its own explicit old approximate pixels.
    let legacy = new_canvas(&gpu, 96, 96);
    prepare_canvas(&legacy, [0.8, 0.2, 0.1]);
    assert!(legacy.set_wet_material_settings(Some(settings)));
    let r_old = paint(&legacy, first_path.0, first_path.1, 100., false);
    let old = actual(&legacy);
    assert_eq!(old.kind, Some(menrva_gpu::STORE_OIL_MATERIAL));
    assert!(old.binding.is_none());
    assert!(!r_old.full_spectral && r_old.palette.is_none());
    conserved(extent, None, &old, r_old);
    assert_eq!(old.raw, first.raw);
    assert_ne!(old.visible, first.visible);
    let old_steps = steps(&legacy);
    assert!(!legacy.set_bound_wet_material_settings(settings, Some(a), None));
    assert_eq!(actual(&legacy), old);
    assert_eq!(steps(&legacy), old_steps);
    assert_eq!(gpu.errors(), 0);
    drop(legacy);
    std::fs::remove_dir_all(&dir).unwrap();
    eprintln!(
        "BOUND SPECTRAL NATIVE EXECUTED: real pen, same raw film, distinct unsampled-band color, immutable owner, v3/history reopen and legacy parity"
    );
}

/// Actual material stock, not a mock header: refuse an editable cold
/// open if its saved bytes cannot be read. A read-only preview cannot
/// prune it. After retry, a title-only save with no canvas yet created
/// retains every byte, and normal native clear/undo still works.
fn cold_material_store_read_refusal_and_retry(bound: bool) {
    use crate::{PenSample, PointerKind, project::recovery_read_hook::with_error, wet_material::WetSettings};
    use std::{fs, io::ErrorKind};
    let gpu = gpu().expect("actual native GPU for cold material custody"); // i18n: literal — native fixture
    let dir = folder(if bound { "cold-bound-store-refused" } else { "cold-wet-store-refused" });
    let s = new_canvas(&gpu, 64, 64);
    let layer = menrva_engine::document::LayerId(current(&s));
    s.set_brush_size(0.19);
    s.set_brush_opacity(0.8);
    let settings = WetSettings { drag: 0, leveling: 0, pickup: 0, ..WetSettings::default() };
    if bound {
        let [palette, _] = crate::oil_render::spectral_fixture_pair();
        assert!(s.set_bound_wet_material_settings(settings, Some(palette), None));
    } else {
        assert!(s.set_wet_material_settings(Some(settings)));
    }
    let sample = |i: u32| PenSample {
        x: 20. + i as f32 * 2.,
        y: 30.,
        pressure: 0.85,
        tilt: 0.4,
        orientation: 0.6,
        roll: 0.,
        time_ms: 100. + f64::from(i) * 5.,
    };
    s.stroke_begin(PointerKind::Stylus, vec![sample(0)]);
    s.stroke_add((1..10).map(sample).collect());
    s.stroke_end(vec![sample(10)]);
    assert!(s.wet_material_receipt().unwrap().deposited > 0);
    let actual = |session: &CanvasSession| {
        let mut guard = session.shared.lock();
        let st = &mut *guard;
        let (canvas, g) = (st.canvas.as_mut().unwrap(), st.gpu.as_ref().unwrap());
        canvas.render(g, &mut st.doc, None);
        let visible = canvas.read_layer(g, layer).unwrap();
        let store = canvas.store(layer).map(|store| {
            (
                store.kind,
                store.planes.iter().map(|p| canvas.read_layer(g, *p).unwrap()).collect::<Vec<_>>(),
                store.material.clone(),
            )
        });
        (visible, store)
    };
    let expected = actual(&s);
    let wanted_kind = if bound { menrva_gpu::STORE_OIL_BOUND } else { menrva_gpu::STORE_OIL_MATERIAL };
    assert_eq!(expected.1.as_ref().unwrap().0, wanted_kind);
    assert_eq!(expected.1.as_ref().unwrap().2.is_some(), bound);
    assert!(s.save_if_idle(text(&dir)).unwrap());
    let store = crate::layer_store::store_path(&dir, layer);
    let pixels = crate::project::layer_path(&dir, layer);
    let marker = dir.join("artwork.json");
    let exact = fs::read(&store).unwrap();
    let original_pixels = fs::read(&pixels).unwrap();
    let original_document = fs::read(&marker).unwrap();
    let persisted = crate::layer_store::decode(&exact, (64, 64)).unwrap();
    assert_eq!(&persisted.planes, &expected.1.as_ref().unwrap().1);
    assert_eq!(&persisted.material, &expected.1.as_ref().unwrap().2);
    drop(s);

    for kind in [ErrorKind::PermissionDenied, ErrorKind::NotFound] {
        // NotFound *after* metadata admission is uncertain as well, not
        // evidence there was no layer store when the artwork was opened.
        let refused = with_error(&store, 0, kind, || CanvasSession::open(text(&dir)));
        assert!(refused.is_err());
        let read_only = with_error(&store, 0, kind, || CanvasSession::open_to_read(text(&dir))).unwrap();
        assert!(read_only.save(text(&dir)).is_err());
        drop(read_only);
        assert_eq!(fs::read(&store).unwrap(), exact);
        assert_eq!(fs::read(&pixels).unwrap(), original_pixels);
        assert_eq!(fs::read(&marker).unwrap(), original_document);
    }

    // Retry the original user task only after admission succeeds. No
    // native canvas/GPU store is restored yet during this title-only save.
    let cold = CanvasSession::open(text(&dir)).unwrap();
    assert!(cold.shared.lock().canvas.is_none());
    assert!(cold.set_name("Title after store read retry".to_owned())); // i18n: literal — native fixture title
    cold.save(text(&dir)).unwrap();
    assert_eq!(fs::read(&store).unwrap(), exact);
    assert_eq!(fs::read(&pixels).unwrap(), original_pixels);
    drop(cold);
    let recovered = opened(&dir, &gpu);
    assert_eq!(actual(&recovered), expected);
    let recovered_document: Value = serde_json::from_slice(&fs::read(&marker).unwrap()).unwrap();
    assert_eq!(recovered_document["name"], "Title after store read retry"); // i18n: literal — native fixture title

    // Intentional deletion/undo still operates on the real retained stock.
    recovered.clear_layer();
    assert!(actual(&recovered).1.is_none());
    recovered.save(text(&dir)).unwrap();
    assert!(!store.exists());
    assert!(recovered.undo().is_some());
    assert_eq!(actual(&recovered), expected);
    recovered.save(text(&dir)).unwrap();
    let restored = crate::layer_store::decode(&fs::read(&store).unwrap(), (64, 64)).unwrap();
    assert_eq!(&restored.planes, &expected.1.as_ref().unwrap().1);
    assert_eq!(&restored.material, &expected.1.as_ref().unwrap().2);
    drop(recovered);
    assert_eq!(gpu.errors(), 0);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn actual_cold_wet_material_store_read_refusal_preserves_bytes_and_exact_retry() {
    cold_material_store_read_refusal_and_retry(false);
}

#[test]
#[ignore = "requires actual native GPU and exact original CIE D65 / 1931 fixture files"] // i18n: literal — native gate
fn actual_cold_bound_material_store_read_refusal_preserves_bytes_and_exact_retry() {
    cold_material_store_read_refusal_and_retry(true);
}

#[test]
fn actual_continuous_wet_material_pen_changes_native_raw_and_reopens() {
    use crate::{PenSample, PointerKind, oil_transport_planes as planes, wet_material::WetSettings};
    let Some(gpu) = gpu() else {
        eprintln!("SKIPPED CONTINUOUS WET MATERIAL NATIVE");
        return;
    };
    let dir = folder("continuous-wet-native");
    let extent = planes::Extent::new(96, 96).unwrap();
    let actual = |s: &CanvasSession| {
        let mut guard = s.shared.lock();
        let st = &mut *guard;
        let layer = st.doc.current();
        let (c, g) = (st.canvas.as_mut().unwrap(), st.gpu.as_ref().unwrap());
        c.render(g, &mut st.doc, None);
        let visible = c.read_layer(g, layer).unwrap();
        let raw = c.store(layer).map(|store| {
            assert_eq!(store.kind, menrva_gpu::STORE_OIL_MATERIAL);
            store.planes.iter().map(|p| c.read_layer(g, *p).unwrap()).collect::<Vec<_>>()
        });
        (visible, raw)
    };
    let paint = |s: &CanvasSession, enabled: bool, prediction: bool| {
        s.set_brush_size(0.19);
        s.set_brush_opacity(0.8);
        assert!(
            s.set_wet_material_settings(Some(WetSettings { continuous_contact: enabled, ..WetSettings::default() }))
        );
        let sample = |i: u32| PenSample {
            x: 25. + i as f32 * 2.,
            y: 40.,
            pressure: if i < 5 { 0.20 } else { 0.85 },
            time_ms: 100. + f64::from(i) * 8.,
            tilt: 0.5,
            orientation: 0.7,
            roll: 0.,
        };
        s.stroke_begin(PointerKind::Stylus, vec![sample(0)]);
        if prediction {
            s.stroke_predict(vec![PenSample { x: 90., y: 90., ..sample(1) }]);
        }
        s.stroke_add((1..12).map(sample).collect());
        s.stroke_end(vec![sample(12)]);
        let r = s.wet_material_receipt().unwrap();
        assert!(r.deposited > 0 && r.introduced > 0);
        assert_eq!(r.continuous_dabs > 0, enabled);
        let a = actual(s);
        let stock = planes::validate_full(extent, a.1.as_ref().unwrap()).unwrap();
        for i in 0..5 {
            assert_eq!(stock.mobile[i] + stock.fixed[i] + u64::from(r.returned_stock[i]), u64::from(r.source[i]));
        }
        assert!((82..96).all(|y| (82..96).all(|x| a.0[(y * 96 + x) * 4 + 3] == 0)));
        // A genuine faint-pressure early mark is not lost to double pressure attenuation.
        assert!((30..50).any(|y| (20..29).any(|x| a.0[(y * 96 + x) * 4 + 3] > 0)));
        a
    };
    let cached = new_canvas(&gpu, 96, 96);
    let baseline = paint(&cached, false, false);
    drop(cached);
    let continuous = new_canvas(&gpu, 96, 96);
    let initial = actual(&continuous);
    let result = paint(&continuous, true, true);
    assert_ne!(result.1, baseline.1, "actual analytic mode changes native material distribution");
    assert!(continuous.undo().is_some());
    assert_eq!(actual(&continuous), initial);
    assert!(continuous.redo().is_some());
    assert_eq!(actual(&continuous), result);
    assert!(continuous.save_if_idle(text(&dir)).unwrap());
    drop(continuous);
    let opened = opened(&dir, &gpu);
    assert_eq!(actual(&opened), result);
    assert!(opened.undo().is_some());
    assert_eq!(actual(&opened), initial);
    assert!(opened.redo().is_some());
    assert_eq!(actual(&opened), result);
    drop(opened);
    let replay = new_canvas(&gpu, 96, 96);
    assert_eq!(paint(&replay, true, false), result, "prediction cannot alter committed contact journal");
    assert_eq!(gpu.errors(), 0);
    std::fs::remove_dir_all(&dir).unwrap();
    eprintln!(
        "CONTINUOUS WET NATIVE EXECUTED: actual cached / analytic pen, five-channel custody, replay, history and reopened material"
    );
}

// Exercise the true native owner, not a synthetic brush load or standalone mask.
// Compare enabled and neutral on the very same artwork after exact undo.
fn actual_native_ribbon_case(age: Option<bool>) {
    use crate::{
        PenSample, PointerKind, oil_transport_planes as planes,
        wet_material::{CureSettings, WetReceipt, WetSettings},
    };
    let gpu = gpu().expect("native ribbon material proof requires GPU");
    let dir = folder(match age {
        None => "native-ribbon-kind3",
        Some(false) => "native-ribbon-kind4",
        Some(true) => "native-ribbon-aged",
    });
    let extent = planes::Extent::new(96, 96).unwrap();
    let s = new_canvas(&gpu, 96, 96);
    let palette = age.map(|_| crate::oil_render::spectral_fixture_pair()[0].clone());
    let cure = age.filter(|&v| v).map(|_| CureSettings::default());
    #[derive(Debug, PartialEq, Eq)]
    struct Actual {
        visible: Vec<u8>,
        raw: Option<Vec<Vec<u8>>>,
        binding: Option<menrva_engine::material_binding::MaterialBinding>,
    }
    let actual = |session: &CanvasSession| {
        let mut g = session.shared.lock();
        let st = &mut *g;
        let id = st.doc.current();
        let (c, gpu) = (st.canvas.as_mut().unwrap(), st.gpu.as_ref().unwrap());
        c.render(gpu, &mut st.doc, None);
        let visible = c.read_layer(gpu, id).unwrap();
        let store = c.store(id);
        let raw = store.map(|v| v.planes.iter().map(|id| c.read_layer(gpu, *id).unwrap()).collect());
        let binding = store.and_then(|v| v.material.clone());
        Actual { visible, raw, binding }
    };
    let steps = |session: &CanvasSession| session.shared.lock().canvas.as_ref().unwrap().steps_made();
    let settings = WetSettings {
        continuous_contact: true,
        stroke_load: 850_000,
        deposit: 32,
        mobility: 0,
        drag: 0,
        leveling: 0,
        pickup: 0,
        ..WetSettings::default()
    };
    let set = |session: &CanvasSession, recipe: WetSettings| {
        if age.is_some() {
            session.set_bound_wet_material_settings(recipe, palette.clone(), cure)
        } else {
            session.set_wet_material_settings(Some(recipe))
        }
    };
    s.set_brush_size(0.19);
    s.set_brush_opacity(0.8);
    let brush = s.current_brush();
    let color = s.color();
    let initial = actual(&s);
    assert!(initial.raw.is_none());
    let initial_steps = steps(&s);
    assert!(!set(&s, WetSettings { continuous_contact: false, ribbon_strain: 1, ..settings }));
    assert!(!set(&s, WetSettings { ribbon_strain: 1025, ..settings }));
    assert_eq!(actual(&s), initial);
    assert_eq!(steps(&s), initial_steps);
    let stroke = |session: &CanvasSession, moving: bool, pressure: f32, predict: bool, batched: bool| {
        let sample = |i: u32| PenSample {
            x: if moving { 25. + i.min(12) as f32 * 2. } else { 40. },
            y: if moving { 40. + i.saturating_sub(12) as f32 * 2. } else { 40. },
            pressure,
            time_ms: 100. + f64::from(i) * 6.,
            tilt: 0.5,
            orientation: 0.7,
            roll: 0.,
        };
        session.stroke_begin(PointerKind::Stylus, vec![sample(0)]);
        if predict {
            session.stroke_predict(vec![PenSample { x: 90., y: 90., ..sample(2) }]);
        }
        if batched {
            session.stroke_add((1..20).map(sample).collect());
        } else {
            for i in 1..20 {
                session.stroke_add(vec![sample(i)]);
            }
        }
        session.stroke_end(vec![sample(20)]);
    };
    let run = |session: &CanvasSession, strength: u16, moving: bool, pred: bool, batched: bool| {
        assert!(set(session, WetSettings { ribbon_strain: strength, ..settings }));
        assert_eq!(actual(session), initial);
        stroke(session, moving, 0.85, pred, batched);
        let r: WetReceipt = session.wet_material_receipt().expect("actual ribbon material receipt");
        assert!(r.deposited > 0 && r.continuous_dabs > 0);
        assert_eq!(r.introduced, settings.stroke_load);
        assert_eq!((r.picked, r.moved, r.fixed), (0, 0, 0));
        let now = actual(session);
        let stock = planes::validate_full(extent, now.raw.as_ref().unwrap()).unwrap();
        for i in 0..5 {
            assert_eq!(stock.mobile[i] + stock.fixed[i] + u64::from(r.returned_stock[i]), u64::from(r.source[i]));
        }
        assert_eq!(r.deposited + r.returned as u64, u64::from(r.introduced));
        assert!(r.returned > 0, "fixture must use finite unsaturated charge");
        assert!(
            (82..96).all(|y| (82..96).all(|x| now.visible[(y * 96 + x) * 4 + 3] == 0)),
            "prediction remains invisible"
        );
        if let Some(p) = &palette {
            let info = session.bound_wet_material_info().unwrap();
            assert_eq!(info.palette.id(), p.id());
            assert_eq!(info.aged, age.unwrap());
            if info.aged {
                assert!(session.wet_cohort_receipt().unwrap().stroke.is_some());
            }
        }
        assert_eq!(session.current_brush(), brush);
        assert_eq!(session.color(), color);
        (now, r)
    };
    // A stationary touch has no directional stimulus or prior strain.
    let neutral_point = run(&s, 0, false, false, true);
    assert!(s.undo().is_some());
    assert_eq!(actual(&s), initial);
    assert_eq!(run(&s, 1024, false, false, true), neutral_point);
    assert!(s.undo().is_some());
    assert_eq!(actual(&s), initial);
    let neutral = run(&s, 0, true, false, true);
    assert!(s.undo().is_some());
    assert_eq!(actual(&s), initial);
    let strained = run(&s, 1024, true, true, true);
    assert_ne!(strained.0.raw, neutral.0.raw, "actual directional geometry must change raw stock, not just a badge");
    assert_ne!(strained.0.visible, neutral.0.visible);
    let after_steps = steps(&s);
    // Capability is already measured by the preceding real stylus work.
    // A zero-pressure input (not a fabricated pressureless mouse) adds nothing.
    stroke(&s, true, 0., false, true);
    assert_eq!(actual(&s), strained.0);
    assert_eq!(steps(&s), after_steps);
    assert!(s.undo().is_some());
    assert_eq!(actual(&s), initial);
    assert_eq!(run(&s, 1024, true, false, false), strained, "same admitted samples, no guessed prediction");
    assert!(s.undo().is_some());
    assert_eq!(actual(&s), initial);
    assert!(s.redo().is_some());
    assert_eq!(actual(&s), strained.0);
    assert!(s.save_if_idle(text(&dir)).unwrap());
    drop(s);
    let reopened = opened(&dir, &gpu);
    assert_eq!(actual(&reopened), strained.0);
    assert!(reopened.undo().is_some());
    assert_eq!(actual(&reopened), initial);
    assert!(reopened.redo().is_some());
    assert_eq!(actual(&reopened), strained.0);
    drop(reopened);
    assert_eq!(gpu.errors(), 0);
    std::fs::remove_dir_all(&dir).unwrap();
    eprintln!(
        "NATIVE RIBBON MATERIAL EXECUTED {age:?}: real directional strain, stationary neutrality, zero load, exact finite channel custody and replay/history/reopen"
    );
}
#[test]
fn actual_native_directional_ribbon_material() {
    actual_native_ribbon_case(None);
}
#[test]
#[ignore = "requires actual GPU and original local CIE D65 and 1931 2 degree source files"]
fn actual_native_bound_directional_ribbon_material() {
    actual_native_ribbon_case(Some(false));
}
#[test]
#[ignore = "requires actual GPU and original local CIE D65 and 1931 2 degree source files"]
fn actual_native_aged_directional_ribbon_material() {
    actual_native_ribbon_case(Some(true));
}

#[test]
fn actual_oil_catalogue_draft_changes_native_finite_pen_stock_without_rgb_rebinding() {
    use crate::{
        PenSample, PointerKind, oil_transport_planes as planes,
        wet_material::{WetPigment, WetSettings},
    };
    let Some(gpu) = gpu() else {
        eprintln!("SKIPPED NATIVE OIL CATALOGUE");
        return;
    };
    let dir = folder("oil-catalogue-native");
    let base = WetSettings { material: WetPigment::DeepBlue, ..WetSettings::default() };
    let mut actual_results = Vec::new();
    for id in [11, 71] {
        let s = new_canvas(&gpu, 96, 96);
        let layer = menrva_engine::document::LayerId(current(&s));
        let extent = planes::Extent::new(96, 96).unwrap();
        let read = |s: &CanvasSession| {
            let mut guard = s.shared.lock();
            let st = &mut *guard;
            let (c, g) = (st.canvas.as_mut().unwrap(), st.gpu.as_ref().unwrap());
            c.render(g, &mut st.doc, None);
            let visible = c.read_layer(g, layer).unwrap();
            let raw = c
                .store(layer)
                .map(|store| store.planes.iter().map(|id| c.read_layer(g, *id).unwrap()).collect::<Vec<_>>());
            (visible, raw)
        };
        s.set_brush_size(0.19);
        s.set_brush_opacity(0.8);
        s.set_color(0.8, 0.2, 0.1); // unrelated RGB, chosen actual material is blue
        let original = s.current_brush();
        let before = read(&s);
        let settings = base.with_oil_study(id, false).unwrap();
        assert_eq!(read(&s), before, "creating a draft cannot paint");
        assert!(s.set_wet_material_settings(Some(settings)));
        assert_eq!(s.current_brush(), original);
        assert_eq!(read(&s), before, "activating a draft cannot paint");
        let sample = |i: u32| PenSample {
            x: 25. + 3. * i as f32,
            y: 40.,
            pressure: 0.85,
            tilt: 0.4,
            orientation: 0.6,
            roll: 0.,
            time_ms: 100. + 4. * f64::from(i),
        };
        s.stroke_begin(PointerKind::Stylus, vec![sample(0)]);
        s.stroke_add((1..12).map(sample).collect());
        s.stroke_end(vec![sample(12)]);
        let painted = read(&s);
        let receipt = s.wet_material_receipt().unwrap();
        assert_eq!(receipt.introduced, settings.stroke_load);
        assert!(receipt.deposited > 0 && receipt.source[1] > 0 && receipt.source[0] == 0);
        let stock = planes::validate_full(extent, painted.1.as_ref().unwrap()).unwrap();
        assert!(stock.mobile[1] > 0 && stock.mobile[0] == 0);
        for i in 0..5 {
            assert_eq!(
                stock.mobile[i] + stock.fixed[i] + u64::from(receipt.returned_stock[i]),
                u64::from(receipt.source[i])
            );
        }
        assert!(s.undo().is_some());
        assert_eq!(read(&s), before);
        assert!(s.redo().is_some());
        assert_eq!(read(&s), painted);
        if id == 71 {
            assert!(s.save_if_idle(text(&dir)).unwrap());
            drop(s);
            let peer = opened(&dir, &gpu);
            assert_eq!(read(&peer), painted);
            assert!(peer.wet_material_settings().is_none());
        }
        actual_results.push((receipt, painted));
    }
    assert!(actual_results[1].0.deposited > actual_results[0].0.deposited);
    assert_ne!(actual_results[1].1, actual_results[0].1);
    assert_eq!(gpu.errors(), 0);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn actual_wet_material_native_pen_conservation_setting_save_undo_redo() {
    use crate::{
        PenSample, PointerKind, oil_curing, oil_transport_planes as planes,
        wet_material::{WetPigment, WetSettings},
    };
    let Some(gpu) = gpu() else {
        eprintln!("SKIPPED WET MATERIAL NATIVE");
        return;
    };
    let dir = folder("wet-material-native");
    let s = new_canvas(&gpu, 96, 96);
    s.set_brush_size(0.19);
    s.set_brush_opacity(0.8);
    let layer = menrva_engine::document::LayerId(current(&s));
    let extent = planes::Extent::new(96, 96).unwrap();
    let actual = |s: &CanvasSession| {
        let mut guard = s.shared.lock();
        let st = &mut *guard;
        let (c, g) = (st.canvas.as_mut().unwrap(), st.gpu.as_ref().unwrap());
        c.render(g, &mut st.doc, None);
        let visible = c.read_layer(g, layer).unwrap();
        let data = c.store(layer).map(|store| {
            assert_eq!(store.kind, menrva_gpu::STORE_OIL_MATERIAL);
            store.planes.iter().map(|p| c.read_layer(g, *p).unwrap()).collect::<Vec<_>>()
        });
        (visible, data)
    };
    let initial = actual(&s);
    let old_brush = s.current_brush();
    let stroke = |session: &CanvasSession, from: (f32, f32), to: (f32, f32), time: f64| {
        let sample = |f: f32, t: f64| PenSample {
            x: from.0 + (to.0 - from.0) * f,
            y: from.1 + (to.1 - from.1) * f,
            time_ms: t,
            pressure: 0.85,
            tilt: 0.4,
            orientation: 0.6,
            roll: 0.0,
        };
        session.stroke_begin(PointerKind::Stylus, vec![sample(0., time)]);
        session.stroke_predict(vec![PenSample { x: 90., y: 90., ..sample(0.5, time + 10.) }]);
        session.stroke_add((1..12).map(|i| sample(i as f32 / 12., time + f64::from(i) * 4.)).collect());
        session.stroke_end(vec![sample(1., time + 48.)]);
    };
    assert!(s.set_wet_material_settings(Some(WetSettings::default())));
    assert_eq!(s.current_brush(), old_brush);
    let start = PenSample { x: 25., y: 35., pressure: 0.9, tilt: 0., orientation: 0., roll: 0., time_ms: 1. };
    s.stroke_begin(PointerKind::Stylus, vec![start]);
    assert!(!s.save_if_idle(text(&dir)).unwrap(), "pending actual wet pen is not idle");
    s.stroke_cancel();
    assert_eq!(actual(&s), initial, "cancelled touch is not a material operation");
    s.stroke_begin(PointerKind::Stylus, vec![start]);
    s.stroke_add(vec![PenSample { x: 1.0e10, time_ms: 2., ..start }]);
    s.stroke_end(vec![PenSample { time_ms: 3., ..start }]);
    assert_eq!(actual(&s), initial, "unbounded finite input refuses the entire stroke");
    stroke(&s, (25., 40.), (59., 40.), 100.);
    let a = actual(&s);
    assert_ne!(a.0, initial.0);
    let raw_a = a.1.as_ref().expect("actual new material stroke");
    let status = s.material_custody_status();
    assert_eq!(status.kind, crate::material_status::MaterialOwnerKind::VirtualWet);
    assert!(status.revision.is_none() && !status.current_material_refused);
    assert!(s.take_material_recovery_notice().is_none());
    let stock_a = planes::validate_full(extent, raw_a).unwrap();
    let receipt = s.wet_material_receipt().unwrap();
    assert!(receipt.deposited > 0 && stock_a.mobile[0] > 0);
    for i in 0..5 {
        assert_eq!(
            stock_a.mobile[i] + stock_a.fixed[i] + u64::from(receipt.returned_stock[i]),
            u64::from(receipt.source[i])
        );
    }
    assert!((82..96).all(|y| (82..96).all(|x| a.0[(y * 96 + x) * 4 + 3] == 0)), "prediction deposited nothing");
    assert!(
        s.set_wet_material_settings(Some(WetSettings { material: WetPigment::DeepBlue, ..WetSettings::default() }))
    );
    stroke(&s, (40., 24.), (40., 60.), 200.);
    let b = actual(&s);
    assert_ne!(b, a);
    let stock_b = planes::validate_full(extent, b.1.as_ref().unwrap()).unwrap();
    let r = s.wet_material_receipt().unwrap();
    assert!(r.deposited > 0 && r.picked > 0 && stock_b.mobile[1] > 0);
    for i in 0..5 {
        assert_eq!(
            stock_b.mobile[i] + stock_b.fixed[i] + u64::from(r.returned_stock[i]),
            stock_a.mobile[i] + stock_a.fixed[i] + u64::from(r.source[i])
        );
    }
    assert!(s.undo().is_some());
    assert_eq!(actual(&s), a);
    assert!(s.redo().is_some());
    assert_eq!(actual(&s), b);
    let mut sample = oil_curing::Film::new(oil_curing::Formulation::default(), 1.0, 0.8, 0.5).unwrap();
    sample.advance(oil_curing::Environment::default(), 576).unwrap();
    let target = (sample.summary().average_network * 65535.).floor() as u16;
    assert!(target > 0);
    assert!(s.apply_wet_setting_target(target));
    let set = actual(&s);
    let stock_set = planes::validate_full(extent, set.1.as_ref().unwrap()).unwrap();
    for i in 0..5 {
        assert_eq!(stock_set.mobile[i] + stock_set.fixed[i], stock_b.mobile[i] + stock_b.fixed[i]);
    }
    assert!(stock_set.fixed.iter().sum::<u64>() > 0);
    assert!(s.apply_wet_setting_target(target));
    assert_eq!(actual(&s), set);
    // Repeat is idempotent: exactly one undo returns to the un-set state.
    assert!(s.undo().is_some());
    assert_eq!(actual(&s), b);
    assert!(s.redo().is_some());
    assert_eq!(actual(&s), set);
    assert!(!s.change_profile("Display P3".into()));
    assert!(s.save_if_idle(text(&dir)).unwrap());
    let bytes = std::fs::read(crate::layer_store::store_path(&dir, layer)).unwrap();
    let decoded = crate::layer_store::decode(&bytes, (96, 96)).expect("strict v2 material PNG");
    assert_eq!(Some(decoded.planes), set.1);
    let mut corrupted = bytes.clone();
    corrupted[36] ^= 1;
    assert!(crate::layer_store::decode(&corrupted, (96, 96)).is_none());
    let mut trailing = bytes.clone();
    trailing.push(0);
    assert!(crate::layer_store::decode(&trailing, (96, 96)).is_none());
    drop(s);
    let o = opened(&dir, &gpu);
    assert_eq!(actual(&o), set);
    assert!(o.wet_material_settings().is_none());
    assert!(o.undo().is_some());
    assert_eq!(actual(&o), b);
    assert!(o.redo().is_some());
    assert_eq!(actual(&o), set);
    assert!(o.apply_wet_setting_target(u16::MAX));
    let fully = actual(&o);
    assert!(planes::validate_full(extent, fully.1.as_ref().unwrap()).unwrap().mobile.iter().all(|&n| n == 0));
    assert!(o.set_wet_material_settings(Some(WetSettings { stroke_load: 0, ..WetSettings::default() })));
    stroke(&o, (25., 40.), (59., 40.), 300.);
    assert_eq!(actual(&o), fully, "fixed film cannot be lifted by an empty brush");
    assert_eq!(gpu.errors(), 0);
    eprintln!(
        "WET MATERIAL NATIVE EXECUTED: actual pen, five-channel stock custody, model-derived setting, exact undo/redo and reopened v2 field"
    );
    drop(o);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn actual_wet_yield_threshold_affects_native_flow_not_custody_replay_or_history() {
    use crate::{
        PenSample, PointerKind, oil_transport as t, oil_transport_planes as planes, wet_material::WetSettings,
    };
    let gpu = gpu().expect("actual native wet threshold requires GPU");
    let dir = folder("native-wet-yield-threshold");
    let s = new_canvas(&gpu, 96, 96);
    s.set_brush_size(0.19);
    s.set_brush_opacity(0.8);
    let layer = menrva_engine::document::LayerId(current(&s));
    let extent = planes::Extent::new(96, 96).unwrap();
    let actual = |session: &CanvasSession| {
        let mut guard = session.shared.lock();
        let st = &mut *guard;
        let (c, g) = (st.canvas.as_mut().unwrap(), st.gpu.as_ref().unwrap());
        c.render(g, &mut st.doc, None);
        let visible = c.read_layer(g, layer).unwrap();
        let store = c.store(layer).expect("actual wet material owner");
        assert_eq!(store.kind, menrva_gpu::STORE_OIL_MATERIAL);
        let raw = store.planes.iter().map(|p| c.read_layer(g, *p).unwrap()).collect::<Vec<_>>();
        (visible, raw)
    };
    let steps = |session: &CanvasSession| session.shared.lock().canvas.as_ref().unwrap().steps_made();
    let stroke = |session: &CanvasSession, from: f32, to: f32, time: f64| {
        let point = |i: u32| {
            let f = i as f32 / 12.;
            PenSample {
                x: from + (to - from) * f,
                y: 40.,
                pressure: 0.85,
                tilt: 0.4,
                orientation: 0.6,
                roll: 0.,
                time_ms: time + f64::from(i) * 5.,
            }
        };
        session.stroke_begin(PointerKind::Stylus, vec![point(0)]);
        session.stroke_predict(vec![PenSample { x: 90., y: 90., ..point(2) }]);
        session.stroke_add((1..12).map(point).collect());
        session.stroke_end(vec![point(12)]);
    };
    let base = WetSettings { drag: 0, leveling: 0, pickup: 0, deposit: t::ONE, viscosity: 0, ..WetSettings::default() };
    assert!(s.set_wet_material_settings(Some(base)));
    stroke(&s, 25., 59., 100.);
    assert!(s.wet_material_receipt().unwrap().deposited > 0);
    assert!(s.apply_wet_setting_target(16384)); // explicit only; some mobile, some immobile
    let before = actual(&s);
    let inventory = planes::validate_full(extent, &before.1).unwrap();
    assert!(inventory.mobile.iter().sum::<u64>() > 0 && inventory.fixed.iter().sum::<u64>() > 0);
    let before_steps = steps(&s);
    let flow =
        WetSettings { stroke_load: 0, deposit: 0, pickup: 0, drag: t::ONE, leveling: 0, mobility: t::ONE, ..base };
    let blocked = WetSettings { yield_threshold: t::ONE, ..flow };
    assert!(s.set_wet_material_settings(Some(blocked)));
    assert!(!s.set_wet_material_settings(Some(WetSettings { yield_threshold: t::ONE + 1, ..flow })));
    assert_eq!(s.wet_material_settings(), Some(blocked));
    let previous_receipt = s.wet_material_receipt();
    stroke(&s, 25., 59., 200.);
    assert_eq!(actual(&s), before);
    assert_eq!(steps(&s), before_steps);
    assert_eq!(s.wet_material_receipt(), previous_receipt, "last committed operation is unchanged by a closed face");
    assert!(s.set_wet_material_settings(Some(WetSettings { drag: 0, leveling: t::ONE, ..blocked })));
    stroke(&s, 42., 42., 300.);
    assert_eq!(actual(&s), before);
    assert_eq!(steps(&s), before_steps);

    // Zero threshold retains the old actual drag. An enabled finite threshold
    // still permits strong actual contact, but changes its raw result.
    assert!(s.set_wet_material_settings(Some(flow)));
    stroke(&s, 25., 59., 400.);
    let ungated = actual(&s);
    assert_ne!(ungated.1, before.1);
    assert!(s.wet_material_receipt().unwrap().moved > 0);
    assert_eq!(planes::validate_full(extent, &ungated.1).unwrap(), inventory);
    assert!(s.undo().is_some());
    assert_eq!(actual(&s), before);
    assert!(s.set_wet_material_settings(Some(WetSettings { yield_threshold: t::ONE / 8, ..flow })));
    stroke(&s, 25., 59., 500.);
    let gated = actual(&s);
    let receipt = s.wet_material_receipt().unwrap();
    assert!(receipt.moved > 0);
    assert_eq!(
        (receipt.introduced, receipt.returned, receipt.picked, receipt.deposited, receipt.fixed),
        (0, 0, 0, 0, 0)
    );
    assert_ne!(gated.1, before.1);
    assert_ne!(gated.1, ungated.1);
    assert_eq!(planes::validate_full(extent, &gated.1).unwrap(), inventory);
    assert!(s.save_if_idle(text(&dir)).unwrap());
    drop(s);
    let opened = opened(&dir, &gpu);
    assert!(opened.wet_material_settings().is_none(), "draft is not a fabricated persisted recipe");
    assert_eq!(actual(&opened), gated);
    assert!(opened.undo().is_some());
    assert_eq!(actual(&opened), before);
    assert!(opened.redo().is_some());
    assert_eq!(actual(&opened), gated);
    assert_eq!(gpu.errors(), 0);
    drop(opened);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
#[ignore = "requires actual native GPU and exact original CIE D65 / 1931 files via PROCRAFT_PIGMENT_D65_CSV and PROCRAFT_PIGMENT_CMF_CSV"]
fn actual_bound_aged_material_independent_exchange_time_reopen_and_exact_custody() {
    use crate::{
        PenSample, PointerKind,
        oil_curing::{Environment, Formulation, Medium, OilFamily},
        oil_curing_cohorts::Layer as Book,
        oil_transport_planes as planes,
        wet_material::{CureSettings, WetSettings},
    };
    let gpu = gpu().expect("actual independently advanced material needs native GPU");
    let [palette, _] = crate::oil_render::spectral_fixture_pair();
    let dir = folder("bound-age-independent-exchange");
    let extent = planes::Extent::new(96, 96).unwrap();
    let s = new_canvas(&gpu, 96, 96);
    let layer = menrva_engine::document::LayerId(current(&s));
    s.set_brush_size(0.19);
    s.set_brush_opacity(0.8);
    let snapshot = |session: &CanvasSession| {
        let mut guard = session.shared.lock();
        let st = &mut *guard;
        let (canvas, g) = (st.canvas.as_mut().unwrap(), st.gpu.as_ref().unwrap());
        canvas.render(g, &mut st.doc, None);
        let visible = canvas.read_layer(g, st.doc.current()).unwrap();
        let store = canvas.store(st.doc.current()).expect("actual chronological material");
        let binding = store.material.as_ref().unwrap().clone();
        let raw = store.planes.iter().map(|p| canvas.read_layer(g, *p).unwrap()).collect::<Vec<_>>();
        let owner = planes::Owner::new(st.doc.current().0, binding.revision(), extent, planes::PALETTE_LAYOUT).unwrap();
        let book = Book::decode_checked(owner, binding.cohorts().unwrap().bytes().unwrap(), &raw).unwrap();
        (visible, raw, binding, book)
    };
    let base = WetSettings { drag: 0, leveling: 0, pickup: 0, ..WetSettings::default() };
    let cure = CureSettings {
        formulation: Formulation { oil: OilFamily::LinseedLike, medium: Medium::VolatileBearing },
        depth: 0.5,
        initial_oxygen: 0.,
        conditioning: 0.5,
    };
    assert!(s.set_bound_wet_material_settings(base, Some(palette.clone()), Some(cure)));
    let sample = |i: u32| PenSample {
        x: 25. + 34. * i as f32 / 12.,
        y: 40.,
        pressure: 0.85,
        tilt: 0.45,
        orientation: 0.65,
        roll: 0.,
        time_ms: 100. + f64::from(i) * 5.,
    };
    s.stroke_begin(PointerKind::Stylus, vec![sample(0)]);
    s.stroke_add((1..12).map(sample).collect());
    s.stroke_end(vec![sample(12)]);
    let a = snapshot(&s);
    assert_eq!(a.3.cohorts().len(), 1);
    assert_eq!(a.3.clock(), 0);
    assert!(a.3.custody().mobile[4] > 0);
    let step = s.shared.lock().canvas.as_ref().unwrap().steps_made();
    let virtual_evaporation = Environment::new_independent(20., 0.95, 1., 0., 1., 0.).unwrap();
    assert!(s.advance_bound_wet_material(virtual_evaporation, 0));
    assert!(!s.advance_bound_wet_material(virtual_evaporation, u32::MAX));
    assert_eq!(a, snapshot(&s));
    assert_eq!(step, s.shared.lock().canvas.as_ref().unwrap().steps_made());
    assert!(s.advance_bound_wet_material(virtual_evaporation, 576));
    let b = snapshot(&s);
    assert_eq!((&b.0, &b.1), (&a.0, &a.1));
    assert_eq!(b.2.revision(), a.2.revision() + 1);
    assert_eq!(b.3.custody(), a.3.custody());
    let bc = b.3.cohorts()[0].chemistry();
    assert_eq!(bc.ticks(), 576);
    assert_eq!(bc.summary().conditioning, 0.5);
    assert_eq!(bc.summary().average_network, 0.);
    assert_eq!(bc.inventory().oxygen_in, 0.);
    let emitted = bc.inventory().volatile_emitted;
    assert!(emitted > 0.);
    let er = s.wet_cohort_receipt().unwrap().advance.unwrap();
    assert_eq!(er.fixed_gain, [0; 5]);
    assert_eq!(er.dirty, None);
    assert!(s.undo().is_some());
    assert_eq!(snapshot(&s), a);
    assert!(s.redo().is_some());
    assert_eq!(snapshot(&s), b);

    let virtual_conditioning = Environment::new_independent(20., 0.95, 1., 0., 0., 1.).unwrap();
    assert!(s.advance_bound_wet_material(virtual_conditioning, 576));
    let c = snapshot(&s);
    let cc = c.3.cohorts()[0].chemistry();
    assert_eq!((&c.0, &c.1), (&b.0, &b.1));
    assert_eq!(c.3.custody(), a.3.custody());
    assert_eq!(cc.ticks(), 1152);
    assert_eq!(cc.summary().average_network, 0.);
    assert!(cc.summary().conditioning > 0.9);
    assert_eq!(cc.inventory().volatile_emitted, emitted);
    let cr = s.wet_cohort_receipt().unwrap().advance.unwrap();
    assert_eq!(cr.fixed_gain, [0; 5]);
    assert_eq!(cr.dirty, None);

    let virtual_oxidation = Environment::new_independent(20., 0.05, 1., 1., 0., 0.).unwrap();
    assert!(s.advance_bound_wet_material(virtual_oxidation, 576));
    let d = snapshot(&s);
    let dc = d.3.cohorts()[0].chemistry();
    assert_eq!(dc.ticks(), 1728);
    assert_eq!(dc.summary().conditioning, cc.summary().conditioning);
    assert_eq!(dc.inventory().volatile_emitted, emitted);
    assert!(dc.inventory().oxygen_consumed > 0. && dc.summary().average_network > 0.);
    assert!(dc.inventory().oxygen_balance_error().abs() < 1e-9);
    assert!(dc.inventory().volatile_balance_error().abs() < 1e-9);
    assert_eq!(d.3.custody().total(), a.3.custody().total());
    assert!(d.3.custody().fixed[4] > 0);
    assert_ne!(d.1, c.1);
    assert!(s.wet_cohort_receipt().unwrap().advance.unwrap().dirty.is_some());
    assert_eq!(d.3.cohorts()[0].born(), 0);
    assert!(s.undo().is_some());
    assert_eq!(snapshot(&s), c);
    assert!(s.redo().is_some());
    assert_eq!(snapshot(&s), d);
    assert!(s.save_if_idle(text(&dir)).unwrap());
    let bytes = std::fs::read(crate::layer_store::store_path(&dir, layer)).unwrap();
    let stored = crate::layer_store::decode(&bytes, (96, 96)).unwrap();
    assert_eq!(stored.material.as_ref(), Some(&d.2));
    assert_eq!(stored.planes, d.1);
    drop(s);
    let o = opened(&dir, &gpu);
    assert_eq!(snapshot(&o), d);
    assert!(o.undo().is_some());
    assert_eq!(snapshot(&o), c);
    assert!(o.redo().is_some());
    assert_eq!(snapshot(&o), d);
    assert_eq!(gpu.errors(), 0);
    drop(o);
    std::fs::remove_dir_all(dir).unwrap();
    eprintln!(
        "ACTUAL INDEPENDENT EXCHANGE EXECUTED: volatile and humidity-only metadata edits, oxygen fixed stock, exact history and reopen."
    );
}

#[test]
#[ignore = "requires actual native GPU and exact original CIE D65 / 1931 files via PROCRAFT_PIGMENT_D65_CSV and PROCRAFT_PIGMENT_CMF_CSV"]
fn actual_bound_aged_material_pen_time_mix_export_both_native_carriers() {
    use crate::{
        PenSample, PointerKind,
        oil_curing::{self, Formulation, Medium, OilFamily},
        oil_curing_cohorts::Layer as Book,
        oil_transport as t, oil_transport_planes as planes,
        wet_material::{CureSettings, WetPigment, WetSettings},
    };
    let Some(gpu) = gpu() else {
        eprintln!("SKIPPED ACTUAL BOUND AGED MATERIAL NATIVE");
        return;
    };
    let [palette, foreign] = crate::oil_render::spectral_fixture_pair();
    let dir = folder("bound-age-actual-native");
    let extent = planes::Extent::new(96, 96).unwrap();
    let s = new_canvas(&gpu, 96, 96);
    let original_layer = menrva_engine::document::LayerId(current(&s));
    s.set_brush_size(0.19);
    s.set_brush_opacity(0.8);
    let snapshot = |session: &CanvasSession| {
        let mut guard = session.shared.lock();
        let st = &mut *guard;
        let (canvas, g) = (st.canvas.as_mut().unwrap(), st.gpu.as_ref().unwrap());
        canvas.render(g, &mut st.doc, None);
        let layer = st.doc.current();
        let visible = canvas.read_layer(g, layer).unwrap();
        let store = canvas.store(layer).expect("actual admitted bound age owner");
        assert_eq!(store.kind, menrva_gpu::STORE_OIL_BOUND);
        let binding = store.material.as_ref().unwrap().clone();
        let raw = store.planes.iter().map(|p| canvas.read_layer(g, *p).unwrap()).collect::<Vec<_>>();
        let owner = planes::Owner::new(layer.0, binding.revision(), extent, planes::PALETTE_LAYOUT).unwrap();
        let book = Book::decode_checked(owner, binding.cohorts().unwrap().bytes().unwrap(), &raw).unwrap();
        (visible, raw, binding, book)
    };
    let stroke = |session: &CanvasSession, from: (f32, f32), to: (f32, f32), time: f64| {
        let point = |i: u32| {
            let f = i as f32 / 12.;
            PenSample {
                x: from.0 + (to.0 - from.0) * f,
                y: from.1 + (to.1 - from.1) * f,
                pressure: 0.85,
                tilt: 0.45,
                orientation: 0.65,
                roll: 0.,
                time_ms: time + f64::from(i) * 5.,
            }
        };
        session.stroke_begin(PointerKind::Stylus, vec![point(0)]);
        session.stroke_predict(vec![PenSample { x: 90., y: 90., ..point(2) }]);
        session.stroke_add((1..12).map(point).collect());
        session.stroke_end(vec![point(12)]);
    };
    let base = WetSettings { drag: 0, leveling: 0, pickup: 0, ..WetSettings::default() };
    let first = CureSettings {
        formulation: Formulation { oil: OilFamily::LinseedLike, medium: Medium::VolatileBearing },
        depth: 1.0,
        initial_oxygen: 0.0,
        conditioning: 0.5,
    };
    assert!(s.set_bound_wet_material_settings(base, Some(palette.clone()), Some(first)));
    assert!(s.bound_wet_material_info().is_none(), "prepared palette is not yet an actual layer owner");
    assert_eq!(s.wet_prepared_palette().unwrap().id(), palette.id());
    stroke(&s, (25., 40.), (59., 40.), 100.);
    let a = snapshot(&s);
    let r = s.wet_material_receipt().expect("actual age material pen receipt");
    assert!(r.deposited > 0 && r.full_spectral);
    assert_eq!(r.palette, Some(palette.id()));
    assert_eq!(a.2.revision(), 1);
    assert_eq!(a.3.clock(), 0);
    assert_eq!(a.3.cohorts().len(), 1);
    assert_eq!(a.3.cohorts()[0].chemistry().formulation(), first.formulation);
    let id = a.3.fragments()[0].cohort();
    let m = a.3.custody();
    for i in 0..t::CHANNELS {
        assert_eq!(m.total()[i] + u64::from(r.returned_stock[i]), u64::from(r.source[i]));
    }
    assert!((82..96).all(|y| (82..96).all(|x| a.0[(y * 96 + x) * 4 + 3] == 0)));

    let scarce = oil_curing::Environment::new(20.0, 0.5, 0.0, 1.0).unwrap();
    // Actual pending native pen cannot be made older or saved as though it
    // had lifted. Cancellation leaves exact original owner.
    s.stroke_begin(
        PointerKind::Stylus,
        vec![PenSample { x: 41., y: 40., pressure: 0.8, tilt: 0., orientation: 0., roll: 0., time_ms: 200. }],
    );
    assert!(!s.advance_bound_wet_material(scarce, 800));
    assert!(!s.save_if_idle(text(&dir)).unwrap());
    s.stroke_cancel();
    assert_eq!(snapshot(&s), a);

    assert!(s.advance_bound_wet_material(scarce, 800));
    let b = snapshot(&s);
    assert_eq!(b.0, a.0);
    assert_eq!(b.1, a.1);
    assert_ne!(b.2, a.2);
    assert_eq!(b.2.revision(), 2);
    assert_eq!(b.3.clock(), 800);
    assert!(b.3.cohort(id).unwrap().chemistry().inventory().volatile_emitted > 0.0);
    assert_eq!(b.3.cohort(id).unwrap().network_q16(), 0);
    let er = s.wet_cohort_receipt().unwrap().advance.unwrap();
    assert_eq!(er.fixed_gain, [0; 5]);
    assert_eq!(er.dirty, None);
    assert!(s.undo().is_some());
    assert_eq!(snapshot(&s), a);
    assert!(s.redo().is_some());
    assert_eq!(snapshot(&s), b);
    assert!(s.advance_bound_wet_material(oil_curing::Environment::default(), 8 * 72));
    let c = snapshot(&s);
    assert_eq!(c.2.revision(), 3);
    assert_eq!(c.3.clock(), 800 + 8 * 72);
    assert!(c.3.custody().fixed.iter().sum::<u64>() > 0);
    assert_eq!(c.3.custody().total(), b.3.custody().total());
    assert_ne!(c.1, b.1);
    let cr = s.wet_material_receipt().unwrap();
    assert!(cr.fixed > 0 && cr.full_spectral && cr.palette == Some(palette.id()));

    let second = CureSettings {
        formulation: Formulation { oil: OilFamily::WalnutLike, medium: Medium::Neat },
        depth: 3.0,
        initial_oxygen: 0.75,
        conditioning: 0.5,
    };
    let mix = WetSettings { material: WetPigment::DeepBlue, pickup: t::ONE / 3, ..base };
    assert!(!s.set_bound_wet_material_settings(mix, Some(foreign.clone()), Some(second)));
    assert!(!s.set_bound_wet_material_settings(mix, None, None));
    assert!(!s.set_wet_material_settings(Some(base)));
    assert!(!s.apply_wet_setting_target(u16::MAX));
    assert_eq!(snapshot(&s), c);
    assert!(s.set_bound_wet_material_settings(mix, None, Some(second)));
    stroke(&s, (40., 24.), (40., 60.), 300.);
    let d = snapshot(&s);
    let r = s.wet_material_receipt().unwrap();
    assert!(r.picked > 0 && r.deposited > 0 && r.full_spectral);
    assert_eq!(d.2.revision(), 4);
    assert_eq!(d.3.cohorts().len(), 2);
    assert_eq!(*d.3.cohort(id).unwrap().chemistry(), *c.3.cohort(id).unwrap().chemistry());
    assert_eq!(d.3.cohorts()[1].born(), c.3.clock());
    assert_eq!(d.3.cohorts()[1].chemistry().ticks(), 0);
    assert_eq!(d.3.cohorts()[1].chemistry().formulation(), second.formulation);
    assert!(d.3.fragments().windows(2).any(|q| q[0].cell() == q[1].cell() && q[0].cohort() != q[1].cohort()));
    assert_eq!(d.3.custody().fixed, c.3.custody().fixed);
    for i in 0..5 {
        assert_eq!(
            d.3.custody().total()[i] + u64::from(r.returned_stock[i]),
            c.3.custody().total()[i] + u64::from(r.source[i])
        );
    }

    // Empty actual brush, real old contact; no fabricated new source, no
    // removal of fixed network. Returned lots must retain old cohort IDs.
    let pick = WetSettings { stroke_load: 0, deposit: 0, pickup: t::ONE, ..mix };
    assert!(s.set_bound_wet_material_settings(pick, None, Some(second)));
    stroke(&s, (34., 35.), (46., 45.), 400.);
    let e = snapshot(&s);
    let r = s.wet_material_receipt().unwrap();
    let rr = s.wet_cohort_receipt().unwrap();
    assert_eq!(e.2.revision(), 5);
    assert_eq!(r.introduced, 0);
    assert_eq!(r.deposited, 0);
    assert!(r.picked > 0);
    assert_eq!(e.3.custody().fixed, d.3.custody().fixed);
    assert!(rr.returned_lots.iter().any(|lot| lot.cohort == Some(id) && lot.stock.volume() > 0));
    assert!(rr.returned_lots.iter().all(|lot| lot.cohort.is_some()));
    assert!(e.2.cohorts().unwrap().bytes().unwrap().starts_with(b"PCOILCH2"));
    for i in 0..5 {
        assert_eq!(e.3.custody().total()[i] + u64::from(r.returned_stock[i]), d.3.custody().total()[i]);
    }
    assert!(s.undo().is_some());
    assert_eq!(snapshot(&s), d);
    assert!(s.redo().is_some());
    assert_eq!(snapshot(&s), e);
    assert!(s.save_if_idle(text(&dir)).unwrap());
    let bytes = std::fs::read(crate::layer_store::store_path(&dir, original_layer)).unwrap();
    let actual = crate::layer_store::decode(&bytes, (96, 96)).expect("actual PCSTORE3 typed cohort");
    assert_eq!(actual.material.as_ref(), Some(&e.2));
    assert_eq!(actual.planes, e.1);
    drop(s);
    // Independent portable native backup: the real saved, closed project
    // contains actual two-cohort materials, the current PCSTORE/3 and the
    // complete active native undo/redo carrier, not a flattened package.
    let backup_root = folder("native-backup-aged-actual");
    std::fs::create_dir_all(&backup_root).unwrap();
    let archive = backup_root.join("age.pcbak");
    let original_doc = std::fs::read(dir.join("artwork.json")).unwrap();
    let original_store = std::fs::read(crate::layer_store::store_path(&dir, original_layer)).unwrap();
    let receipt = crate::export_saved_native_backup(&dir, &archive, &|| false, &|_| {}).unwrap();
    assert!(receipt.files > 4 && receipt.bytes > 0);
    let archived = std::fs::read(&archive).unwrap();
    assert!(matches!(
        crate::export_saved_native_backup(&dir, &archive, &|| false, &|_| {}),
        Err(crate::NativeBackupError::Exists)
    ));
    assert_eq!(std::fs::read(&archive).unwrap(), archived);
    assert!(matches!(
        crate::export_saved_native_backup(&dir, &backup_root.join("cancelled.pcbak"), &|| true, &|_| {}),
        Err(crate::NativeBackupError::Cancelled)
    ));
    assert!(!backup_root.join("cancelled.pcbak").exists());
    let restored_root = backup_root.join("gallery");
    let gallery = crate::ArtworkStore::open(text(&restored_root));
    assert!(gallery.list(None).is_empty());
    let foreign = backup_root.join("foreign");
    std::fs::create_dir_all(&foreign).unwrap();
    std::fs::write(foreign.join("stack.json"), "{}").unwrap();
    assert!(gallery.restore_native_backup(&archive, Some(text(&foreign)), &|| false, &|_| {}).is_err());
    assert!(gallery.list(None).is_empty());
    let (restored, back) = gallery.restore_native_backup(&archive, None, &|| false, &|_| {}).unwrap();
    assert_eq!(back, receipt);
    assert_eq!(gallery.list(None).len(), 1);
    let restored = PathBuf::from(restored);
    assert_ne!(restored, dir);
    assert_eq!(std::fs::read(restored.join("artwork.json")).unwrap(), original_doc);
    assert_eq!(std::fs::read(crate::layer_store::store_path(&restored, original_layer)).unwrap(), original_store);
    {
        let recovered = opened(&restored, &gpu);
        assert_eq!(snapshot(&recovered), e);
        let status = recovered.material_custody_status();
        assert_eq!(status.kind, crate::material_status::MaterialOwnerKind::BoundAged);
        assert_eq!(status.revision, Some(5));
        assert_eq!(status.unavailable_layers, 0);
        assert!(!status.current_material_refused && !status.history_refused);
        assert!(recovered.take_material_recovery_notice().is_none());
        assert!(recovered.undo().is_some());
        assert_eq!(snapshot(&recovered), d);
        assert!(recovered.redo().is_some());
        assert_eq!(snapshot(&recovered), e);
        assert!(recovered.advance_bound_wet_material(oil_curing::Environment::default(), 8 * 12));
        let progress = snapshot(&recovered);
        assert_eq!(progress.3.clock(), e.3.clock() + 8 * 12);
        assert_eq!(progress.3.custody().total(), e.3.custody().total());
    }
    // Change one exact stored document body. CRC or SHA256 must reject it,
    // without exposing a partial new artwork or modifying the original.
    let damaged = backup_root.join("wrong.pcbak");
    let mut wrong = archived.clone();
    let pos = wrong.windows(original_doc.len()).position(|window| window == original_doc.as_slice()).unwrap();
    wrong[pos] ^= 1;
    std::fs::write(&damaged, wrong).unwrap();
    assert!(gallery.restore_native_backup(&damaged, None, &|| false, &|_| {}).is_err());
    assert_eq!(gallery.list(None).len(), 1);
    let escaping = backup_root.join("escaping.pcbak");
    let mut zip = menrva_engine::zip::ZipWriter::new();
    zip.add_aligned("../escape", &original_doc, 1);
    std::fs::write(&escaping, zip.finish()).unwrap();
    assert!(gallery.restore_native_backup(&escaping, None, &|| false, &|_| {}).is_err());
    assert!(!restored_root.join("escape").exists());
    assert_eq!(gallery.list(None).len(), 1);
    assert_eq!(std::fs::read(dir.join("artwork.json")).unwrap(), original_doc);
    assert_eq!(std::fs::read(crate::layer_store::store_path(&dir, original_layer)).unwrap(), original_store);
    drop(gallery);
    std::fs::remove_dir_all(&backup_root).unwrap();
    eprintln!(
        "NATIVE PORTABLE BACKUP EXECUTED: actual closed aged material, raw project bytes, CPU/GPU native history, no-overwrite, corrupt and foreign refusal."
    );
    let o = opened(&dir, &gpu);
    assert_eq!(snapshot(&o), e);
    let info = o.bound_wet_material_info().unwrap();
    assert_eq!(info.palette.id(), palette.id());
    assert!(info.aged);
    assert_eq!(info.revision, 5);
    assert_eq!(info.clock, c.3.clock());
    assert_eq!(info.cohorts, 2);
    assert_eq!(o.bound_wet_material_info().unwrap().revision, info.revision);
    assert!(o.wet_material_settings().is_none());
    assert!(o.undo().is_some());
    assert_eq!(snapshot(&o), d);
    assert!(o.redo().is_some());
    assert_eq!(snapshot(&o), e);
    assert!(o.advance_bound_wet_material(oil_curing::Environment::default(), 8 * 12));
    let f = snapshot(&o);
    assert_eq!(f.2.revision(), 6);
    assert_eq!(f.3.clock(), e.3.clock() + 8 * 12);
    assert_eq!(f.3.custody().total(), e.3.custody().total());
    assert_eq!(gpu.errors(), 0);
    drop(o);
    std::fs::remove_dir_all(&dir).unwrap();
    eprintln!(
        "BOUND AGED NATIVE EXECUTED: actual spectral pen, zero-O2 metadata-only time, oxidative fixed stock, independent new age, typed returned old lots, strict book/raw and history/reopen"
    );
}

#[test]
#[ignore = "requires actual native GPU and exact original CIE D65 / 1931 files via PROCRAFT_PIGMENT_D65_CSV and PROCRAFT_PIGMENT_CMF_CSV"]
fn actual_bound_aged_material_signed_flow_two_ages_leveling_and_both_native_carriers() {
    use crate::{
        PenSample, PointerKind,
        oil_curing::{Environment, Formulation, Medium, OilFamily},
        oil_curing_cohorts::{CohortId, Layer as Book, stroke::FlowReceipt},
        oil_transport as t, oil_transport_planes as planes,
        wet_material::{CureSettings, WetPigment, WetSettings},
    };
    // This explicitly selected native test must not pass by silently skipping.
    let gpu = gpu().expect("actual native material flow needs GPU");
    let [palette, foreign] = crate::oil_render::spectral_fixture_pair();
    let dir = folder("bound-aged-native-flow");
    let extent = planes::Extent::new(96, 96).unwrap();
    let s = new_canvas(&gpu, 96, 96);
    let original_layer = menrva_engine::document::LayerId(current(&s));
    s.set_brush_size(0.19);
    s.set_brush_opacity(0.8);
    let snapshot = |session: &CanvasSession| {
        let mut guard = session.shared.lock();
        let st = &mut *guard;
        let (canvas, g) = (st.canvas.as_mut().unwrap(), st.gpu.as_ref().unwrap());
        canvas.render(g, &mut st.doc, None);
        let layer = st.doc.current();
        let visible = canvas.read_layer(g, layer).unwrap();
        let store = canvas.store(layer).expect("actual admitted bound age owner");
        assert_eq!(store.kind, menrva_gpu::STORE_OIL_BOUND);
        let binding = store.material.as_ref().unwrap().clone();
        let raw = store.planes.iter().map(|p| canvas.read_layer(g, *p).unwrap()).collect::<Vec<_>>();
        let owner = planes::Owner::new(layer.0, binding.revision(), extent, planes::PALETTE_LAYOUT).unwrap();
        let book = Book::decode_checked(owner, binding.cohorts().unwrap().bytes().unwrap(), &raw).unwrap();
        (visible, raw, binding, book)
    };
    let stroke = |session: &CanvasSession, from: (f32, f32), to: (f32, f32), time: f64| {
        let point = |i: u32| {
            let f = i as f32 / 12.;
            PenSample {
                x: from.0 + (to.0 - from.0) * f,
                y: from.1 + (to.1 - from.1) * f,
                pressure: 0.85,
                tilt: 0.45,
                orientation: 0.65,
                roll: 0.,
                time_ms: time + f64::from(i) * 5.,
            }
        };
        session.stroke_begin(PointerKind::Stylus, vec![point(0)]);
        session.stroke_predict(vec![PenSample { x: 90., y: 90., ..point(2) }]);
        session.stroke_add((1..12).map(point).collect());
        session.stroke_end(vec![point(12)]);
    };
    let base = WetSettings { drag: 0, leveling: 0, pickup: 0, ..WetSettings::default() };
    let first = CureSettings {
        formulation: Formulation { oil: OilFamily::LinseedLike, medium: Medium::Neat },
        depth: 0.5,
        initial_oxygen: 1.0,
        conditioning: 0.5,
    };
    assert!(s.set_bound_wet_material_settings(base, Some(palette.clone()), Some(first)));
    stroke(&s, (25., 40.), (59., 40.), 100.);
    let initial = snapshot(&s);
    let old = initial.3.fragments()[0].cohort();
    assert!(s.wet_material_receipt().unwrap().deposited > 0);
    assert!(s.wet_cohort_receipt().unwrap().flow.is_none());
    assert!(s.advance_bound_wet_material(Environment::default(), 8 * 24));
    let aged = snapshot(&s);
    assert_eq!(aged.3.clock(), 8 * 24);
    assert!(aged.3.custody().fixed.iter().sum::<u64>() > 0);
    assert!(aged.3.custody().mobile.iter().sum::<u64>() > 0);
    assert!(s.wet_cohort_receipt().unwrap().flow.is_none());

    let second = CureSettings {
        formulation: Formulation { oil: OilFamily::WalnutLike, medium: Medium::VolatileBearing },
        depth: 2.0,
        initial_oxygen: 0.75,
        conditioning: 0.5,
    };
    let mix = WetSettings { material: WetPigment::DeepBlue, ..base };
    assert!(s.set_bound_wet_material_settings(mix, None, Some(second)));
    stroke(&s, (25., 40.), (59., 40.), 200.);
    let mixed = snapshot(&s);
    assert_eq!(mixed.2.revision(), 3);
    assert_eq!(mixed.3.cohorts().len(), 2);
    let young = mixed.3.fragments().iter().find(|f| f.cohort() != old).unwrap().cohort();
    assert_eq!(mixed.3.cohort(young).unwrap().born(), mixed.3.clock());
    assert_eq!(mixed.3.cohort(young).unwrap().chemistry().ticks(), 0);
    assert_eq!(mixed.3.cohort(old), aged.3.cohort(old));
    assert!(mixed.3.fragments().windows(2).any(|f| f[0].cell() == f[1].cell() && f[0].cohort() != f[1].cohort()));
    assert!(s.wet_cohort_receipt().unwrap().flow.is_none());

    // A mobile-unit moment changes exactly by the sum of the actual signed
    // face moves, once per channel and exact cohort. An unchanged owner,
    // inverted tangent, fake receipt, hidden source, loss of an age label,
    // or moved fixed network cannot satisfy these independently read checks.
    let moments = |b: &Book, id: CohortId| {
        let mut out = [[0i64; 2]; t::CHANNELS];
        for f in b.fragments().iter().filter(|f| f.cohort() == id) {
            let cell = f.cell();
            for (m, q) in out.iter_mut().zip(f.mobile()) {
                m[0] += i64::from(cell % 96) * i64::from(q);
                m[1] += i64::from(cell / 96) * i64::from(q);
            }
        }
        out
    };
    let fixed = |b: &Book| {
        b.fragments()
            .iter()
            .filter(|f| f.fixed() != [0; t::CHANNELS])
            .map(|f| (f.cell(), f.cohort(), f.fixed()))
            .collect::<Vec<_>>()
    };
    let witness = |before: &Book, after: &Book, flow: &FlowReceipt| {
        assert!(flow.moved > 0 && flow.edges > 0);
        assert_eq!(after.owner().revision(), before.owner().revision() + 1);
        assert_eq!(after.clock(), before.clock());
        assert_eq!(after.cohorts(), before.cohorts());
        assert_eq!(after.custody(), before.custody());
        assert_eq!(fixed(after), fixed(before));
        assert_eq!(flow.cohorts.len(), 2);
        for id in [old, young] {
            assert_eq!(before.cohort_custody(id), after.cohort_custody(id));
            let d = flow.cohorts.iter().find(|c| c.cohort == id).unwrap().directions;
            assert!(d.iter().flatten().copied().sum::<u64>() > 0, "both retained ages actually moved");
            let prior = moments(before, id);
            let next = moments(after, id);
            for i in 0..t::CHANNELS {
                assert_eq!(next[i][0] - prior[i][0], d[1][i] as i64 - d[3][i] as i64);
                assert_eq!(next[i][1] - prior[i][1], d[2][i] as i64 - d[0][i] as i64);
            }
        }
        assert_eq!(flow.moved, flow.directions.iter().flatten().copied().sum::<u64>());
    };
    let drag = WetSettings {
        stroke_load: 0,
        deposit: 0,
        pickup: 0,
        viscosity: 0,
        mobility: t::ONE,
        drag: t::ONE,
        leveling: 0,
        ..mix
    };
    assert!(!s.set_bound_wet_material_settings(drag, Some(foreign.clone()), Some(second)));
    assert!(!s.set_bound_wet_material_settings(drag, None, None));
    assert!(!s.set_wet_material_settings(Some(drag)));
    assert!(s.set_bound_wet_material_settings(drag, None, Some(second)));
    let p = PenSample { x: 42., y: 40., pressure: 0.85, tilt: 0., orientation: 0., roll: 0., time_ms: 280. };
    s.stroke_begin(PointerKind::Stylus, vec![p]);
    assert!(!s.set_bound_wet_material_settings(WetSettings { drag: 0, ..drag }, None, Some(second)));
    assert!(!s.advance_bound_wet_material(Environment::default(), 8));
    assert!(!s.save_if_idle(text(&dir)).unwrap());
    s.stroke_cancel();
    assert_eq!(snapshot(&s), mixed);

    stroke(&s, (25., 40.), (59., 40.), 300.);
    let east = snapshot(&s);
    let r = s.wet_material_receipt().unwrap();
    let ar = s.wet_cohort_receipt().unwrap();
    let f = ar.flow.unwrap();
    assert!(r.full_spectral && r.palette == Some(palette.id()));
    assert_eq!((r.introduced, r.returned, r.picked, r.deposited, r.fixed), (0, 0, 0, 0, 0));
    assert_eq!(r.moved, f.moved);
    assert!(f.signed[0] > 0);
    witness(&mixed.3, &east.3, &f);
    assert_ne!(east.1, mixed.1);
    assert_ne!(east.0, mixed.0);
    assert!((82..96).all(|y| (82..96).all(|x| east.0[(y * 96 + x) * 4 + 3] == 0)), "predictions did not move paint");
    let east_net = f.signed;
    assert!(s.undo().is_some());
    assert_eq!(snapshot(&s), mixed);
    assert!(s.redo().is_some());
    assert_eq!(snapshot(&s), east);
    assert!(s.undo().is_some());
    assert_eq!(snapshot(&s), mixed);
    assert!(s.set_bound_wet_material_settings(drag, None, Some(second)));
    stroke(&s, (59., 40.), (25., 40.), 400.);
    let west = snapshot(&s);
    let f = s.wet_cohort_receipt().unwrap().flow.unwrap();
    assert!(f.signed[0] < 0);
    assert_eq!(s.wet_material_receipt().unwrap().moved, f.moved);
    witness(&mixed.3, &west.3, &f);
    let west_net = f.signed;
    assert_ne!(west.1, east.1);
    assert!(s.undo().is_some());
    assert_eq!(snapshot(&s), mixed);

    // Disabled rates, empty brush: a real pen pass cannot push any stock.
    assert!(s.set_bound_wet_material_settings(WetSettings { drag: 0, ..drag }, None, Some(second)));
    stroke(&s, (25., 40.), (59., 40.), 500.);
    assert_eq!(snapshot(&s), mixed);
    // The new threshold applies to both original age-aware face drives. Maximum
    // cannot move or transfer an age with an empty brush; not even one history step.
    let steps = s.shared.lock().canvas.as_ref().unwrap().steps_made();
    let blocked = WetSettings { yield_threshold: t::ONE, leveling: t::ONE, ..drag };
    assert!(s.set_bound_wet_material_settings(blocked, None, Some(second)));
    stroke(&s, (25., 40.), (59., 40.), 600.);
    assert_eq!(snapshot(&s), mixed);
    assert_eq!(s.shared.lock().canvas.as_ref().unwrap().steps_made(), steps);
    assert!(s.set_bound_wet_material_settings(WetSettings { yield_threshold: t::ONE / 8, ..drag }, None, Some(second)));
    stroke(&s, (25., 40.), (59., 40.), 700.);
    let yielded = snapshot(&s);
    let flow = s.wet_cohort_receipt().unwrap().flow.unwrap();
    assert!(flow.signed[0] > 0);
    witness(&mixed.3, &yielded.3, &flow);
    assert_ne!(yielded.1, east.1);
    assert!(s.undo().is_some());
    assert_eq!(snapshot(&s), mixed);
    assert!(s.redo().is_some());
    assert_eq!(snapshot(&s), yielded);
    assert!(s.undo().is_some());
    assert_eq!(snapshot(&s), mixed);

    // Explicit leveling at stationary actual contact is not a forged tangent.
    let leveling = WetSettings { drag: 0, leveling: t::ONE, ..drag };
    assert!(s.set_bound_wet_material_settings(leveling, None, Some(second)));
    stroke(&s, (42., 40.), (42., 40.), 800.);
    let level = snapshot(&s);
    let f = s.wet_cohort_receipt().unwrap().flow.unwrap();
    assert_eq!(s.wet_material_receipt().unwrap().moved, f.moved);
    witness(&mixed.3, &level.3, &f);
    assert_ne!(level.1, mixed.1);
    let level_moved = f.moved;
    assert!(s.save_if_idle(text(&dir)).unwrap());
    let bytes = std::fs::read(crate::layer_store::store_path(&dir, original_layer)).unwrap();
    let persisted = crate::layer_store::decode(&bytes, (96, 96)).expect("actual PCSTORE3 age-flow successor");
    assert_eq!(persisted.material.as_ref(), Some(&level.2));
    assert_eq!(persisted.planes, level.1);
    drop(s);
    let o = opened(&dir, &gpu);
    assert_eq!(snapshot(&o), level);
    assert!(o.wet_material_settings().is_none());
    assert!(o.undo().is_some());
    assert_eq!(snapshot(&o), mixed);
    assert!(o.redo().is_some());
    assert_eq!(snapshot(&o), level);
    assert!(!o.apply_wet_setting_target(u16::MAX));
    assert!(o.set_bound_wet_material_settings(drag, None, Some(second)));
    stroke(&o, (25., 40.), (59., 40.), 900.);
    let reopened = snapshot(&o);
    let f = o.wet_cohort_receipt().unwrap().flow.unwrap();
    witness(&level.3, &reopened.3, &f);
    assert!(f.signed[0] > 0);
    assert_eq!(gpu.errors(), 0);
    drop(o);
    std::fs::remove_dir_all(&dir).unwrap();
    eprintln!(
        "AGE FLOW NATIVE: exact two retained age moments, east {east_net:?}, west {west_net:?}, stationary leveling {level_moved}; both carriers, fixed cells, unchanged chemistry and no new stock."
    );
}

#[test]
#[ignore = "requires native GPU and original CIE fixture"]
fn actual_existing_legacy_wet_paint_cannot_be_relabelled_spectral_or_aged() {
    use crate::{
        PenSample, PointerKind,
        wet_material::{CureSettings, WetSettings},
    };
    let Some(gpu) = gpu() else {
        eprintln!("SKIPPED LEGACY TO BOUND REFUSAL NATIVE");
        return;
    };
    let [palette, _] = crate::oil_render::spectral_fixture_pair();
    let s = new_canvas(&gpu, 64, 64);
    s.set_brush_size(0.19);
    s.set_brush_opacity(0.8);
    let settings = WetSettings::default();
    assert!(s.set_wet_material_settings(Some(settings)));
    let p = PenSample { x: 25., y: 25., pressure: 0.9, tilt: 0., orientation: 0., roll: 0., time_ms: 100. };
    s.stroke_begin(PointerKind::Stylus, vec![p]);
    s.stroke_add(vec![PenSample { x: 29., time_ms: 110., ..p }]);
    s.stroke_end(vec![PenSample { x: 35., time_ms: 120., ..p }]);
    assert!(s.wet_material_receipt().unwrap().deposited > 0);
    let actual = |s: &CanvasSession| {
        let mut g = s.shared.lock();
        let st = &mut *g;
        let layer = st.doc.current();
        let (c, gpu) = (st.canvas.as_mut().unwrap(), st.gpu.as_ref().unwrap());
        c.render(gpu, &mut st.doc, None);
        let store = c.store(layer).unwrap();
        assert_eq!(store.kind, menrva_gpu::STORE_OIL_MATERIAL);
        assert!(store.material.is_none());
        (
            c.read_layer(gpu, layer).unwrap(),
            store.planes.iter().map(|id| c.read_layer(gpu, *id).unwrap()).collect::<Vec<_>>(),
        )
    };
    let before = actual(&s);
    let bound = WetSettings { drag: 0, leveling: 0, ..settings };
    assert!(!s.set_bound_wet_material_settings(bound, Some(palette.clone()), None));
    assert!(!s.set_bound_wet_material_settings(bound, Some(palette), Some(CureSettings::default())));
    assert_eq!(actual(&s), before);
    assert!(s.bound_wet_material_info().is_none());
    assert_eq!(gpu.errors(), 0);
}

// Source-only native carrier proof, not a claim of physical paint prediction.
// Run explicitly with the exact original local CIE files as documented.
#[test]
#[ignore = "requires exact local published CIE D65 and 1931 CMF CSVs plus actual native GPU"]
fn actual_bound_spectral_material_pcstore3_history5_reopen_and_recovery() {
    use menrva_engine::{
        document::LayerId,
        geom::IRect,
        material_binding::{BlobKind, BlobRef, MaterialBinding},
    };
    let gpu = Gpu::headless().expect("actual native GPU required");
    let bytes = |key: &str| std::fs::read(std::env::var_os(key).expect("local CIE source path")).unwrap();
    let palette = crate::spectral_palette::Palette::authored_four(
        &bytes("PROCRAFT_PIGMENT_D65_CSV"),
        &bytes("PROCRAFT_PIGMENT_CMF_CSV"),
    )
    .unwrap();
    let p = BlobRef::from_body(BlobKind::Palette, palette.wire_arc()).unwrap();
    let a = MaterialBinding::new(1, p.clone(), None).unwrap();
    let b = MaterialBinding::new(2, p, None).unwrap();
    let dir = folder("bound-spectral-material-v3");
    let s = new_canvas(&gpu, 4, 4);
    let id = LayerId(current(&s));
    let actual = |s: &CanvasSession| {
        let mut guard = s.shared.lock();
        let st = &mut *guard;
        let (c, g) = (st.canvas.as_mut().unwrap(), st.gpu.as_ref().unwrap());
        c.render(g, &mut st.doc, None);
        let st = c.store(id).expect("bound store");
        assert_eq!(st.kind, menrva_gpu::STORE_OIL_BOUND);
        (
            c.read_layer(g, id).unwrap(),
            st.planes.iter().map(|p| c.read_layer(g, *p).unwrap()).collect::<Vec<_>>(),
            st.material.clone().unwrap(),
        )
    };
    let commit = |s: &CanvasSession, n: u8, b: &MaterialBinding| {
        let mut guard = s.shared.lock();
        let st = &mut *guard;
        let (c, g) = (st.canvas.as_mut().unwrap(), st.gpu.as_ref().unwrap());
        c.render(g, &mut st.doc, None);
        let mut raw = vec![[0, 0, 0, 255].repeat(16); 7];
        for q in raw[0].as_chunks_mut::<4>().0.iter_mut() {
            q[0] = n;
        }
        let vis = [n, 0, 0, 255].repeat(16);
        let cv = c.id();
        let rev = c.layer_version(id);
        assert!(
            c.commit_bound_oil_material_region(g, &st.doc, id, cv, rev, IRect::new(0, 0, 4, 4), &vis, &raw, b.clone())
                .unwrap()
        );
    };
    commit(&s, 5, &a);
    let first = actual(&s);
    commit(&s, 8, &b);
    let second = actual(&s);
    let status = s.material_custody_status();
    assert_eq!(status.kind, crate::material_status::MaterialOwnerKind::BoundSpectral);
    assert_eq!(status.revision, Some(2));
    assert!(s.take_material_recovery_notice().is_none());
    assert_ne!(first, second);
    assert!(s.undo().is_some());
    assert_eq!(actual(&s), first);
    assert!(s.redo().is_some());
    assert_eq!(actual(&s), second);
    assert!(s.save_if_idle(text(&dir)).unwrap());
    let path = crate::layer_store::store_path(&dir, id);
    let raw = std::fs::read(&path).unwrap();
    assert_eq!(&raw[..8], b"PCSTORE\0");
    assert_eq!(u32::from_le_bytes(raw[8..12].try_into().unwrap()), 3);
    let decoded = crate::layer_store::decode(&raw, (4, 4)).unwrap();
    assert_eq!(decoded.bound_owner, Some(id));
    assert_eq!(decoded.material, Some(b.clone()));
    assert_eq!(decoded.planes, second.1);
    let mut bad = raw.clone();
    bad[56] ^= 1; // first byte of independent full palette SHA
    assert!(crate::layer_store::decode(&bad, (4, 4)).is_none());
    let mut bad = raw.clone();
    bad.extend_from_slice(&[0]);
    assert!(crate::layer_store::decode(&bad, (4, 4)).is_none());
    assert!(
        crate::layer_store::encode(menrva_gpu::STORE_OIL_BOUND, (4, 4), decoded.layer_hash, &decoded.planes).is_err()
    );
    drop(s);
    let o = opened(&dir, &gpu);
    assert_eq!(actual(&o), second);
    assert!(o.undo().is_some());
    assert_eq!(actual(&o), first);
    assert!(o.redo().is_some());
    assert_eq!(actual(&o), second);
    drop(o);
    let bad = [0, 0, 0, 255].repeat(16);
    let (index_path, original, piece) =
        crate::project::history_file::corrupt_material_history_current_pixels_for_test(&dir, id, &bad);
    let recovered = opened(&dir, &gpu);
    assert_eq!(
        actual(&recovered),
        second,
        "coherent foreign visible history cannot replace current PNG or independent store"
    );
    assert!(recovered.undo().is_none());
    let status = recovered.material_custody_status();
    assert_eq!(status.kind, crate::material_status::MaterialOwnerKind::BoundSpectral);
    assert_eq!(status.revision, Some(2));
    assert!(status.history_refused && !status.current_material_refused);
    assert_eq!(
        recovered.take_material_recovery_notice(),
        Some(crate::material_status::MaterialRecoveryNotice { unavailable_layers: 0, history_refused: true })
    );
    assert!(recovered.take_material_recovery_notice().is_none());
    assert_eq!(recovered.material_custody_status(), status);
    drop(recovered);
    std::fs::write(index_path, original).unwrap();
    std::fs::remove_file(piece).unwrap();
    let indices = history_files(&dir, "index");
    assert_eq!(indices.len(), 1);
    let index = indices.iter().next().unwrap();
    let mut corrupt = std::fs::read(index).unwrap();
    assert!(
        corrupt.windows(palette.wire().len()).any(|w| w == palette.wire()),
        "canonical raw palette lives in actual history v5 index"
    );
    let at = corrupt.windows(palette.wire().len()).position(|w| w == palette.wire()).unwrap();
    corrupt[at + 16] ^= 1;
    // Recompute outer CRC so rejection discriminates the inner SHA/body.
    let len = corrupt.len();
    let crc = menrva_engine::zip::crc32(&corrupt[..len - 4]);
    corrupt[len - 4..].copy_from_slice(&crc.to_le_bytes());
    std::fs::write(index, corrupt).unwrap();
    let recovered = opened(&dir, &gpu);
    assert_eq!(actual(&recovered), second, "valid independent current PCSTORE survives corrupt history");
    assert!(recovered.undo().is_none(), "corrupt metadata history cannot partially attach");
    let status = recovered.material_custody_status();
    assert!(status.history_refused);
    assert_eq!(status.kind, crate::material_status::MaterialOwnerKind::BoundSpectral);
    assert!(recovered.take_material_recovery_notice().unwrap().history_refused);
    drop(recovered);
    // Now also refuse the genuine current material file, while preserving
    // the independently owned visible artwork. Mobile notice is separate
    // from the existing desktop warning, and the status persists after read.
    let mut bad_store = raw.clone();
    bad_store[56] ^= 1;
    std::fs::write(&path, bad_store).unwrap();
    let visible_only = opened(&dir, &gpu);
    {
        let mut guard = visible_only.shared.lock();
        let st = &mut *guard;
        let (c, g) = (st.canvas.as_mut().unwrap(), st.gpu.as_ref().unwrap());
        c.render(g, &mut st.doc, None);
        assert_eq!(c.read_layer(g, id).unwrap(), second.0);
        assert!(c.store(id).is_none());
    }
    let status = visible_only.material_custody_status();
    assert_eq!(status.kind, crate::material_status::MaterialOwnerKind::Ordinary);
    assert!(status.current_material_refused && status.history_refused);
    assert_eq!(status.unavailable_layers, 1);
    assert_eq!(
        visible_only.take_material_recovery_notice(),
        Some(crate::material_status::MaterialRecoveryNotice { unavailable_layers: 1, history_refused: true })
    );
    assert!(visible_only.take_material_recovery_notice().is_none());
    assert_eq!(visible_only.material_custody_status(), status);
    assert!(
        visible_only.take_wet_material_notice().is_some(),
        "mobile typed notice never consumes legacy desktop warning"
    );
    assert_eq!(gpu.errors(), 0);
    drop(visible_only);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
#[ignore = "requires actual native GPU and exact original CIE D65 / 1931 files via PROCRAFT_PIGMENT_D65_CSV and PROCRAFT_PIGMENT_CMF_CSV"]
fn actual_gallery_earlier_copy_preserves_original_and_typed_old_oil_history() {
    use crate::{
        PenSample, PointerKind,
        oil_curing::{Environment, Formulation, Medium, OilFamily},
        wet_material::{CureSettings, WetSettings},
    };
    let gpu = Gpu::headless().expect("actual native earlier-copy GPU required");
    let [palette, _] = crate::oil_render::spectral_fixture_pair();
    let root = folder("earlier-copy-native-actual");
    std::fs::create_dir_all(&root).unwrap();
    let gallery = crate::ArtworkStore::open(text(&root));
    let dir = PathBuf::from(gallery.new_folder(None));
    let id;
    let prior_first;
    let prior;
    let actual = |session: &CanvasSession| {
        let mut guard = session.shared.lock();
        let st = &mut *guard;
        let (canvas, g) = (st.canvas.as_mut().unwrap(), st.gpu.as_ref().unwrap());
        canvas.render(g, &mut st.doc, None);
        let layer = st.doc.current();
        let store = canvas.store(layer).expect("actual bound age store");
        (
            canvas.read_layer(g, layer).unwrap(),
            store.planes.iter().map(|p| canvas.read_layer(g, *p).unwrap()).collect::<Vec<_>>(),
            store.material.as_ref().unwrap().clone(),
        )
    };
    let env = Environment::new(20., 0.5, 0., 1.).unwrap();
    {
        let s = new_canvas(&gpu, 64, 64);
        id = menrva_engine::document::LayerId(current(&s));
        s.set_brush_size(0.19);
        s.set_brush_opacity(0.8);
        let settings = WetSettings { drag: 0, leveling: 0, pickup: 0, ..WetSettings::default() };
        let cure = CureSettings {
            formulation: Formulation { oil: OilFamily::LinseedLike, medium: Medium::VolatileBearing },
            depth: 1.0,
            initial_oxygen: 0.0,
            conditioning: 0.5,
        };
        assert!(s.set_bound_wet_material_settings(settings, Some(palette), Some(cure)));
        let point = |i: u32| PenSample {
            x: 12. + 2.5 * i as f32,
            y: 24.,
            pressure: 0.85,
            tilt: 0.45,
            orientation: 0.65,
            roll: 0.,
            time_ms: 100. + i as f64 * 5.,
        };
        s.stroke_begin(PointerKind::Stylus, vec![point(0)]);
        s.stroke_add((1..12).map(point).collect());
        s.stroke_end(vec![point(12)]);
        prior_first = actual(&s);
        assert_eq!(prior_first.2.revision(), 1);
        assert!(s.advance_bound_wet_material(env, 800));
        prior = actual(&s);
        assert_eq!(prior.2.revision(), 2);
        assert_eq!(prior.1, prior_first.1, "actual metadata-only earlier state");
        assert!(s.save_if_idle(text(&dir)).unwrap());
    }
    let old_document = std::fs::read(dir.join("artwork.json")).unwrap();
    let old_store = std::fs::read(crate::layer_store::store_path(&dir, id)).unwrap();
    let current;
    {
        let s = opened(&dir, &gpu);
        assert_eq!(actual(&s), prior);
        assert!(s.advance_bound_wet_material(env, 800));
        current = actual(&s);
        assert_eq!(current.2.revision(), 3);
        assert_ne!(current.2, prior.2);
        assert!(s.save_if_idle(text(&dir)).unwrap());
        // The source's actual native opening/session lease refuses offers
        // while a live editing owner is open, even though the bytes exist.
        assert!(gallery.earlier_copy_offer(text(&dir)).is_none());
    }
    let current_document = std::fs::read(dir.join("artwork.json")).unwrap();
    let current_store = std::fs::read(crate::layer_store::store_path(&dir, id)).unwrap();
    let kept = dir.join(crate::previous::FOLDER);
    let note = std::fs::read(kept.join("kept.txt")).unwrap();
    assert_ne!(current_document, old_document);
    assert_ne!(current_store, old_store);
    assert_eq!(std::fs::read(kept.join("artwork.json")).unwrap(), old_document);
    assert_eq!(std::fs::read(crate::layer_store::store_path(&kept, id)).unwrap(), old_store);
    assert!(!kept.join("history").exists(), "earlier document uses its original's immutable named history");
    let offer = gallery.earlier_copy_offer(text(&dir)).expect("exact earlier native material/history offer");
    assert!(offer.kept_ms > 0 && offer.files > 4 && offer.bytes > 0 && offer.identity.len() == 64);
    assert_eq!(offer, gallery.earlier_copy_offer(text(&dir)).unwrap());
    let mut stale = offer.clone();
    stale.identity.replace_range(0..1, if &offer.identity[0..1] == "a" { "b" } else { "a" });
    assert!(gallery.copy_earlier_version(text(&dir), stale).is_none());
    assert!(gallery.copy_earlier_version(text(&kept), offer.clone()).is_none(), "not a local visible artwork");
    assert_eq!(gallery.list(None).len(), 1);
    let missing = crate::layer_store::store_path(&kept, id);
    let hidden = missing.with_extension("fixture-missing");
    std::fs::rename(&missing, &hidden).unwrap();
    assert!(gallery.copy_earlier_version(text(&dir), offer.clone()).is_none());
    std::fs::rename(&hidden, &missing).unwrap();
    assert_eq!(gallery.list(None).len(), 1);
    {
        let s = opened(&dir, &gpu);
        assert!(gallery.copy_earlier_version(text(&dir), offer.clone()).is_none());
        assert_eq!(actual(&s), current);
    }
    let copy =
        PathBuf::from(gallery.copy_earlier_version(text(&dir), offer.clone()).expect("verified new earlier artwork"));
    assert_ne!(copy, dir);
    assert_eq!(copy.parent(), Some(root.as_path()));
    assert_eq!(gallery.list(None).len(), 2);
    assert_eq!(std::fs::read(copy.join("artwork.json")).unwrap(), old_document);
    assert_eq!(std::fs::read(crate::layer_store::store_path(&copy, id)).unwrap(), old_store);
    assert!(copy.join("history").is_dir() && !copy.join("previous").exists() && !copy.join("timelapse").exists());
    {
        let got = opened(&copy, &gpu);
        let status = got.material_custody_status();
        assert_eq!(status.kind, crate::material_status::MaterialOwnerKind::BoundAged);
        assert!(!status.current_material_refused && !status.history_refused);
        assert_eq!(actual(&got), prior);
        assert!(got.undo().is_some());
        assert_eq!(actual(&got), prior_first);
        assert!(got.redo().is_some());
        assert_eq!(actual(&got), prior);
    }
    assert_eq!(std::fs::read(dir.join("artwork.json")).unwrap(), current_document);
    assert_eq!(std::fs::read(crate::layer_store::store_path(&dir, id)).unwrap(), current_store);
    assert_eq!(std::fs::read(kept.join("artwork.json")).unwrap(), old_document);
    assert_eq!(std::fs::read(crate::layer_store::store_path(&kept, id)).unwrap(), old_store);
    assert_eq!(std::fs::read(kept.join("kept.txt")).unwrap(), note);
    assert_eq!(gallery.earlier_copy_offer(text(&dir)), Some(offer));
    assert_eq!(gallery.recover_lost_artworks(), 0);
    assert_eq!(gpu.errors(), 0);
    std::fs::remove_dir_all(root).unwrap();
    eprintln!(
        "EARLIER COPY NATIVE EXECUTED: exact earlier/current bound paint and shared history; private-copy publication, stale/open/missing/foreign refusal."
    );
}

#[test]
#[ignore = "requires exact local published CIE D65 and 1931 CMF CSVs plus actual native GPU"]
fn actual_bound_age_metadata_only_native_history_exact_revision_and_store() {
    use crate::{
        oil_curing::{Environment, Formulation, Medium, OilFamily},
        oil_curing_cohorts::Layer,
        oil_transport::Stock,
        oil_transport_planes as planes,
    };
    use menrva_engine::{
        document::LayerId,
        geom::IRect,
        material_binding::{BlobKind, BlobRef, MaterialBinding},
    };
    let gpu = Gpu::headless().expect("actual age/material GPU required");
    let bytes = |key: &str| std::fs::read(std::env::var_os(key).unwrap()).unwrap();
    let palette = crate::spectral_palette::Palette::authored_four(
        &bytes("PROCRAFT_PIGMENT_D65_CSV"),
        &bytes("PROCRAFT_PIGMENT_CMF_CSV"),
    )
    .unwrap();
    let p = BlobRef::from_body(BlobKind::Palette, palette.wire_arc()).unwrap();
    let dir = folder("bound-cohort-metadata-time");
    let s = new_canvas(&gpu, 16, 16);
    let id = LayerId(current(&s));
    let e = planes::Extent::new(16, 16).unwrap();
    let o = planes::Owner::new(id.0, 0, e, 1).unwrap();
    let empty = planes::empty_full(e);
    let mut ages = Layer::admit_empty(o, &empty).unwrap();
    let mut supply = ages
        .fresh_supply(
            Stock::new([1600, 0, 0, 0, 1600]).unwrap(),
            Formulation { oil: OilFamily::LinseedLike, medium: Medium::VolatileBearing },
            1.0,
            0.0,
            0.5,
        )
        .unwrap();
    ages.deposit(ages.owner(), &mut supply, 17, true, 3200).unwrap();
    let r = planes::Rect::new(e, 0, 0, 16, 16).unwrap();
    let raw = ages.projection(r).unwrap().into_planes();
    let mk = |ages: &Layer| {
        MaterialBinding::new(
            ages.owner().revision(),
            p.clone(),
            Some(BlobRef::from_body(BlobKind::Cohorts, ages.encode().into()).unwrap()),
        )
        .unwrap()
    };
    let actual = |s: &CanvasSession| {
        let mut guard = s.shared.lock();
        let st = &mut *guard;
        let (c, g) = (st.canvas.as_mut().unwrap(), st.gpu.as_ref().unwrap());
        c.render(g, &mut st.doc, None);
        let store = c.store(id).unwrap();
        (
            c.read_layer(g, id).unwrap(),
            store.planes.iter().map(|i| c.read_layer(g, *i).unwrap()).collect::<Vec<_>>(),
            store.material.clone().unwrap(),
        )
    };
    // A native carrier fixture; these visible bytes are not a spectral
    // painter prediction. Deposit and age book are the actual typed owners.
    let mut vis = vec![0u8; 16 * 16 * 4];
    vis[17 * 4..18 * 4].copy_from_slice(&[30, 20, 10, 255]);
    let commit = |s: &CanvasSession, b: &MaterialBinding| {
        let mut guard = s.shared.lock();
        let st = &mut *guard;
        let (c, g) = (st.canvas.as_mut().unwrap(), st.gpu.as_ref().unwrap());
        c.render(g, &mut st.doc, None);
        let cv = c.id();
        let rev = c.layer_version(id);
        assert!(
            c.commit_bound_oil_material_region(
                g,
                &st.doc,
                id,
                cv,
                rev,
                IRect::new(0, 0, 16, 16),
                &vis,
                &raw,
                b.clone()
            )
            .unwrap()
        );
    };
    let a = mk(&ages);
    assert_eq!(a.revision(), 1);
    commit(&s, &a);
    let first = actual(&s);
    ages.advance(ages.owner(), Environment::new(20., 0.5, 0., 1.).unwrap(), 800).unwrap();
    assert_eq!(ages.projection(r).unwrap().into_planes(), raw);
    assert_eq!(ages.cohorts()[0].network_q16(), 0);
    assert!(ages.cohorts()[0].chemistry().inventory().volatile_emitted > 0.);
    let b = mk(&ages);
    assert_eq!(b.revision(), 2);
    commit(&s, &b);
    let second = actual(&s);
    ages.advance(ages.owner(), Environment::new(20., 0.5, 0., 1.).unwrap(), 1).unwrap();
    assert_eq!(ages.projection(r).unwrap().into_planes(), raw);
    let c = mk(&ages);
    assert_eq!(c.revision(), 3);
    commit(&s, &c);
    let third = actual(&s);
    assert_eq!(first.0, second.0);
    assert_eq!(second.0, third.0);
    assert_eq!(first.1, second.1);
    assert_eq!(second.1, third.1);
    assert_ne!(first.2, second.2);
    assert_ne!(second.2, third.2);
    assert!(s.undo().is_some());
    assert_eq!(actual(&s), second);
    assert!(s.undo().is_some());
    assert_eq!(actual(&s), first);
    assert!(s.redo().is_some());
    assert_eq!(actual(&s), second);
    assert!(s.redo().is_some());
    assert_eq!(actual(&s), third);
    assert!(s.save_if_idle(text(&dir)).unwrap());
    let path = crate::layer_store::store_path(&dir, id);
    let receipt = std::fs::read(&path).unwrap();
    let opened_store = crate::layer_store::decode(&receipt, (16, 16)).unwrap();
    assert_eq!(opened_store.material, Some(c.clone()));
    // Independently canonical valid raw material, now physically at another
    // cell. A real age book for cell17 must not admit it under a new outer SHA.
    let mut moved = third.1.clone();
    for plane in &mut moved {
        for j in 0..4 {
            plane.swap(17 * 4 + j, 18 * 4 + j);
        }
    }
    assert!(menrva_gpu::valid_oil_material_planes(&moved, 16 * 16));
    assert!(crate::layer_store::encode_bound(id, (16, 16), opened_store.layer_hash, &moved, &c).is_err());
    let wrong = MaterialBinding::new(2, c.palette().clone(), c.cohorts().cloned()).unwrap();
    assert!(crate::layer_store::encode_bound(id, (16, 16), opened_store.layer_hash, &third.1, &wrong).is_err());
    assert!(
        crate::layer_store::encode_bound(LayerId(id.0 + 1), (16, 16), opened_store.layer_hash, &third.1, &c).is_err()
    );
    drop(s);
    let opened = opened(&dir, &gpu);
    assert_eq!(actual(&opened), third);
    assert!(opened.undo().is_some());
    assert_eq!(actual(&opened), second);
    assert!(opened.redo().is_some());
    assert_eq!(actual(&opened), third);
    drop(opened);
    crate::project::history_file::corrupt_bound_history_undo_revision_for_test(&dir, 2, 1);
    let recovered = crate::history_size_tests::opened(&dir, &gpu);
    assert_eq!(actual(&recovered), third, "independent current exact age state survives invalid older owner revision");
    let custody = recovered.material_custody_status();
    assert_eq!(custody.kind, crate::material_status::MaterialOwnerKind::BoundAged);
    assert_eq!(custody.revision, Some(3));
    assert!(custody.history_refused);
    assert_eq!(custody.unavailable_layers, 0);
    assert!(recovered.take_material_recovery_notice().unwrap().history_refused);
    assert!(recovered.undo().is_none(), "typed historical receipt rejects whole invalid timeline");
    assert_eq!(gpu.errors(), 0);
    drop(recovered);
    std::fs::remove_dir_all(dir).unwrap();
}
