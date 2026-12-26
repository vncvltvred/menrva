//! The undo history kept with an artwork (see `project/history_file.rs`): small, each save writing
//! only what is new of it, and every step back as it was after the artwork is opened again, whatever
//! was done, however a save ended and whatever version saved it.

use std::collections::BTreeSet;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::PoisonError;

use procraft_gpu::Gpu;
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

/// What a layer keeps for wet brushes between strokes (its store), dried by a step, comes back with it
/// after the artwork is opened again; and one the layer has still is kept once, with the layer.
#[test]
fn a_store_a_step_dried_comes_back_with_it() {
    use procraft_engine::document::LayerId;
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
        assert!(canvas.put_store(gpu, layer, procraft_gpu::STORE_LIT, &planes));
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
    use procraft_engine::{document::LayerId, geom::Vec2, stroke::Stamp};
    use procraft_gpu::{StrokeStyle,StrokeTool,TipKind};
    let Some(gpu)=gpu() else {eprintln!("SKIPPED OIL CARRIER");return};
    let dir=folder("oil-live-carrier");
    let s=new_canvas(&gpu,64,48);
    assert!(s.set_new_profile("Display P3".into()));
    assert!(s.change_profile("sRGB IEC61966-2.1".into()));
    let layer=LayerId(current(&s));
    let state=|session:&CanvasSession| {
        let mut guard=session.shared.lock();let st=&mut *guard;
        let (canvas,gpu)=(st.canvas.as_mut().unwrap(),st.gpu.as_ref().unwrap());
        canvas.render(gpu,&mut st.doc,None);
        let visible=canvas.read_layer(gpu,layer).unwrap();
        let planes=canvas.store(layer).map(|store|{
            assert_eq!(store.kind,procraft_gpu::STORE_OIL_RELIEF);
            store.planes.iter().map(|p|canvas.read_layer(gpu,*p).unwrap()).collect::<Vec<_>>()
        });
        (visible,planes)
    };
    let paint=|session:&CanvasSession,colour:[f32;3],amount:f32|{
        let mut guard=session.shared.lock();let st=&mut *guard;
        let (canvas,gpu)=(st.canvas.as_mut().unwrap(),st.gpu.as_ref().unwrap());
        let mut style=StrokeStyle::new(StrokeTool::Paint,colour,1.0);
        let tip=vec![255_u8;32*32];
        canvas.use_tip_set(gpu,&mut style,0xfa65,32,&[&tip],TipKind::Mask);
        assert!(canvas.begin_oil_relief(&st.doc,style));
        let mut dab=Stamp::round(Vec2::new(24.0,24.0),8.0,1.0);
        dab.alpha=0.7;
        assert!(canvas.add_oil_dabs(&[dab],amount,0.8));
        canvas.name_next_step("Oil deposit proof");
        canvas.end_stroke();canvas.render(gpu,&mut st.doc,None);
        canvas.mark_changed([layer]);
        assert!(!canvas.take_smudge_refused());
    };
    let blank=state(&s);
    paint(&s,[0.7,0.2,0.4],0.4);
    let first=state(&s);
    assert!(first.1.is_some());assert_ne!(first.0,blank.0);
    paint(&s,[0.3,0.4,0.7],0.8);
    let last=state(&s);
    assert_ne!(first,last);
    assert!(!s.change_profile("Display P3".to_owned()),"no reinterpretation while relief or its history exists");
    assert!(!s.set_new_profile("Display P3".to_owned()));
    assert!(s.save_if_idle(text(&dir)).unwrap());
    let store_file=crate::layer_store::store_path(&dir,layer);
    let bytes=std::fs::read(&store_file).unwrap();
    let decoded=crate::layer_store::decode(&bytes,(64,48)).unwrap();
    assert_eq!(decoded.kind,procraft_gpu::STORE_OIL_RELIEF);
    assert_eq!(Some(decoded.planes.clone()),last.1);
    let mut trailing=bytes.clone();trailing.push(0);
    assert!(crate::layer_store::decode(&trailing,(64,48)).is_none());
    let mut malformed=decoded.planes;
    let at=malformed[1].chunks_exact_mut(4).find(|q|q[3]>=8).unwrap();
    at[0]=0;
    let bytes=crate::layer_store::encode(procraft_gpu::STORE_OIL_RELIEF,(64,48),decoded.layer_hash,&malformed).unwrap();
    assert!(crate::layer_store::decode(&bytes,(64,48)).is_none(),"non-scalar premult amount");
    drop(s);
    let o=opened(&dir,&gpu);
    assert_eq!(state(&o),last);
    // Genuine checkpoint retained history including amount plane and visible halo.
    assert!(o.undo().is_some());
    assert_eq!(state(&o),first);
    assert!(o.undo().is_some());
    assert_eq!(state(&o),blank);
    assert!(!o.change_profile("Display P3".to_owned()),"redo still holds oil material");
    // Save while only redo owns the oil. A newly opened, not-yet-shown canvas
    // must not reinterpret those pixels even before its asynchronous history
    // carrier is installed in the GPU.
    assert!(o.save_if_idle(text(&dir)).unwrap());
    assert!(!store_file.exists(), "blank visible layer has no active material");
    let unshown = CanvasSession::open(text(&dir)).unwrap();
    assert!(unshown.shared.lock().history_reading.is_some());
    assert!(!unshown.set_new_profile("Display P3".to_owned()));
    assert!(!unshown.change_profile("Display P3".to_owned()));
    assert_eq!(unshown.profile(),o.profile());
    drop(unshown);
    assert!(o.redo().is_some());
    assert_eq!(state(&o),first);
    assert!(o.redo().is_some());
    assert_eq!(state(&o),last);
    assert!(o.undo().is_some());assert!(o.undo().is_some());
    assert_eq!(state(&o),blank);
    assert!(o.undo().is_some(),"ordinary older profile must still be retained");
    assert_eq!(o.profile(),"Display P3");
    assert!(o.redo().is_some());assert_eq!(o.profile(),"sRGB IEC61966-2.1");
    assert!(o.redo().is_some());assert!(o.redo().is_some());assert_eq!(state(&o),last);
    assert_eq!(gpu.errors(),0);
    eprintln!("LIVE OIL CARRIER EXECUTED: actual checkpoint, durable undo/redo and scalar/profile refusal");
    drop(o);
    std::fs::remove_dir_all(&dir).unwrap();
}

// Append to crates/core/src/history_kept_tests.rs.
#[test]
fn first_party_live_oil_actual_pen_path_pressure_preset_and_explicit_exit() {
    use crate::{PenSample,PointerKind,ToolKind,live_oil::OilReliefPreset};
    let Some(gpu)=gpu() else{eprintln!("SKIPPED FIRST PARTY LIVE OIL PEN");return};
    let s=new_canvas(&gpu,64,64);
    pick(&s,INK,9.0);
    s.set_brush_size(0.30);
    s.set_brush_opacity(0.6);
    s.set_color(0.7,0.3,0.4);
    let chosen=s.current_brush();
    let recipes=s.brush_library();
    let layer=procraft_engine::document::LayerId(current(&s));
    let actual=|s:&CanvasSession|{
        let mut guard=s.shared.lock();let st=&mut *guard;
        let (c,g)=(st.canvas.as_mut().unwrap(),st.gpu.as_ref().unwrap());
        c.render(g,&mut st.doc,None);
        let visible=c.read_layer(g,layer).unwrap();
        let planes=c.store(layer).map(|o|{
            assert_eq!(o.kind,procraft_gpu::STORE_OIL_RELIEF);
            o.planes.iter().map(|p|c.read_layer(g,*p).unwrap()).collect::<Vec<_>>()
        });
        (visible,planes)
    };
    let sample=|x:f32,y:f32,pressure:f32,time_ms:f64|PenSample{x,y,pressure,time_ms,tilt:0.0,orientation:0.0,roll:0.0};
    let tap=|x:f32,y:f32,p:f32,t:f64|{
        s.stroke_begin(PointerKind::Stylus,vec![sample(x,y,p,t)]);
        s.stroke_add(vec![sample(x+0.2,y,p,t+5.)]);
        s.stroke_end(vec![sample(x+0.3,y,p,t+10.)]);
    };
    let initial=actual(&s);
    assert_eq!(s.live_oil_preset(),None);
    assert!(s.set_live_oil_preset(Some(OilReliefPreset::Low)));
    assert_eq!(s.current_brush(),chosen);
    assert_eq!(s.brush_library(),recipes);
    assert_eq!(actual(&s),initial,"mode does not make paint");
    assert_eq!(s.live_oil_preset(),Some(OilReliefPreset::Low));
    let _=s.take_live_oil_notice();
    tap(16.,20.,0.20,10.);
    tap(46.,20.,0.90,30.);
    let low=actual(&s);
    let mask=low.1.as_ref().unwrap().get(1).unwrap();
    let maximum=|p:&[u8],x0:usize,x1:usize,y0:usize,y1:usize|{
        (y0..y1).flat_map(|y|(x0..x1).map(move|x|p[(y*64+x)*4])).max().unwrap()
    };
    let p_low=maximum(mask,5,27,8,31);
    let p_high=maximum(mask,35,58,8,31);
    assert!(p_high>p_low && p_low>0,"real native pen pressure {p_low} vs {p_high}");
    assert!(s.set_live_oil_preset(Some(OilReliefPreset::Ridge)));
    s.stroke_begin(PointerKind::Stylus,vec![sample(16.,46.,0.9,50.)]);
    s.stroke_predict(vec![sample(56.,58.,0.9,55.)]);
    s.stroke_add(vec![sample(16.2,46.,0.9,56.)]);
    s.stroke_end(vec![sample(16.3,46.,0.9,60.)]);
    let ridge=actual(&s);
    let amounts=ridge.1.as_ref().unwrap().get(1).unwrap();
    assert!(maximum(amounts,5,27,35,58)>p_high,"actual preset deposit stronger");
    assert_eq!(maximum(amounts,49,63,50,64),0,"prediction not persistent material");
    s.set_tool(ToolKind::Erase);
    tap(16.,46.,1.0,70.);
    assert_eq!(actual(&s),ridge,"unsupported tool cannot silently flatten");
    assert!(s.take_live_oil_notice().is_some_and(|(_,warning)|warning));
    s.set_tool(ToolKind::Paint);
    assert!(s.set_live_oil_preset(None));
    assert_eq!(actual(&s),ridge,"exit alone is not flatten");
    tap(16.,46.,0.9,90.);
    assert!(actual(&s).1.is_none(),"normal edit follows original flatten policy");
    assert!(s.undo().is_some());
    assert_eq!(actual(&s),ridge);
    assert_eq!(gpu.errors(),0);
    eprintln!("FIRST PARTY LIVE OIL PEN EXECUTED: actual user-path pressure, presets, prediction, refusal, exit and undo");
}


#[test]
fn actual_live_bristle_pen_footprints_and_prediction() {
    use crate::{PenSample,PointerKind,live_oil::OilReliefPreset};
    let Some(gpu)=gpu() else {eprintln!("SKIPPED ACTUAL BRISTLE PEN");return;};
    let s=new_canvas(&gpu,192,192);
    s.set_brush_size(0.23);
    s.set_brush_opacity(0.8);
    s.set_color(0.56,0.18,0.09);
    let layer=procraft_engine::document::LayerId(current(&s));
    let original_brush=s.current_brush();
    let actual=||{
        let mut guard=s.shared.lock();let st=&mut *guard;
        let (c,g)=(st.canvas.as_mut().unwrap(),st.gpu.as_ref().unwrap());
        c.render(g,&mut st.doc,None);
        let visible=c.read_layer(g,layer).unwrap();
        let planes=c.store(layer).map(|o|o.planes.iter().map(|p|c.read_layer(g,*p).unwrap()).collect::<Vec<_>>());
        (visible,planes)
    };
    let initial=actual();
    let tap=|p:OilReliefPreset, pressure:f32, tilt:f32, orientation:f32, predict:bool|{
        assert!(s.set_live_oil_preset(Some(p)));
        assert_eq!(s.current_brush(),original_brush);
        let sample=|x,y,time_ms|PenSample{x,y,pressure,tilt,orientation,roll:0.0,time_ms};
        s.stroke_begin(PointerKind::Stylus,vec![sample(88.,88.,10.)]);
        if predict{s.stroke_predict(vec![sample(170.,170.,12.)]);}
        s.stroke_add(vec![sample(88.4,88.,15.)]);
        s.stroke_end(vec![sample(88.8,88.,20.)]);
        let (visible,planes)=actual();
        let planes=planes.unwrap();
        assert_ne!(visible,initial.0);
        assert!(planes[1].chunks_exact(4).any(|p|p[0]>0),"actual material deposited");
        assert!((145..192).all(|y|(145..192).all(|x|planes[1][(y*192+x)*4]==0)),"prediction must not deposit");
        assert!(s.undo().is_some());
        assert_eq!(actual(),initial,"undo restores both visible and material owner");
        planes[1].clone()
    };
    let round=tap(OilReliefPreset::BristleRound,0.90,0.,0.7,false);
    let light=tap(OilReliefPreset::BristleRound,0.20,0.,0.7,false);
    let flat=tap(OilReliefPreset::BristleFlat,0.90,0.,0.7,false);
    let fan=tap(OilReliefPreset::BristleFan,0.90,0.,0.7,false);
    let leaned=tap(OilReliefPreset::BristleFlat,0.90,1.20,0.7,true);
    assert!(round.iter().max()>light.iter().max(),"actual gentle pressure remains nonzero, strong pressure increases deposit");
    assert_ne!(round,flat);assert_ne!(flat,fan);assert_ne!(round,fan);assert_ne!(flat,leaned);
    assert_eq!(gpu.errors(),0);
    eprintln!("LIVE BRISTLE NATIVE PEN EXECUTED: real material footprints for three layouts, pressure, lean, prediction and undo");
}

#[test]
fn actual_continuous_wet_material_pen_changes_native_raw_and_reopens(){
    use crate::{PenSample,PointerKind,wet_material::WetSettings,oil_transport_planes as planes};
    let Some(gpu)=gpu()else{eprintln!("SKIPPED CONTINUOUS WET MATERIAL NATIVE");return};
    let dir=folder("continuous-wet-native");
    let extent=planes::Extent::new(96,96).unwrap();
    let actual=|s:&CanvasSession|{
        let mut guard=s.shared.lock();let st=&mut *guard;
        let layer=st.doc.current();
        let (c,g)=(st.canvas.as_mut().unwrap(),st.gpu.as_ref().unwrap());
        c.render(g,&mut st.doc,None);
        let visible=c.read_layer(g,layer).unwrap();
        let raw=c.store(layer).map(|store|{
            assert_eq!(store.kind,procraft_gpu::STORE_OIL_MATERIAL);
            store.planes.iter().map(|p|c.read_layer(g,*p).unwrap()).collect::<Vec<_>>()
        });
        (visible,raw)
    };
    let paint=|s:&CanvasSession,enabled:bool,prediction:bool|{
        s.set_brush_size(0.19);s.set_brush_opacity(0.8);
        assert!(s.set_wet_material_settings(Some(WetSettings{continuous_contact:enabled,..WetSettings::default()})));
        let sample=|i:u32|PenSample{x:25.+i as f32*2.,y:40.,pressure:if i<5{0.20}else{0.85},
            time_ms:100.+f64::from(i)*8.,tilt:0.5,orientation:0.7,roll:0.};
        s.stroke_begin(PointerKind::Stylus,vec![sample(0)]);
        if prediction{s.stroke_predict(vec![PenSample{x:90.,y:90.,..sample(1)}]);}
        s.stroke_add((1..12).map(sample).collect());
        s.stroke_end(vec![sample(12)]);
        let r=s.wet_material_receipt().unwrap();
        assert!(r.deposited>0&&r.introduced>0);
        assert_eq!(r.continuous_dabs>0,enabled);
        let a=actual(s);
        let stock=planes::validate_full(extent,a.1.as_ref().unwrap()).unwrap();
        for i in 0..5{assert_eq!(stock.mobile[i]+stock.fixed[i]+u64::from(r.returned_stock[i]),u64::from(r.source[i]));}
        assert!((82..96).all(|y|(82..96).all(|x|a.0[(y*96+x)*4+3]==0)));
        // A genuine faint-pressure early mark is not lost to double pressure attenuation.
        assert!((30..50).any(|y|(20..29).any(|x|a.0[(y*96+x)*4+3]>0)));
        a
    };
    let cached=new_canvas(&gpu,96,96);
    let baseline=paint(&cached,false,false);
    drop(cached);
    let continuous=new_canvas(&gpu,96,96);
    let initial=actual(&continuous);
    let result=paint(&continuous,true,true);
    assert_ne!(result.1,baseline.1,"actual analytic mode changes native material distribution");
    assert!(continuous.undo().is_some());assert_eq!(actual(&continuous),initial);
    assert!(continuous.redo().is_some());assert_eq!(actual(&continuous),result);
    assert!(continuous.save_if_idle(text(&dir)).unwrap());
    drop(continuous);
    let opened=opened(&dir,&gpu);assert_eq!(actual(&opened),result);
    assert!(opened.undo().is_some());assert_eq!(actual(&opened),initial);
    assert!(opened.redo().is_some());assert_eq!(actual(&opened),result);
    drop(opened);
    let replay=new_canvas(&gpu,96,96);
    assert_eq!(paint(&replay,true,false),result,"prediction cannot alter committed contact journal");
    assert_eq!(gpu.errors(),0);
    std::fs::remove_dir_all(&dir).unwrap();
    eprintln!("CONTINUOUS WET NATIVE EXECUTED: actual cached / analytic pen, five-channel custody, replay, history and reopened material");
}

#[test]
fn actual_wet_material_native_pen_conservation_setting_save_undo_redo(){
    use crate::{PenSample,PointerKind,wet_material::{WetSettings,WetPigment},oil_transport_planes as planes,oil_curing};
    let Some(gpu)=gpu()else{eprintln!("SKIPPED WET MATERIAL NATIVE");return};
    let dir=folder("wet-material-native");
    let s=new_canvas(&gpu,96,96);
    s.set_brush_size(0.19);s.set_brush_opacity(0.8);
    let layer=procraft_engine::document::LayerId(current(&s));
    let extent=planes::Extent::new(96,96).unwrap();
    let actual=|s:&CanvasSession|{
        let mut guard=s.shared.lock();let st=&mut *guard;
        let (c,g)=(st.canvas.as_mut().unwrap(),st.gpu.as_ref().unwrap());
        c.render(g,&mut st.doc,None);
        let visible=c.read_layer(g,layer).unwrap();
        let data=c.store(layer).map(|store|{
            assert_eq!(store.kind,procraft_gpu::STORE_OIL_MATERIAL);
            store.planes.iter().map(|p|c.read_layer(g,*p).unwrap()).collect::<Vec<_>>()
        });
        (visible,data)
    };
    let initial=actual(&s);let old_brush=s.current_brush();
    let stroke=|session:&CanvasSession,from:(f32,f32),to:(f32,f32),time:f64|{
        let sample=|f:f32,t:f64|PenSample{x:from.0+(to.0-from.0)*f,y:from.1+(to.1-from.1)*f,time_ms:t,
            pressure:0.85,tilt:0.4,orientation:0.6,roll:0.0};
        session.stroke_begin(PointerKind::Stylus,vec![sample(0.,time)]);
        session.stroke_predict(vec![PenSample{x:90.,y:90.,..sample(0.5,time+10.)}]);
        session.stroke_add((1..12).map(|i|sample(i as f32/12.,time+f64::from(i)*4.)).collect());
        session.stroke_end(vec![sample(1.,time+48.)]);
    };
    assert!(s.set_wet_material_settings(Some(WetSettings::default())));
    assert_eq!(s.current_brush(),old_brush);
    let start=PenSample{x:25.,y:35.,pressure:0.9,tilt:0.,orientation:0.,roll:0.,time_ms:1.};
    s.stroke_begin(PointerKind::Stylus,vec![start]);
    assert!(!s.save_if_idle(text(&dir)).unwrap(),"pending actual wet pen is not idle");
    s.stroke_cancel();
    assert_eq!(actual(&s),initial,"cancelled touch is not a material operation");
    s.stroke_begin(PointerKind::Stylus,vec![start]);
    s.stroke_add(vec![PenSample{x:1.0e10,time_ms:2.,..start}]);
    s.stroke_end(vec![PenSample{time_ms:3.,..start}]);
    assert_eq!(actual(&s),initial,"unbounded finite input refuses the entire stroke");
    stroke(&s,(25.,40.),(59.,40.),100.);
    let a=actual(&s);assert_ne!(a.0,initial.0);
    let raw_a=a.1.as_ref().expect("actual new material stroke");
    let stock_a=planes::validate_full(extent,raw_a).unwrap();
    let receipt=s.wet_material_receipt().unwrap();
    assert!(receipt.deposited>0&&stock_a.mobile[0]>0);
    for i in 0..5 { assert_eq!(stock_a.mobile[i]+stock_a.fixed[i]+u64::from(receipt.returned_stock[i]),u64::from(receipt.source[i]));}
    assert!((82..96).all(|y|(82..96).all(|x|a.0[(y*96+x)*4+3]==0)),"prediction deposited nothing");
    assert!(s.set_wet_material_settings(Some(WetSettings{material:WetPigment::DeepBlue,..WetSettings::default()})));
    stroke(&s,(40.,24.),(40.,60.),200.);
    let b=actual(&s);assert_ne!(b,a);
    let stock_b=planes::validate_full(extent,b.1.as_ref().unwrap()).unwrap();
    let r=s.wet_material_receipt().unwrap();assert!(r.deposited>0&&r.picked>0&&stock_b.mobile[1]>0);
    for i in 0..5{assert_eq!(stock_b.mobile[i]+stock_b.fixed[i]+u64::from(r.returned_stock[i]),
        stock_a.mobile[i]+stock_a.fixed[i]+u64::from(r.source[i]));}
    assert!(s.undo().is_some());assert_eq!(actual(&s),a);
    assert!(s.redo().is_some());assert_eq!(actual(&s),b);
    let mut sample=oil_curing::Film::new(oil_curing::Formulation::default(),1.0,0.8,0.5).unwrap();
    sample.advance(oil_curing::Environment::default(),576).unwrap();
    let target=(sample.summary().average_network*65535.).floor()as u16;assert!(target>0);
    assert!(s.apply_wet_setting_target(target));
    let set=actual(&s);let stock_set=planes::validate_full(extent,set.1.as_ref().unwrap()).unwrap();
    for i in 0..5{assert_eq!(stock_set.mobile[i]+stock_set.fixed[i],stock_b.mobile[i]+stock_b.fixed[i]);}
    assert!(stock_set.fixed.iter().sum::<u64>()>0);
    assert!(s.apply_wet_setting_target(target));assert_eq!(actual(&s),set);
    // Repeat is idempotent: exactly one undo returns to the un-set state.
    assert!(s.undo().is_some());assert_eq!(actual(&s),b);
    assert!(s.redo().is_some());assert_eq!(actual(&s),set);
    assert!(!s.change_profile("Display P3".into()));
    assert!(s.save_if_idle(text(&dir)).unwrap());
    let bytes=std::fs::read(crate::layer_store::store_path(&dir,layer)).unwrap();
    let decoded=crate::layer_store::decode(&bytes,(96,96)).expect("strict v2 material PNG");
    assert_eq!(Some(decoded.planes),set.1);
    let mut corrupted=bytes.clone();corrupted[36]^=1;
    assert!(crate::layer_store::decode(&corrupted,(96,96)).is_none());
    let mut trailing=bytes.clone();trailing.push(0);
    assert!(crate::layer_store::decode(&trailing,(96,96)).is_none());
    drop(s);
    let o=opened(&dir,&gpu);
    assert_eq!(actual(&o),set);assert!(o.wet_material_settings().is_none());
    assert!(o.undo().is_some());assert_eq!(actual(&o),b);
    assert!(o.redo().is_some());assert_eq!(actual(&o),set);
    assert!(o.apply_wet_setting_target(u16::MAX));
    let fully=actual(&o);
    assert!(planes::validate_full(extent,fully.1.as_ref().unwrap()).unwrap().mobile.iter().all(|&n|n==0));
    assert!(o.set_wet_material_settings(Some(WetSettings{stroke_load:0,..WetSettings::default()})));
    stroke(&o,(25.,40.),(59.,40.),300.);
    assert_eq!(actual(&o),fully,"fixed film cannot be lifted by an empty brush");
    assert_eq!(gpu.errors(),0);
    eprintln!("WET MATERIAL NATIVE EXECUTED: actual pen, five-channel stock custody, model-derived setting, exact undo/redo and reopened v2 field");
    drop(o);std::fs::remove_dir_all(&dir).unwrap();
}
