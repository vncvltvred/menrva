//! Every artwork made stays in sight in the gallery: a new one is in it from the moment its first
//! save has written its document, whatever moment the app is ended at; what a run of the app that
//! ended left whole but hidden shows when the gallery next looks, with no Gallery Recovery; and the
//! order the person gave stays, the gallery and the home screen's widget reading it at once.

use std::fs;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, PoisonError};

use menrva_engine::document::Document;

use crate::project::cut_short;
use crate::storage::{FullDisk, simulated};
use crate::{ArtworkStore, CanvasSession, GalleryEntry};

/// A gallery folder of the test's own, empty.
fn root(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("procraft-kept-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    dir
}

fn open(root: &Path) -> Arc<ArtworkStore> {
    ArtworkStore::open(root.to_string_lossy().into_owned())
}

/// Canonical positive decimal from a process other than this test's.
fn ended_process_note() -> String {
    (if std::process::id() == 1 { 2u32 } else { 1u32 }).to_string()
}

/// The app started again a day and more later: the notes of what the run before was making (an
/// import, a copy) are a run's that has ended, held by none (see `gallery::sweep_imports`).
fn start_again(root: &Path) -> Arc<ArtworkStore> {
    fn note_ended(at: &Path, depth: u32) {
        for entry in fs::read_dir(at).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() && depth < 3 {
                note_ended(&path, depth + 1);
            } else if path.file_name().is_some_and(|n| n == "making.run" || n == "import.run")
                && fs::read_to_string(&path).is_ok_and(|run| run.trim_ascii() == std::process::id().to_string())
            {
                fs::write(&path, ended_process_note()).unwrap();
            }
        }
    }
    note_ended(root, 0);
    open_later(root)
}

/// The gallery opened a day and more from now, with no run of the app on but this one.
fn open_later(root: &Path) -> Arc<ArtworkStore> {
    let later = std::time::SystemTime::now() + std::time::Duration::from_secs(25 * 60 * 60);
    Arc::new(ArtworkStore::opened_at(root.to_path_buf(), later))
}

/// An artwork named `name` in `folder` (a stack's, or the gallery), as a save writes its document.
fn artwork(store: &ArtworkStore, name: &str, folder: Option<String>) -> String {
    let dir = store.new_folder(folder);
    let json = serde_json::json!({ "name": name, "document": { "width": 64, "height": 32 } });
    fs::write(Path::new(&dir).join("artwork.json"), json.to_string()).unwrap();
    dir
}

/// The gallery as it shows: artworks by name, stacks as `name[their artworks]`.
fn shown(store: &ArtworkStore, folder: Option<String>) -> Vec<String> {
    store
        .list(folder)
        .into_iter()
        .map(|e| match e {
            GalleryEntry::Artwork { artwork } => artwork.name,
            GalleryEntry::Stack { name, artworks, .. } => {
                format!("{name}[{}]", artworks.iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join(","))
            }
        })
        .collect()
}

/// Every artwork the gallery shows, those in stacks too, by name.
fn all_shown(store: &ArtworkStore) -> Vec<String> {
    let mut names: Vec<String> = store
        .list(None)
        .into_iter()
        .flat_map(|e| match e {
            GalleryEntry::Artwork { artwork } => vec![artwork.name],
            GalleryEntry::Stack { artworks, .. } => artworks.into_iter().map(|a| a.name).collect(),
        })
        .collect();
    names.sort();
    names
}

/// An artwork of three painted layers, named `name`, as a picture made into one is before it shows.
fn painted(name: &str, shade: u8) -> Arc<CanvasSession> {
    let (w, h) = (48, 32);
    let mut doc = Document::new(w, h);
    doc.add_layer();
    doc.add_layer();
    let pixels = doc
        .pixel_layer_ids()
        .enumerate()
        .map(|(k, id)| (id, vec![shade.wrapping_add(40 * k as u8); (w * h * 4) as usize]))
        .collect();
    CanvasSession::with_document(doc, name.to_owned(), pixels)
}

/// What the gallery came to after the app was ended at a step of a save.
#[derive(Debug)]
struct Ended {
    step: usize,
    shown: usize,
    recovered: u32,
}

/// Artworks made one after another, the last one's first save ended (the app stopped) after each
/// of its steps in turn, the app then started again: every artwork whose document was written is
/// in the gallery, whole, with no recovery; ended before that, nothing of it shows (or hides).
#[test]
fn artworks_made_with_the_app_ended_at_any_step_of_their_first_save_are_all_in_the_gallery() {
    const MADE: usize = 4;
    let mut runs: Vec<Ended> = Vec::new();
    for step in 0.. {
        let root = root(&format!("first-save-{step}"));
        let store = open(&root);
        for i in 0..MADE - 1 {
            painted(&format!("Made {i}"), 10 * i as u8).save(store.new_folder(None)).unwrap();
        }
        let last = store.new_folder(None);
        let session = painted("Last", 200);
        cut_short::after(Some(step));
        let ended = catch_unwind(AssertUnwindSafe(|| session.save(last.clone()))).is_err();
        cut_short::after(None);
        drop(session);
        let store = start_again(&root);
        let shown = all_shown(&store);
        if shown.len() == MADE {
            // whole: it opens with every layer it was saved with
            let opened = CanvasSession::open(last.clone()).unwrap();
            let layers: Vec<_> = opened.shared.lock().doc.pixel_layer_ids().collect();
            assert_eq!(layers.len(), 3, "step {step}");
            for id in layers {
                assert!(Path::new(&last).join("layers").join(format!("{}.png", id.0)).is_file(), "step {step}");
            }
        }
        let recovered = store.recover_lost_artworks();
        runs.push(Ended { step, shown: shown.len(), recovered });
        let _ = fs::remove_dir_all(&root);
        if !ended {
            break;
        }
    }
    // the steps: each file written beside its place (its three layers, its thumbnail, then its
    // document), then each put in place (the document last; with them the layers' thumbnails,
    // written side by side with no step of their own)
    let steps = runs.len() - 1;
    let document_written = 3 + 1;
    println!("a first save of {steps} steps, ended after each (artworks made: {MADE}):");
    for r in &runs {
        println!("  ended after step {:2}: {} in the gallery, {} found by recovery", r.step, r.shown, r.recovered);
    }
    assert!(steps >= 8, "a save of three layers, a thumbnail and its document: {steps} steps");
    for r in &runs {
        let made = if r.step >= document_written { MADE } else { MADE - 1 };
        assert_eq!((r.shown, r.recovered), (made, 0), "{r:?}");
    }
}

#[test]
fn interrupted_first_save_retry_keeps_newest_ordinal_and_exact_native_layer() {
    let _serial = simulated::ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
    simulated::fresh();
    let root = root("first-save-companion-retry");
    let gallery = root.join("gallery");
    let app = open(&gallery);
    let rgba_old = [255, 0, 0, 255].repeat(120);
    let rgba_new = [0, 0, 255, 255].repeat(120);
    // Real native saved documents and layer files from two distinct
    // complete revisions, with the same document geometry and layer ID.
    let seed = |folder: &str, name: &str, rgba: &[u8]| {
        let doc = Document::new(12, 10);
        let id = doc.current();
        let session = CanvasSession::with_document(doc, name.to_owned(), vec![(id, rgba.to_vec())]);
        let at = root.join(folder);
        session.save(at.to_string_lossy().into_owned()).unwrap();
        (id, fs::read(at.join("artwork.json")).unwrap(), fs::read(at.join(format!("layers/{}.png", id.0))).unwrap())
    };
    let (id, old_doc, old_png) = seed("older-source", "Older native revision", &rgba_old); // i18n: literal — native fixture
    let (new_id, new_doc, new_png) = seed("newer-source", "Newest native revision", &rgba_new); // i18n: literal — native fixture
    assert_eq!(id, new_id);
    assert_ne!(old_doc, new_doc);
    assert_ne!(old_png, new_png);
    let stage = |cut: &Path| {
        fs::create_dir_all(cut.join("layers")).unwrap();
        let old = cut.join(format!("layers/{}.png.2.tmp", id.0));
        let chosen = cut.join(format!("layers/{}.png.8.tmp", id.0));
        let final_layer = cut.join(format!("layers/{}.png", id.0));
        fs::write(&old, &old_png).unwrap();
        fs::write(cut.join("artwork.json.3.tmp"), &old_doc).unwrap();
        fs::write(&chosen, &new_png).unwrap();
        fs::write(cut.join("artwork.json.9.tmp"), &new_doc).unwrap();
        (old, chosen, final_layer)
    };
    let cut = PathBuf::from(app.new_folder(None));
    let (old, chosen, final_layer) = stage(&cut);
    let doc = cut.join("artwork.json");
    let order = gallery.join("order.txt");
    let original_order = b"unmodified-order\n";
    fs::write(&order, original_order).unwrap();

    // This is the actual new duplicate-member copy route. A partially
    // written private copy must not publish or consume either original.
    let disk = FullDisk::at(&cut, (new_png.len() / 2) as u64);
    assert!(app.list(None).is_empty());
    assert!(disk.refused() > 0);
    assert!(!doc.exists() && !final_layer.exists());
    assert_eq!(fs::read(&old).unwrap(), old_png);
    assert_eq!(fs::read(&chosen).unwrap(), new_png);
    assert_eq!(fs::read(&order).unwrap(), original_order);
    assert_eq!(fs::read_dir(cut.join("layers")).unwrap().count(), 2);
    drop(disk);
    simulated::fresh();

    // End the actual maintaining Gallery call after physical publication
    // of the newest layer, before its document. The original implementation
    // loses the chosen numeric filename here and next selects the old one.
    cut_short::after(Some(0));
    let ended = catch_unwind(AssertUnwindSafe(|| app.list(None))).is_err();
    cut_short::after(None);
    assert!(ended);
    assert!(!doc.exists() && cut.join(crate::gallery::UNSAVED).is_file());
    assert_eq!(fs::read(&final_layer).unwrap(), new_png);
    assert_eq!(fs::read(&chosen).unwrap(), new_png);
    assert_eq!(fs::read(&old).unwrap(), old_png);
    assert_eq!(fs::read(&order).unwrap(), original_order);
    // The recovery evidence is not an alias which a future process's
    // stage_beside may truncate through an otherwise published file.
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let (a, b) = (fs::metadata(&chosen).unwrap(), fs::metadata(&final_layer).unwrap());
        assert_ne!((a.dev(), a.ino()), (b.dev(), b.ino()));
    }
    #[cfg(windows)]
    assert!(same_file::Handle::from_path(&chosen).unwrap() != same_file::Handle::from_path(&final_layer).unwrap());

    drop(app);
    let app = open(&gallery);
    assert_eq!(all_shown(&app), ["Newest native revision"]);
    assert_eq!(fs::read(&doc).unwrap(), new_doc);
    assert_eq!(fs::read(&final_layer).unwrap(), new_png);
    assert_eq!(fs::read(&old).unwrap(), old_png, "older source evidence is not overwritten");
    assert!(!chosen.exists(), "only the exact selected source is retired after document publication");
    assert!(!cut.join(crate::gallery::UNSAVED).exists());
    let reopened = CanvasSession::open(cut.to_string_lossy().into_owned()).unwrap();
    assert!(reopened.prepare_offscreen());
    let pixels = reopened.canvas_thumbnail(12).unwrap();
    assert_eq!((pixels.width, pixels.height), (12, 10));
    assert_eq!(pixels.rgba, rgba_new, "actual reopened newer pixels, not the older stage");
    drop(reopened);

    // A historical interrupted rename may already have lost the newer
    // numeric name. The remaining older ordinal is no authority to replace
    // the differently colored final. Recovery must preserve both and
    // withhold artwork.json and the previous order until evidence is clear.
    let historical = PathBuf::from(app.new_folder(None));
    let (old, chosen, final_layer) = stage(&historical);
    fs::rename(&chosen, &final_layer).unwrap();
    fs::write(&order, original_order).unwrap();
    assert_eq!(all_shown(&app), ["Newest native revision"]);
    assert_eq!(app.recover_lost_artworks(), 0);
    assert!(!historical.join("artwork.json").exists());
    assert!(historical.join(crate::gallery::UNSAVED).is_file());
    assert_eq!(fs::read(&old).unwrap(), old_png);
    assert_eq!(fs::read(&final_layer).unwrap(), new_png);
    assert_eq!(fs::read(historical.join("artwork.json.9.tmp")).unwrap(), new_doc);
    assert_eq!(fs::read(&order).unwrap(), original_order);
    // A deliberately restored exact newer source receipt permits a fresh
    // retry, without replacing an already identical final member.
    fs::write(&chosen, &new_png).unwrap();
    assert_eq!(all_shown(&app), ["Newest native revision", "Newest native revision"]);
    assert_eq!(fs::read(historical.join("artwork.json")).unwrap(), new_doc);
    assert_eq!(fs::read(&final_layer).unwrap(), new_png);
    assert_eq!(fs::read(&old).unwrap(), old_png);
    assert!(!historical.join(crate::gallery::UNSAVED).exists());

    // If the process instead ends just after the document is published,
    // but before selected-evidence cleanup, reusing its old temp name can
    // never truncate the live saved layer. Exercise the actual storage
    // writer used by stage_beside on that isolated retained ordinal.
    let after_document = PathBuf::from(app.new_folder(None));
    let (old, chosen, final_layer) = stage(&after_document);
    cut_short::after(Some(1));
    let ended = catch_unwind(AssertUnwindSafe(|| app.list(None))).is_err();
    cut_short::after(None);
    assert!(ended);
    assert_eq!(fs::read(after_document.join("artwork.json")).unwrap(), new_doc);
    assert_eq!(fs::read(&chosen).unwrap(), new_png);
    crate::storage::write(&chosen, b"later staged bytes").unwrap(); // i18n: literal — fixture bytes
    assert_eq!(fs::read(&final_layer).unwrap(), new_png);
    assert_eq!(fs::read(&old).unwrap(), old_png);
    drop(app);
    let app = open(&gallery);
    assert_eq!(all_shown(&app), ["Newest native revision"; 3]);
    assert!(!after_document.join(crate::gallery::UNSAVED).exists());
    fs::remove_dir_all(root).unwrap();
}

/// A new artwork made into a stack that went meanwhile (its artworks taken out, so it was taken
/// away, while the app still had it open) goes in the gallery, not into a folder made again
/// without the stack's name file, out of sight.
#[test]
fn a_new_artwork_made_in_a_stack_gone_meanwhile_is_in_the_gallery() {
    let root = root("stack-gone");
    let store = open(&root);
    let mut made = 0;
    for round in 0..3 {
        let stack =
            store.stack(vec![artwork(&store, &format!("A{round}"), None), artwork(&store, &format!("B{round}"), None)]);
        made += 2;
        for e in store.list(Some(stack.clone())) {
            let GalleryEntry::Artwork { artwork } = e else { continue };
            store.move_entry(artwork.dir, 0, Some(store.root()));
        }
        // the gallery read again: the emptied stack goes
        store.list(None);
        assert!(!Path::new(&stack).exists());
        artwork(&store, &format!("New{round}"), Some(stack));
        made += 1;
    }
    let shown = all_shown(&store);
    let recovered = store.recover_lost_artworks();
    println!("artworks made: {made}, in the gallery: {}, found only by recovery: {recovered}", shown.len());
    assert_eq!((shown.len(), recovered), (made, 0), "{shown:?}");
    let _ = fs::remove_dir_all(&root);
}

/// A stack isn't taken away while it holds a folder: an artwork being made in it (its first save
/// not written yet), or one that can't be read (recovery's to mend). Taken away, the first would come
/// back without the stack's name file, hidden, and the second would be lost.
#[test]
fn a_stack_holding_an_artwork_being_made_or_damaged_is_kept() {
    let root = root("stack-kept");
    let store = open(&root);
    // a stack whose last artwork is taken out just as a new one is begun in it
    let stack = store.stack(vec![artwork(&store, "A", None), artwork(&store, "B", None)]);
    let begun = store.new_folder(Some(stack.clone()));
    for e in store.list(Some(stack.clone())) {
        let GalleryEntry::Artwork { artwork } = e else { continue };
        store.move_entry(artwork.dir, 0, Some(store.root()));
    }
    store.list(None);
    // its first save written (as a save makes its folder first)
    fs::create_dir_all(Path::new(&begun).join("layers")).unwrap();
    let json = serde_json::json!({ "name": "Begun", "document": { "width": 8, "height": 8 } });
    fs::write(Path::new(&begun).join("artwork.json"), json.to_string()).unwrap();
    let mut names = shown(&store, None);
    names.sort();
    assert_eq!(names, ["A", "B", "Stack[Begun]"]);

    // a stack left holding only an artwork whose file can't be read, a whole one beside it
    let other = store.stack(vec![artwork(&store, "C", None), artwork(&store, "Damaged", None)]);
    for e in store.list(Some(other.clone())) {
        let GalleryEntry::Artwork { artwork } = e else { continue };
        let file = Path::new(&artwork.dir).join("artwork.json");
        if artwork.name == "Damaged" {
            fs::write(Path::new(&artwork.dir).join("artwork.json.9.tmp"), fs::read(&file).unwrap()).unwrap();
            fs::write(&file, "{\"name\": \"Dam").unwrap();
        } else {
            store.move_entry(artwork.dir, 0, Some(store.root()));
        }
    }
    store.list(None);
    assert!(Path::new(&other).exists(), "a stack holding what can't be read yet is kept");
    assert_eq!(store.recover_lost_artworks(), 1);
    assert_eq!(all_shown(&store), ["A", "B", "Begun", "C", "Damaged"]);
    let _ = fs::remove_dir_all(&root);
}

/// A stack that lost its name file (an earlier version, or the storage full as it was made) shows
/// again as a stack the next time the gallery looks, where it was, its artworks in their order.
#[test]
fn a_stack_that_lost_its_name_file_shows_again_where_it_was() {
    let root = root("stack-named-again");
    let store = open(&root);
    let first = artwork(&store, "First", None);
    let stack = store.stack(vec![artwork(&store, "A", None), artwork(&store, "B", None), artwork(&store, "C", None)]);
    let last = artwork(&store, "Last", None);
    store.move_entry(first, 0, None);
    store.move_entry(stack.clone(), 1, None);
    store.move_entry(last, 2, None);
    let inside = shown(&store, Some(stack.clone()));
    let before = shown(&store, None);
    fs::remove_file(Path::new(&stack).join("stack.json")).unwrap();
    let after = shown(&store, None);
    println!("before: {before:?}\nafter its name file went: {after:?}");
    assert_eq!(after, before);
    assert_eq!(shown(&store, Some(stack)), inside);
    assert_eq!(store.recover_lost_artworks(), 0);
    let _ = fs::remove_dir_all(&root);
}

/// On a full disk, Stack, Duplicate and Gallery Recovery leave every artwork in sight: a stack whose
/// name file can't be written isn't made (its artworks would be moved out of sight), nor a copy.
#[test]
fn stacking_copying_and_recovering_on_a_full_disk_leave_every_artwork_in_sight() {
    let _one = simulated::ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
    simulated::fresh();
    let root = root("full-disk");
    let store = open(&root);
    let loose: Vec<String> = (0..4).map(|i| artwork(&store, &format!("Loose {i}"), None)).collect();
    let stack = store.stack(vec![artwork(&store, "In 0", None), artwork(&store, "In 1", None)]);
    // one hidden too deep for the gallery, for recovery to find
    let deep = artwork(&store, "Deep", Some(stack.clone()));
    let deeper = Path::new(&deep).join("inner");
    fs::rename(&deep, root.join("moved")).unwrap();
    fs::create_dir_all(&deeper).unwrap();
    fs::rename(root.join("moved"), &deeper).unwrap();
    let before = all_shown(&store);
    let made = before.len();

    let disk = FullDisk::at(&root, 0);
    store.stack(loose[..2].to_vec());
    let after_stack = all_shown(&store);
    store.duplicate(stack.clone());
    let after_copy = all_shown(&store);
    let recovered = store.recover_lost_artworks();
    let after_recovery = all_shown(&store);
    println!(
        "artworks in sight: {made} before, {} after Stack, {} after Duplicate, {} after recovery ({recovered} found); \
         {} writes refused",
        after_stack.len(),
        after_copy.len(),
        after_recovery.len(),
        disk.refused()
    );
    assert!(disk.refused() > 0);
    assert_eq!(after_stack, before);
    assert_eq!(after_copy, before);
    assert_eq!((after_recovery, recovered), (before.clone(), 0));

    // room again: each works
    disk.make_room(1 << 30);
    store.stack(loose[..2].to_vec());
    store.duplicate(stack);
    assert_eq!(store.recover_lost_artworks(), 1);
    assert_eq!(all_shown(&store).len(), made + 2 + 1);
    drop(disk);
    simulated::fresh();
    let _ = fs::remove_dir_all(&root);
}

/// A copy (Duplicate) the app is ended part way through is taken away when it next starts: never
/// half a stack in the gallery, nor artworks hidden for recovery to find; one ended once whole is
/// in the gallery whole.
#[test]
fn a_copy_ended_part_way_is_taken_away_and_one_ended_whole_is_kept() {
    let mut runs = Vec::new();
    for step in 0.. {
        let root = root(&format!("copy-{step}"));
        let store = open(&root);
        let stack =
            store.stack(vec![artwork(&store, "A", None), artwork(&store, "B", None), artwork(&store, "C", None)]);
        let single = artwork(&store, "Single", None);
        cut_short::after(Some(step));
        let ended = catch_unwind(AssertUnwindSafe(|| {
            store.duplicate(stack.clone());
            store.duplicate(single.clone());
        }))
        .is_err();
        cut_short::after(None);
        let store = start_again(&root);
        let mut names = shown(&store, None);
        names.sort();
        let recovered = store.recover_lost_artworks();
        runs.push((step, names.clone(), recovered));
        let _ = fs::remove_dir_all(&root);
        // the originals, and each copy whole or not at all
        assert!(names.contains(&"Single".to_owned()), "{names:?}");
        assert!(names.iter().filter(|n| n.starts_with("Stack[")).all(|n| n.matches(',').count() == 2), "{names:?}");
        assert!((1..=2).contains(&names.iter().filter(|n| n.starts_with("Stack[")).count()), "{names:?}");
        assert_eq!(recovered, 0, "step {step}: {names:?}");
        if !ended {
            assert_eq!(names.len(), 4, "{names:?}");
            break;
        }
    }
    for (step, names, _) in &runs {
        println!("ended after step {step}: {names:?}");
    }
    assert!(runs.len() >= 5);
}

/// The gallery and the home screen's widget (each its own store) reading the gallery at once,
/// with only the opened Gallery writing the order as new artworks come in:
/// the order the person gave stays.
#[test]
fn the_gallery_and_the_widget_reading_at_once_keep_the_order_the_person_gave() {
    const MINE: usize = 12;
    const NEW: usize = 40;
    let root = root("two-readers");
    let store = open(&root);
    let mine: Vec<String> = (0..MINE).map(|i| artwork(&store, &format!("Mine {i:02}"), None)).collect();
    // oldest first: the other way round from a new gallery's
    for (i, dir) in mine.iter().enumerate() {
        store.move_entry(dir.clone(), i as i64, None);
    }
    let given: Vec<String> = shown(&store, None);
    assert_eq!(given, (0..MINE).map(|i| format!("Mine {i:02}")).collect::<Vec<_>>());
    let stop = AtomicBool::new(false);
    let (missing, reads) = (AtomicUsize::new(0), AtomicUsize::new(0));
    std::thread::scope(|scope| {
        for _ in 0..3 {
            scope.spawn(|| {
                let widget = ArtworkStore::for_reading(root.to_string_lossy().into_owned());
                while !stop.load(Ordering::Relaxed) {
                    widget.list(None);
                    reads.fetch_add(1, Ordering::Relaxed);
                }
            });
        }
        scope.spawn(|| {
            while !stop.load(Ordering::Relaxed) {
                if !root.join("order.txt").is_file() {
                    missing.fetch_add(1, Ordering::Relaxed);
                }
            }
        });
        for i in 0..NEW {
            artwork(&store, &format!("New {i:02}"), None);
            store.list(None);
        }
        stop.store(true, Ordering::Relaxed);
    });
    let after: Vec<String> = shown(&store, None).into_iter().filter(|n| n.starts_with("Mine")).collect();
    let in_sight = all_shown(&store).len();
    println!(
        "{NEW} artworks made while 3 widgets read the gallery {} times: order file gone {} times, the given order {}",
        reads.load(Ordering::Relaxed),
        missing.load(Ordering::Relaxed),
        if after == given { "kept" } else { "lost" }
    );
    assert_eq!(in_sight, MINE + NEW);
    assert_eq!(missing.load(Ordering::Relaxed), 0);
    assert_eq!(after, given);
    let _ = fs::remove_dir_all(&root);
}

// An outside process may move a stack and create an unrelated stack at exactly its old path.
#[cfg(unix)]
#[test]
fn stale_order_inventory_cannot_write_into_a_replacement_stack() {
    let root = root("order-replacement-identity");
    let store = open(&root);
    let a = artwork(&store, "A", None);
    let b = artwork(&store, "B", None);
    let c = artwork(&store, "C", None);
    let stack = PathBuf::from(store.stack(vec![a, b, c]));
    let stale = stack.join("order.txt");
    // Force a genuine pending reconciliation, so failure to write is meaningful.
    fs::write(&stale, "stale-name\n").unwrap();
    let old_bytes = fs::read(&stale).unwrap();
    let aside = root.with_extension("order-held");
    let _ = fs::remove_dir_all(&aside);
    let replacing = stack.clone();
    let moved = aside.clone();
    let foreign_order = b"D\nB\nA\n";
    crate::gallery::listing_hook::after_inventory(
        &stack,
        move || {
            fs::rename(&replacing, &moved).unwrap();
            fs::create_dir(&replacing).unwrap();
            fs::write(replacing.join("stack.json"), "{\"name\":\"Replacement\"}").unwrap();
            for n in ["D", "B", "A"] {
                fs::create_dir(replacing.join(n)).unwrap();
            }
            fs::write(replacing.join("order.txt"), foreign_order).unwrap();
        },
        || {
            store.list(Some(stack.to_string_lossy().into_owned()));
        },
    );
    assert_eq!(fs::read(aside.join("order.txt")).unwrap(), old_bytes);
    assert_eq!(fs::read(stack.join("order.txt")).unwrap(), foreign_order);
    assert!(stack.join("D").is_dir() && !stack.join("C").exists());
    assert_eq!(
        fs::read_dir(&aside).unwrap().filter_map(Result::ok).filter(|e| e.file_type().unwrap().is_dir()).count(),
        3
    );
    let _ = fs::remove_dir_all(&root);
    let _ = fs::remove_dir_all(&aside);
}

#[cfg(unix)]
#[test]
fn staged_order_cleanup_stays_with_the_original_directory() {
    let root = root("order-stage-identity");
    let store = open(&root);
    let (a, b) = (artwork(&store, "A", None), artwork(&store, "B", None));
    let stack = PathBuf::from(store.stack(vec![a, b]));
    fs::write(stack.join("order.txt"), "old-missing\n").unwrap();
    let aside = root.with_extension("order-stage-held");
    let _ = fs::remove_dir_all(&aside);
    let target = stack.clone();
    let moved = aside.clone();
    crate::gallery::listing_hook::after_order_stage(
        &stack,
        move || {
            fs::rename(&target, &moved).unwrap();
            fs::create_dir(&target).unwrap();
            fs::write(target.join("stack.json"), "{\"name\":\"Foreign\"}").unwrap();
            fs::write(target.join("order.txt"), "foreign\n").unwrap();
            fs::write(target.join("foreign.bin"), b"keep").unwrap();
        },
        || {
            store.list(Some(stack.to_string_lossy().into_owned()));
        },
    );
    assert_eq!(fs::read_to_string(aside.join("order.txt")).unwrap(), "old-missing\n");
    assert_eq!(fs::read_to_string(stack.join("order.txt")).unwrap(), "foreign\n");
    assert_eq!(fs::read(stack.join("foreign.bin")).unwrap(), b"keep");
    assert!(
        fs::read_dir(&aside)
            .unwrap()
            .filter_map(Result::ok)
            .all(|e| !e.file_name().to_string_lossy().starts_with(".order-"))
    );
    let _ = fs::remove_dir_all(&root);
    let _ = fs::remove_dir_all(&aside);
}

#[test]
fn interrupted_order_inventory_and_newer_manual_order_are_not_overwritten() {
    let root = root("order-interrupted-identity");
    let store = open(&root);
    let (a, b, c) = (artwork(&store, "A", None), artwork(&store, "B", None), artwork(&store, "C", None));
    let name = |p: &str| Path::new(p).file_name().unwrap().to_string_lossy().into_owned();
    let initial = format!("{}\n{}\nold-missing\n", name(&a), name(&b));
    fs::write(root.join("order.txt"), &initial).unwrap();
    crate::gallery::listing_hook::with_missing(&root, Path::new(&b).file_name().unwrap(), || {
        store.list(None);
        store.move_entry(a.clone(), 0, None);
        assert!(store.stack(vec![a.clone(), c.clone()]).is_empty());
    });
    assert_eq!(fs::read_to_string(root.join("order.txt")).unwrap(), initial);
    assert!(Path::new(&a).is_dir() && Path::new(&b).is_dir() && Path::new(&c).is_dir());
    let newer = format!("{}\n{}\n{}\n", name(&c), name(&b), name(&a));
    let path = root.join("order.txt");
    let expected = newer.clone();
    crate::gallery::listing_hook::after_inventory(
        &root,
        move || fs::write(path, newer).unwrap(),
        || {
            store.list(None);
        },
    );
    assert_eq!(fs::read_to_string(root.join("order.txt")).unwrap(), expected);
    assert_eq!(shown(&store, None), ["C", "B", "A"]);
    let _ = fs::remove_dir_all(&root);
}

/// Every file under `dir` with its bytes, by its path there: to tell a folder was left as it was.
fn files_in(dir: &Path) -> Vec<(String, Vec<u8>)> {
    fn walk(at: &Path, from: &Path, out: &mut Vec<(String, Vec<u8>)>) {
        for entry in fs::read_dir(at).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, from, out);
            } else {
                out.push((path.strip_prefix(from).unwrap().to_string_lossy().into_owned(), fs::read(&path).unwrap()));
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, dir, &mut out);
    out.sort();
    out
}

/// The folder of the artwork named `name` the gallery shows, in it or in its stacks.
fn shown_dir(store: &ArtworkStore, name: &str) -> String {
    store
        .list(None)
        .into_iter()
        .flat_map(|e| match e {
            GalleryEntry::Artwork { artwork } => vec![artwork],
            GalleryEntry::Stack { artworks, .. } => artworks,
        })
        .find(|a| a.name == name)
        .map(|a| a.dir)
        .unwrap()
}

/// A gallery made by this version, then opened by an earlier one and worked in there, then by this
/// one again (a test build put back for an older one, and back): every whole artwork is in sight,
/// and what this version can't read is kept as it is, listed and told once.
///
/// - Whole artworks noted as being made (a copy or import whose note stayed: something held it a
///   moment, or the app ended just then; the earlier version knows no notes, shows them and saves
///   them) are kept, their notes gone. They were taken away as half made imports: 3 of 8 lost.
/// - The earlier version's own leavings are taken in: its order (names it never had, without the
///   newer ones), a document saved without what it doesn't know, and a save of its own cut short
///   (its document left beside its place under its own name).
/// - Imports this version's ended run left half made (no document: written last) still go.
/// - An artwork a later version saved in a way this one can't read, and one whose document is
///   damaged with no whole copy beside it, stay byte for byte as they were, through Gallery Recovery
///   too; [`ArtworkStore::unreadable`] lists them and the gallery tells of them once (not again in
///   this run nor the next), and again only when another can't be read.
#[test]
fn a_gallery_an_earlier_version_worked_in_keeps_every_artwork_and_tells_what_it_cant_read_once() {
    let root = root("earlier-version");
    let store = open(&root);
    // made here: five artworks, and three more in a stack
    for i in 0..5u8 {
        painted(&format!("Loose {i}"), 20 * i).save(store.new_folder(None)).unwrap();
    }
    let inside: Vec<String> = (0..3u8)
        .map(|i| {
            let dir = store.new_folder(None);
            painted(&format!("In {i}"), 100 + 20 * i).save(dir.clone()).unwrap();
            dir
        })
        .collect();
    let stack = store.stack(inside);
    let made = all_shown(&store);
    assert_eq!(made.len(), 8);

    // whole artworks whose notes stayed, from a run that has ended: this version's, and one an
    // earlier version's copy left under the name it gives its notes
    let noted: Vec<String> = ["Loose 0", "Loose 1", "In 1"].iter().map(|n| shown_dir(&store, n)).collect();
    for (dir, note) in noted.iter().zip(["making.run", "import.run", "making.run"]) {
        fs::write(Path::new(dir).join(note), ended_process_note()).unwrap();
    }
    // the earlier version worked in it: its document without what it doesn't know, its order, and a
    // save of its own cut short with only its document beside its place
    let loose0 = Path::new(&noted[0]).join("artwork.json");
    let mut json: serde_json::Value = serde_json::from_slice(&fs::read(&loose0).unwrap()).unwrap();
    json.as_object_mut().unwrap().remove("changes");
    fs::write(&loose0, json.to_string()).unwrap();
    fs::write(root.join("order.txt"), "gone-long-ago\nfrom-another-build\n").unwrap();
    let loose2 = PathBuf::from(shown_dir(&store, "Loose 2"));
    fs::rename(loose2.join("artwork.json"), loose2.join("artwork.7.tmp")).unwrap();
    // imports this version's ended run left half made: layers, no document
    let half: Vec<PathBuf> = ["making.run", "import.run"]
        .iter()
        .map(|note| {
            let dir = PathBuf::from(store.new_folder(None));
            fs::create_dir_all(dir.join("layers")).unwrap();
            fs::write(dir.join("layers").join("1.png"), [1u8, 2, 3]).unwrap();
            fs::write(dir.join(note), ended_process_note()).unwrap();
            dir
        })
        .collect();
    // a later version's artwork, and a damaged one in the stack
    let later = PathBuf::from(store.new_folder(None));
    fs::create_dir_all(later.join("layers")).unwrap();
    fs::write(later.join("artwork.json"), r#"{"format":9,"name":"Later","pages":[{"layers":[1]}]}"#).unwrap();
    fs::write(later.join("layers").join("1.png"), [9u8; 64]).unwrap();
    fs::write(later.join("thumbnail.png"), [7u8; 32]).unwrap();
    let damaged = PathBuf::from(shown_dir(&store, "In 2"));
    let whole_document = fs::read(damaged.join("artwork.json")).unwrap();
    fs::write(damaged.join("artwork.json"), &whole_document[..whole_document.len() / 2]).unwrap();
    let kept_as_it_was = [(later.clone(), files_in(&later)), (damaged.clone(), files_in(&damaged))];

    // this version again, a day and more later
    let store = open_later(&root);
    let shown_after = all_shown(&store);
    let noted_left =
        noted.iter().filter(|d| ["making.run", "import.run"].iter().any(|n| Path::new(d).join(n).exists())).count();
    let half_left = half.iter().filter(|d| d.exists()).count();
    let unreadable = store.unreadable();
    let first = store.take_unreadable_said();
    let second = store.take_unreadable_said();
    let next_run = open(&root).take_unreadable_said();
    let recovered = store.recover_lost_artworks();
    println!(
        "made 8 (3 in a stack), 3 of them noted, 2 imports half made, 2 this version can't read: \
         {} in sight, {noted_left} notes left, {half_left} half made left, {} listed as unreadable, \
         {recovered} found by recovery; told: {first:?}, then {second:?}, next run {next_run:?}",
        shown_after.len(),
        unreadable.len(),
    );
    let mut wanted: Vec<String> = made.iter().filter(|n| *n != "In 2").cloned().collect();
    wanted.sort();
    assert_eq!(shown_after, wanted, "every whole artwork in sight");
    assert_eq!((noted_left, half_left, recovered), (0, 0, 0));
    let mut listed: Vec<PathBuf> = unreadable.iter().map(PathBuf::from).collect();
    listed.sort();
    let mut expected = vec![later.clone(), damaged.clone()];
    expected.sort();
    assert_eq!(listed, expected);
    let said = first.expect("told once");
    assert!(said.starts_with("2 artworks can't be read") && said.contains(&root.display().to_string()), "{said}");
    assert_eq!((second, next_run), (None, None));
    for (dir, files) in &kept_as_it_was {
        assert_eq!(&files_in(dir), files, "{} kept as it was", dir.display());
    }
    // each artwork in sight opens with its layers, the earlier version's too
    for name in &wanted {
        let s = CanvasSession::open(shown_dir(&store, name)).unwrap();
        assert_eq!(s.shared.lock().doc.pixel_layer_ids().count(), 3, "{name}");
    }
    assert!(Path::new(&stack).join("stack.json").is_file());

    // the damaged one mended by hand: in sight, nothing more told; another damaged: told again
    fs::write(damaged.join("artwork.json"), &whole_document).unwrap();
    assert_eq!(all_shown(&store).len(), 8);
    assert_eq!((store.unreadable().len(), store.take_unreadable_said()), (1, None));
    let loose4 = PathBuf::from(shown_dir(&store, "Loose 4"));
    fs::write(loose4.join("artwork.json"), "{\"name\": \"Loo").unwrap();
    let again = store.take_unreadable_said().expect("another one told");
    assert!(again.starts_with("2 artworks can't be read"), "{again}");
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn expired_import_sweep_preserves_unrecognized_journals_and_mixed_owners() {
    let root = root("unknown-import-journal");
    let store = open(&root);
    let partial = |note: &str, content: &[u8]| {
        let dir = PathBuf::from(store.new_folder(None));
        fs::create_dir_all(dir.join("layers")).unwrap();
        crate::project::write_png(&dir.join("layers/1.png"), 2, 2, &[17, 29, 67, 255].repeat(4), &[]).unwrap();
        fs::write(dir.join(note), content).unwrap();
        dir
    };
    let unrecognized: &[&[u8]] = &[
        b"menrva-native-backup-restore/2",
        b"menrva-native-backup-restore/1",
        b"not-a-process",
        b"0",
        b"+1",
        b"-1",
        b"01",
        b"4294967296",
        b"1 2",
        b"",
        b"\xff",
    ];
    let mut retained = Vec::new();
    let mut ordinary = Vec::new();
    for note in ["making.run", "import.run"] {
        for &content in unrecognized {
            let dir = partial(note, content);
            let exact = files_in(&dir);
            retained.push((dir, exact));
        }
        // Recognized positive ended process notes (including prior
        // line-ending whitespace) still authorize ordinary expiry.
        ordinary.push(partial(note, ended_process_note().as_bytes()));
        ordinary.push(partial(note, format!("{}\r\n", ended_process_note()).as_bytes()));
    }
    let mixed = partial("making.run", ended_process_note().as_bytes());
    fs::write(mixed.join("import.run"), b"menrva-native-backup-restore/2").unwrap();
    retained.push((mixed.clone(), files_in(&mixed)));

    // A readable complete artwork still doesn't authorize removing an
    // unknown version's journal. Leave its exact data hidden for recovery.
    let complete = PathBuf::from(store.new_folder(None));
    painted("Unknown journal artwork", 85).save(complete.to_string_lossy().into_owned()).unwrap(); // i18n: literal — native fixture title
    fs::write(complete.join("making.run"), b"menrva-native-backup-restore/2").unwrap();
    retained.push((complete.clone(), files_in(&complete)));
    drop(store);
    for _ in 0..2 {
        let restarted = open_later(&root);
        assert!(all_shown(&restarted).is_empty());
        for path in &ordinary {
            assert!(!path.exists(), "recognized abandoned import expired: {}", path.display());
        }
        for (path, bytes) in &retained {
            assert_eq!(&files_in(path), bytes, "unknown import journal retained: {}", path.display());
        }
        drop(restarted);
    }
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn expired_import_sweep_retains_whole_artwork_when_either_completion_read_refuses() {
    use crate::project::recovery_read_hook::with_error;
    use std::io::ErrorKind;

    for note in ["making.run", "import.run"] {
        let root = self::root(&format!("import-unavailable-{note}"));
        let store = open(&root);
        let path = store.new_folder(None);
        let source = PathBuf::from(&path);
        let name = "Retain imported picture"; // i18n: literal — native fixture title
        let picture = painted(name, 80);
        picture.save(path).unwrap();
        drop(picture);
        let actual = files_in(&source);
        assert!(source.join("artwork.json").is_file());
        assert!(source.join("layers").is_dir());
        fs::write(source.join(note), ended_process_note()).unwrap();
        let held = files_in(&source);

        // The other old import has no final document and should expire
        // normally; a present but unverified document is not its equivalent.
        let absent = PathBuf::from(store.new_folder(None));
        fs::create_dir_all(absent.join("layers")).unwrap();
        fs::write(absent.join("layers/1.png"), b"partial import").unwrap(); // i18n: literal — native fixture
        fs::write(absent.join(note), ended_process_note()).unwrap();
        let malformed = PathBuf::from(store.new_folder(None));
        fs::write(malformed.join("artwork.json"), b"{\"name\":").unwrap();
        fs::write(malformed.join(note), ended_process_note()).unwrap();
        let malformed_bytes = files_in(&malformed);
        drop(store);

        // First fail the actual completion read. Then let it succeed once
        // and refuse the publication recheck. At startup both the complete
        // artwork payload and its original journal must survive unchanged.
        for after in [0, 1] {
            with_error(&source.join("artwork.json"), after, ErrorKind::PermissionDenied, || {
                let restarted = open_later(&root);
                assert!(source.is_dir());
                assert_eq!(files_in(&source), held);
                assert!(source.join(note).is_file());
                assert!(!absent.exists(), "genuinely absent abandoned import still expired");
                assert_eq!(files_in(&malformed), malformed_bytes);
                let detached = ArtworkStore::for_reading(restarted.root());
                assert!(all_shown(&detached).is_empty());
            });
            assert_eq!(files_in(&source), held);
        }

        // A fresh startup with readable completion now actually publishes
        // the original artwork; no layer/document/thumbnail bytes change.
        let reopened = open_later(&root);
        assert_eq!(all_shown(&reopened), [name]);
        assert!(!source.join(note).exists());
        assert_eq!(files_in(&source), actual);
        assert_eq!(files_in(&malformed), malformed_bytes);
        assert!(!absent.exists());
        drop(reopened);
        fs::remove_dir_all(root).unwrap();
    }
}

/// An artwork file as early versions shared it (a zip of its folder, its document first in it),
/// unpacked with the app stopped after each file in turn, then started again: in the gallery whole
/// (every layer there) or not at all. Its document is unpacked last, so a folder whose document is
/// there is whole, and the gallery keeps it whatever its note says.
#[test]
fn an_artwork_file_the_app_stopped_unpacking_is_in_the_gallery_whole_or_not_at_all() {
    let zip = std::env::temp_dir().join(format!("procraft-kept-unpack-{}.zip", std::process::id()));
    let mut w = menrva_engine::zip::ZipWriter::new();
    w.add("artwork.json", br#"{"name":"Shared","document":{"width":8,"height":8}}"#);
    for n in 1..=3 {
        w.add(&format!("layers/{n}.png"), format!("layer {n}").as_bytes());
    }
    w.add("thumbnail.png", b"thumb");
    fs::write(&zip, w.finish()).unwrap();
    let mut runs: Vec<(usize, usize, bool)> = Vec::new();
    for step in 0.. {
        let root = root(&format!("unpack-{step}"));
        let store = open(&root);
        let dir = store.new_folder(None);
        cut_short::after(Some(step));
        let path = zip.to_string_lossy().into_owned();
        let ended = catch_unwind(AssertUnwindSafe(|| crate::gallery::unpack_artwork_file(path, dir.clone()))).is_err();
        cut_short::after(None);
        if ended {
            // noted under this version's own name, which earlier versions neither see nor take away
            let note = |n: &str| Path::new(&dir).join(n).exists();
            assert!(note("making.run") && !note("import.run"), "step {step}");
        }
        let store = start_again(&root);
        let shown = all_shown(&store);
        let left = Path::new(&dir).exists();
        if shown.is_empty() {
            assert!(!left, "step {step}: half unpacked, left");
        } else {
            assert_eq!(shown, ["Shared"], "step {step}");
            for n in 1..=3 {
                let layer = Path::new(&dir).join("layers").join(format!("{n}.png"));
                assert_eq!(fs::read(layer).unwrap(), format!("layer {n}").as_bytes(), "step {step}");
            }
        }
        runs.push((step, shown.len(), left));
        let _ = fs::remove_dir_all(&root);
        if !ended {
            break;
        }
    }
    let _ = fs::remove_file(&zip);
    for (step, shown, left) in &runs {
        println!(
            "stopped after file {step}: {shown} in the gallery, its folder {}",
            if *left { "kept" } else { "gone" }
        );
    }
    // five files: stopped after each of the first four nothing is left; after the document, whole
    assert_eq!(runs.len(), 6);
    assert!(runs[..4].iter().all(|r| (r.1, r.2) == (0, false)), "{runs:?}");
    assert!(runs[4..].iter().all(|r| (r.1, r.2) == (1, true)), "{runs:?}");
}

/// A new canvas the app was ended with open, before its first save, leaves a folder holding only its
/// time-lapse (and the note the gallery made it with): never in sight, it stayed for good. The
/// gallery takes such a folder away when it opens, in the gallery and in a stack, once nothing in it
/// has changed for a week; never a folder holding any other file at all (each one here holds a
/// time-lapse frame too, so only that file tells it apart), one open in this run, or one changed
/// lately: those stay byte for byte, but for the note beside a document that reads.
#[test]
fn a_new_canvas_left_before_its_first_save_goes_and_nothing_holding_a_canvas_file_does() {
    use std::time::{Duration, SystemTime};
    let root = root("unsaved");
    let store = open(&root);
    let put = |dir: &str, file: &str, bytes: &[u8]| {
        let path = Path::new(dir).join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    };
    let frame = |dir: &str| put(dir, "timelapse/frame-000000.jpg", b"frame");
    let doc = |name: &str| serde_json::json!({ "name": name, "document": { "width": 8, "height": 8 } }).to_string();

    // left before a first save: a frame taken (with the time-lapse's settings), one with the first
    // save's folder made and nothing in it yet, and in a stack
    let stack = store.stack(vec![artwork(&store, "A", None), artwork(&store, "B", None)]);
    let unsaved = [store.new_folder(None), store.new_folder(None), store.new_folder(Some(stack))];
    frame(&unsaved[0]);
    put(&unsaved[0], "timelapse/settings.json", b"{}");
    fs::create_dir_all(Path::new(&unsaved[1]).join("layers")).unwrap();
    frame(&unsaved[1]);
    frame(&unsaved[2]);
    // a stack whose only folder is one left so (its artwork taken out): hidden too
    let lone = store.stack(vec![artwork(&store, "C", None), artwork(&store, "D", None)]);
    let lone_unsaved = store.new_folder(Some(lone.clone()));
    frame(&lone_unsaved);
    for e in store.list(Some(lone.clone())) {
        let GalleryEntry::Artwork { artwork } = e else { continue };
        store.move_entry(artwork.dir, 0, Some(store.root()));
    }

    // a canvas file (or anyone's file) beside the frame: each kept as it is
    let kept: Vec<(&str, String)> = [
        ("a whole document", "artwork.json", doc("Whole")),
        ("a layer, its document gone", "layers/1.png", "layer".to_owned()),
        ("a layer written beside its place", "layers/1.png.2.tmp", "layer".to_owned()),
        ("a thumbnail", "thumbnail.png", "thumb".to_owned()),
        ("a first save's document beside its place", "artwork.json.3.tmp", doc("Cut short")),
        ("a damaged document put aside", "artwork.json.damaged", "{\"name\": \"Dam".to_owned()),
        ("an import under way in this run", "making.run", std::process::id().to_string()),
        ("someone else's file", "notes.txt", "mine".to_owned()),
    ]
    .into_iter()
    .map(|(what, file, bytes)| {
        let dir = store.new_folder(None);
        put(&dir, file, bytes.as_bytes());
        frame(&dir);
        (what, dir)
    })
    .collect();
    // and one holding only a frame, open in this run
    let open_now = store.new_folder(None);
    frame(&open_now);
    let session = painted("Open", 9);
    crate::folders::opened(Path::new(&open_now), Arc::downgrade(&session));
    // what is in each but the gallery's own note
    let own = |dir: &str| -> Vec<(String, Vec<u8>)> {
        files_in(Path::new(dir)).into_iter().filter(|(n, _)| n != crate::gallery::UNSAVED).collect()
    };
    let before: Vec<_> = kept.iter().map(|(_, d)| own(d)).collect();
    let gone = |dirs: &[&String]| dirs.iter().filter(|d| !Path::new(d.as_str()).exists()).count();
    let all_unsaved: Vec<&String> = unsaved.iter().chain([&lone_unsaved]).collect();
    let now = SystemTime::now();
    let day = Duration::from_secs(24 * 60 * 60);

    // changed within the week (another run's canvas being worked on): the gallery opening leaves them
    let store = open(&root);
    crate::gallery::sweep_unsaved(&root, now + 6 * day);
    assert_eq!(gone(&all_unsaved), 0, "taken away within the week");

    // a week on: only those holding no canvas file go
    crate::gallery::sweep_unsaved(&root, now + 8 * day);
    assert_eq!(gone(&all_unsaved), all_unsaved.len(), "left, hidden");
    assert!(Path::new(&open_now).join("timelapse").is_dir(), "an open canvas's folder taken away");
    for ((what, dir), before) in kept.iter().zip(&before) {
        assert_eq!(&own(dir), before, "{what}: changed or taken away");
        let noted = Path::new(dir).join(crate::gallery::UNSAVED).exists();
        assert_eq!(noted, *what != "a whole document", "{what}: its note");
    }
    println!(
        "folders left before a first save: {} taken away; holding a canvas file: {} kept",
        all_unsaved.len(),
        kept.len()
    );

    // the gallery as it shows: the stack emptied by the sweep gone, nothing hidden left in the order
    assert_eq!(all_shown(&store), ["A", "B", "C", "Cut short", "D", "Whole"]);
    let stacks = shown(&store, None).into_iter().filter(|n| n.starts_with("Stack[")).count();
    assert_eq!(stacks, 1, "a stack holding nothing kept");
    assert!(!Path::new(&lone).exists(), "a stack holding nothing kept");
    let order = fs::read_to_string(root.join("order.txt")).unwrap();
    for dir in &all_unsaved {
        let name = Path::new(dir.as_str()).file_name().unwrap().to_string_lossy().into_owned();
        assert!(!order.contains(&name), "{name} left in the order");
    }
    drop(session);
    let _ = fs::remove_dir_all(&root);
}

/// The artworks' folder can be one people see and put their own folders in (on a computer): the
/// sweep of folders new canvases left takes only one named as the gallery names a new one, holding
/// time-lapse files and nothing else (and the note the gallery made it with). A folder of someone's
/// own name, an empty one (of either name), and one of empty folders only (an empty time-lapse folder
/// too) stay as they are however old, the note in them or not.
#[test]
fn only_a_folder_named_as_a_new_canvas_holding_its_time_lapse_is_taken_away() {
    use std::time::{Duration, SystemTime};
    let root = root("unsaved-own");
    let store = open(&root);
    // every folder and file under `dir`, by its path there
    fn tree(dir: &Path) -> Vec<String> {
        fn walk(at: &Path, from: &Path, out: &mut Vec<String>) {
            for entry in fs::read_dir(at).into_iter().flatten().flatten() {
                let path = entry.path();
                out.push(path.strip_prefix(from).unwrap().to_string_lossy().into_owned());
                if path.is_dir() {
                    walk(&path, from, out);
                }
            }
        }
        let mut out = Vec::new();
        walk(dir, dir, &mut out);
        out.sort();
        out
    }
    let mkdir = |dir: &Path| fs::create_dir_all(dir).unwrap();
    let frame = |dir: &Path| {
        mkdir(&dir.join("timelapse"));
        fs::write(dir.join("timelapse/frame-000000.jpg"), b"frame").unwrap();
        // as the gallery notes a new canvas's: only the name tells these apart
        fs::write(dir.join(crate::gallery::UNSAVED), b"1").unwrap();
    };

    let fresh = |store: &ArtworkStore| PathBuf::from(store.new_folder(None));
    let own_empty = root.join("My sketches");
    mkdir(&own_empty);
    let fresh_empty = fresh(&store);
    let fresh_hollow = fresh(&store);
    for sub in ["timelapse", "layers/old"] {
        mkdir(&fresh_hollow.join(sub));
    }
    let own_hollow = root.join("Ideas");
    for sub in ["timelapse", "2026/december"] {
        mkdir(&own_hollow.join(sub));
    }
    let own_lapse = root.join("Holiday");
    frame(&own_lapse);
    // a UUID's form, but not as the gallery writes one (upper case; not a random one's version)
    let upper = root.join(crate::gallery::fresh_name().to_uppercase());
    frame(&upper);
    let mut other_version = crate::gallery::fresh_name().into_bytes();
    other_version[14] = b'1';
    let other_version = root.join(String::from_utf8(other_version).unwrap());
    frame(&other_version);
    // and one left by a new canvas, to see the sweep ran
    let left = fresh(&store);
    frame(&left);

    let stay = [
        ("someone's empty folder", &own_empty),
        ("a new canvas's empty folder", &fresh_empty),
        ("a new canvas's folder of empty folders", &fresh_hollow),
        ("someone's folder of empty folders", &own_hollow),
        ("someone's folder holding a time-lapse", &own_lapse),
        ("a folder named in capitals", &upper),
        ("a folder named as another UUID", &other_version),
    ];
    let before: Vec<_> = stay.iter().map(|(_, d)| tree(d)).collect();
    crate::gallery::sweep_unsaved(&root, SystemTime::now() + Duration::from_secs(8 * 24 * 60 * 60));
    assert!(!left.exists(), "a new canvas's folder holding only its time-lapse kept");
    for ((what, dir), before) in stay.iter().zip(&before) {
        assert!(dir.is_dir(), "{what}: taken away");
        assert_eq!(&tree(dir), before, "{what}: changed");
    }
    println!("folders of other names or holding no file: {} kept", stay.len());

    // every name the gallery gives a new folder is one the sweep knows
    for _ in 0..2000 {
        let name = PathBuf::from(store.new_folder(None));
        let n = name.file_name().unwrap().to_string_lossy().into_owned();
        assert!(crate::gallery::is_fresh_name(&n), "{n}");
        assert!(name.join(crate::gallery::UNSAVED).is_file(), "{n} not noted as a new canvas's");
        fs::remove_dir_all(&name).unwrap();
    }
    let _ = fs::remove_dir_all(&root);
}

/// What the gallery's folder holds deleted and not removed yet.
fn deleted_there(root: &Path) -> Vec<PathBuf> {
    fs::read_dir(root).unwrap().flatten().map(|e| e.path()).filter(|p| crate::gallery::is_deleted(p)).collect()
}

/// The app ended while an artwork or a stack is deleted: it is out of the gallery whole at once (not
/// shown, not found as lost or damaged), what is left goes as the gallery next opens, and nothing
/// else does, however alike its name.
#[test]
fn a_delete_the_app_ended_during_takes_all_of_it_and_nothing_else() {
    let root = root("delete-ended");
    let store = open(&root);
    let kept = artwork(&store, "kept", None);
    let lone = artwork(&store, "lone", None);
    let (one, two) = (artwork(&store, "one", None), artwork(&store, "two", None));
    let inside = Path::new(&one).file_name().unwrap().to_str().unwrap().to_owned();
    let stack = store.stack(vec![one, two]);
    let from_stack = artwork(&store, "three", Some(stack.clone()));
    // names like the mark's that aren't it, and a file of that name
    let name = crate::gallery::fresh_name;
    let alike = [
        ".My sketches.deleted".to_owned(),
        format!("{}.deleted", name()),
        format!(".{}.deleted", name().to_uppercase()),
        format!(".{}.deleted.old", name()),
        format!(".{}", name()),
    ];
    for n in &alike {
        fs::create_dir_all(root.join(n)).unwrap();
        fs::write(root.join(n).join("notes.txt"), "mine").unwrap();
    }
    let file = root.join(format!(".{}.deleted", name()));
    fs::write(&file, "mine").unwrap();

    for (n, dir) in [from_stack, lone, stack].into_iter().enumerate() {
        cut_short::after(Some(0));
        let ended = catch_unwind(AssertUnwindSafe(|| store.delete(dir.clone())));
        cut_short::after(None);
        assert!(ended.is_err(), "ended before anything was removed");
        assert!(!Path::new(&dir).exists());
        assert_eq!(deleted_there(&root).len(), n + 2, "in one place, with the file");
    }
    assert_eq!(all_shown(&store), ["kept"]);
    assert!(store.unreadable().is_empty());
    assert_eq!(store.recover_lost_artworks(), 0);
    assert_eq!(crate::folders::find_artwork(&root, &inside), None);
    // the last of them half removed, as a removal ended part way leaves it
    let left = deleted_there(&root).into_iter().find(|p| p.join(&inside).exists()).unwrap();
    fs::remove_file(left.join(&inside).join("artwork.json")).unwrap();
    assert_eq!(all_shown(&store), ["kept"]);
    assert_eq!(store.recover_lost_artworks(), 0);

    // only reading takes nothing away; the app opening the gallery does
    drop(ArtworkStore::for_reading(root.to_string_lossy().into_owned()));
    assert_eq!(deleted_there(&root).len(), 4);
    let store = open(&root);
    let until = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while deleted_there(&root) != [file.clone()] {
        assert!(std::time::Instant::now() < until, "never removed: {:?}", deleted_there(&root));
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(all_shown(&store), ["kept"]);
    assert!(Path::new(&kept).join("artwork.json").exists());
    for n in &alike {
        assert!(root.join(n).join("notes.txt").exists(), "{n}");
    }
    let _ = fs::remove_dir_all(&root);
}

/// An artwork or a stack that can't be taken out of sight stays as it was, every file of it, and is
/// told of once however many there are; those deleted, or gone already, aren't.
#[test]
fn what_cant_be_deleted_stays_whole_and_is_told_once() {
    let root = root("delete-refused");
    let store = open(&root);
    let lone = artwork(&store, "lone", None);
    fs::create_dir_all(Path::new(&lone).join("layers")).unwrap();
    fs::write(Path::new(&lone).join("layers/1.png"), "paint").unwrap();
    let (one, two) = (artwork(&store, "one", None), artwork(&store, "two", None));
    let stack = store.stack(vec![one, two]);
    let before = files_in(&root);
    // (a store whose own folder is gone has nowhere to move them to)
    let nowhere = ArtworkStore::reading(root.join("not there"));
    assert!(!nowhere.delete(lone.clone()));
    let said = nowhere.delete_all(vec![lone.clone(), stack.clone()]);
    assert_eq!(said.as_deref(), Some(crate::tr("Couldn't be deleted")));
    nowhere.discard(lone.clone());
    assert_eq!(files_in(&root), before);
    // a file of it open: Windows moves no folder then; the others go
    #[cfg(windows)]
    {
        let held = fs::File::open(Path::new(&lone).join("layers/1.png")).unwrap();
        let (other, whole) = (artwork(&store, "other", None), files_in(Path::new(&lone)));
        assert!(store.delete_all(vec![lone.clone(), other.clone()]).is_some());
        assert!(!Path::new(&other).exists(), "past the one kept");
        assert_eq!(files_in(Path::new(&lone)), whole);
        drop(held);
    }
    assert_eq!(store.delete_all(vec![lone.clone(), stack, lone.clone()]), None);
    assert!(store.delete(lone), "gone already");
    assert!(store.list(None).is_empty() && deleted_there(&root).is_empty());
    let _ = fs::remove_dir_all(&root);
}

/// Gallery Recovery runs while the actual duplicate has a completely copied first child, but
/// the enclosing stack's held journal and absent name marker mean it is not a lost artwork.
/// Both phases of Recovery must be complete before a genuinely hidden source or even a
/// recoverable damaged file can move. The named direct stack's published member is never "lost".
#[test]
fn recovery_refuses_interrupted_visible_and_hidden_inventory_before_any_mutation() {
    let root = root("recovery-interrupted-inventory");
    let store = open(&root);
    let a = artwork(&store, "A", None);
    let b = artwork(&store, "B", None);
    let stack = PathBuf::from(store.stack(vec![a, b.clone()]));
    let keeper = PathBuf::from(artwork(&store, "Keeper", None));
    let deep = keeper.join("hidden");
    fs::create_dir(&deep).unwrap();
    fs::write(deep.join("artwork.json"), br#"{"name":"Lost","document":{"width":64,"height":32}}"#).unwrap();
    fs::write(deep.join("unknown-note"), b"retain").unwrap();
    let another = PathBuf::from(artwork(&store, "Other", None)).join("unknown-parent");
    fs::create_dir(&another).unwrap();
    fs::create_dir(another.join("marker-child")).unwrap();
    store.list(None);
    let before = files_in(&root);
    let b_name = Path::new(&b).file_name().unwrap();
    crate::gallery::listing_hook::with_missing(&stack, b_name, || {
        assert_eq!(store.recover_lost_artworks(), 0);
    });
    assert_eq!(files_in(&root), before);
    assert!(stack.join(b_name).join("artwork.json").is_file());
    assert!(deep.join("unknown-note").is_file());
    crate::gallery::listing_hook::with_missing(&another, std::ffi::OsStr::new("marker-child"), || {
        assert_eq!(store.recover_lost_artworks(), 0);
    });
    assert_eq!(files_in(&root), before);
    crate::gallery::listing_hook::with_missing(&deep, std::ffi::OsStr::new("unknown-note"), || {
        assert_eq!(store.recover_lost_artworks(), 0);
    });
    assert_eq!(files_in(&root), before);
    assert_eq!(store.recover_lost_artworks(), 1);
    assert!(stack.join(b_name).join("artwork.json").is_file());
    let recovered = store
        .list(None)
        .into_iter()
        .find_map(|e| match e {
            GalleryEntry::Stack { name, artworks, .. } if name == "Recovered Artworks" => Some(artworks),
            _ => None,
        })
        .unwrap();
    assert_eq!(recovered.len(), 1);
    assert_eq!(recovered[0].name, "Lost");
    assert_eq!(fs::read(Path::new(&recovered[0].dir).join("unknown-note")).unwrap(), b"retain");
    assert_eq!(store.recover_lost_artworks(), 0);
    let _ = fs::remove_dir_all(&root);
}

/// Genuine unmarked data elsewhere still goes to the normal Recovered Artworks stack.
#[test]
fn active_stack_duplicate_children_are_never_taken_by_gallery_recovery() {
    use crate::gallery::duplicate_hook::with_child;
    let root = root("active-duplicate-recovery");
    let store = open(&root);
    let a = artwork(&store, "A", None);
    let b = artwork(&store, "B", None);
    store.move_entry(a.clone(), 0, None);
    store.move_entry(b.clone(), 1, None);
    let stack = store.stack(vec![a.clone(), b.clone()]);
    let original = PathBuf::from(&stack);
    for name in [&a, &b] {
        let inside = original.join(Path::new(name).file_name().unwrap());
        fs::create_dir(inside.join("layers")).unwrap();
        fs::write(inside.join("layers/paint"), name.as_bytes()).unwrap();
    }
    let keeper = artwork(&store, "Keeper", None);
    let lost = Path::new(&keeper).join("nested-lost");
    fs::create_dir(&lost).unwrap();
    fs::write(lost.join("artwork.json"), br#"{"name":"Genuine lost","document":{"width":64,"height":32}}"#).unwrap();
    fs::write(lost.join("unknown-note"), b"must come back").unwrap();
    let expected_source = files_in(&original);
    let witness = Arc::new(AtomicUsize::new(0));
    let counted = witness.clone();
    let reader = store.clone();
    let copy = with_child(
        Box::new(move |stage, child| {
            assert!(stage.join("making.run").is_file() && !stage.join("stack.json").exists());
            assert!(child.join("artwork.json").is_file() && !child.join("making.run").exists());
            let first = counted.fetch_add(1, Ordering::Relaxed) == 0;
            let before = files_in(child);
            assert_eq!(reader.recover_lost_artworks(), usize::from(first) as u32);
            assert_eq!(files_in(child), before, "Recovery took a completed child from the held outer duplicate");
            assert!(
                reader.list(Some(stage.to_string_lossy().into_owned())).is_empty(),
                "unpublished stack was browsable"
            );
            assert!(reader.unreadable().iter().all(|p| !Path::new(p).starts_with(stage)));
        }),
        || store.duplicate(stack.clone()),
    );
    assert_eq!(witness.load(Ordering::Relaxed), 2);
    assert!(Path::new(&copy).join("stack.json").is_file());
    assert!(!Path::new(&copy).join("making.run").exists());
    assert_eq!(files_in(&original), expected_source, "duplicate or Recovery changed original stack");
    let list = store.list(None);
    let children = list
        .iter()
        .find_map(|e| match e {
            GalleryEntry::Stack { dir, artworks, .. } if dir == &copy => Some(artworks),
            _ => None,
        })
        .expect("published duplicate");
    assert_eq!(children.iter().map(|a| a.name.as_str()).collect::<Vec<_>>(), ["A", "B"]);
    let recovered = list
        .iter()
        .find_map(|e| match e {
            GalleryEntry::Stack { name, artworks, .. } if name == "Recovered Artworks" => Some(artworks),
            _ => None,
        })
        .expect("genuine lost artwork was recovered");
    assert_eq!(recovered.len(), 1);
    assert_eq!(recovered[0].name, "Genuine lost");
    assert_eq!(fs::read(Path::new(&recovered[0].dir).join("unknown-note")).unwrap(), b"must come back");
    assert_eq!(store.recover_lost_artworks(), 0);
    fs::remove_dir_all(root).unwrap();
}

/// Even if a completed child disappears or is corrupted before publication, do not publish a
/// partial stack. Ordinary refusal cleans only the fresh owned duplicate; originals stay whole.
#[test]
fn duplicate_publication_refuses_a_missing_completed_child_without_publishing_subset() {
    use crate::gallery::duplicate_hook::with_child;
    let root = root("duplicate-missing-child");
    let store = open(&root);
    let stack = store.stack(vec![artwork(&store, "A", None), artwork(&store, "B", None)]);
    let before = files_in(Path::new(&stack));
    let calls = Arc::new(AtomicUsize::new(0));
    let seen = calls.clone();
    let copy = with_child(
        Box::new(move |_, child| {
            if seen.fetch_add(1, Ordering::Relaxed) == 0 {
                fs::remove_file(child.join("artwork.json")).unwrap();
            }
        }),
        || store.duplicate(stack.clone()),
    );
    assert_eq!(calls.load(Ordering::Relaxed), 2);
    assert!(!Path::new(&copy).exists(), "partial owned copy was published or left");
    assert_eq!(files_in(Path::new(&stack)), before);
    assert_eq!(all_shown(&store), ["A", "B"]);
    assert_eq!(store.recover_lost_artworks(), 0);
    fs::remove_dir_all(root).unwrap();
}

/// The reviewed desktop source gate must survive the actual native duplicate
/// construction; an initially valid receipt is not enough to publish even
/// when the independently checked source/destination bytes remain intact.
#[test]
fn reviewed_duplicate_rechecks_original_authority_after_native_stream_and_keeps_original() {
    use crate::gallery::duplicate_hook::with_child;
    let root = root("reviewed-duplicate-publication");
    let store = open(&root);
    let source = store.new_folder(None);
    let doc = Document::new(12, 10);
    let layer = doc.current();
    let rgba = [0, 0, 255, 255].repeat(120);
    {
        let session =
            CanvasSession::with_document(doc, "Reviewed native duplicate".to_owned(), vec![(layer, rgba.clone())]); // i18n: literal — native fixture
        session.save(source.clone()).unwrap();
    }
    let path = Path::new(&source);
    let old_doc = fs::read(path.join("artwork.json")).unwrap();
    let png_path = PathBuf::from(format!("layers/{}.png", layer.0));
    let old_png = fs::read(path.join(&png_path)).unwrap();
    let order = root.join("order.txt");
    assert_eq!(all_shown(&store), ["Reviewed native duplicate"]);
    let before_order = fs::read(&order).unwrap();
    let approved = Arc::new(AtomicBool::new(true));
    let accept = Arc::clone(&approved);
    let staged = Arc::new(std::sync::Mutex::new(None::<PathBuf>));
    let record = Arc::clone(&staged);
    let expected = old_png.clone();
    let png = png_path.clone();
    let refused = with_child(
        Box::new(move |outer, child| {
            assert!(outer.join("making.run").is_file());
            assert_eq!(fs::read(child.join(&png)).unwrap(), expected);
            *record.lock().unwrap() = Some(outer.to_path_buf());
            // Revoke only the retained user's authority. The normal source
            // inventory and copied bytes remain fully valid.
            accept.store(false, Ordering::SeqCst);
        }),
        || store.duplicate_reviewed(source.clone(), || approved.load(Ordering::SeqCst)),
    );
    assert!(refused.is_none());
    let stage = staged.lock().unwrap().take().expect("actual complete native stage"); // i18n: literal — native test fixture
    assert!(!stage.exists());
    assert_eq!(fs::read(&order).unwrap(), before_order);
    assert_eq!(fs::read(path.join("artwork.json")).unwrap(), old_doc);
    assert_eq!(fs::read(path.join(&png_path)).unwrap(), old_png);
    assert_eq!(all_shown(&store), ["Reviewed native duplicate"]);

    // Explicitly renewed review of exactly the same saved original succeeds,
    // including complete native layer bytes, and is placed beside its source.
    approved.store(true, Ordering::SeqCst);
    let copy = store.duplicate_reviewed(source.clone(), || approved.load(Ordering::SeqCst)).unwrap();
    let copy = Path::new(&copy);
    assert_ne!(copy, path);
    assert_eq!(fs::read(copy.join("artwork.json")).unwrap(), old_doc);
    assert_eq!(fs::read(copy.join(&png_path)).unwrap(), old_png);
    let reopened = CanvasSession::open(copy.to_string_lossy().into_owned()).unwrap();
    assert!(reopened.prepare_offscreen());
    assert_eq!(reopened.canvas_thumbnail(12).unwrap().rgba, rgba);
    drop(reopened);
    assert_eq!(all_shown(&store), ["Reviewed native duplicate", "Reviewed native duplicate"]);
    fs::remove_dir_all(root).unwrap();
}

/// A source that is actively saving, is not a local Gallery item, or changes during a stack
/// duplicate cannot authorize publication. Unknown data is not touched to make admission pass.
#[test]
fn duplicate_source_admission_refuses_active_foreign_or_changed_artwork() {
    use crate::gallery::duplicate_hook::with_child;
    let root = root("duplicate-source-admission");
    let gallery = root.join("gallery");
    let store = open(&gallery);
    let a = artwork(&store, "A", None);
    let active = crate::project::saving_into(Path::new(&a));
    let active_copy = store.duplicate(a.clone());
    assert!(!Path::new(&active_copy).exists());
    drop(active);
    let foreign = root.join("foreign");
    fs::create_dir_all(&foreign).unwrap();
    fs::write(foreign.join("artwork.json"), br#"{"name":"Foreign","document":{"width":8,"height":8}}"#).unwrap();
    let before_foreign = files_in(&foreign);
    let not_copied = store.duplicate(foreign.to_string_lossy().into_owned());
    assert!(!Path::new(&not_copied).exists());
    assert_eq!(files_in(&foreign), before_foreign);
    assert_eq!(fs::read_dir(&root).unwrap().count(), 2, "a foreign sibling was created");

    let b = artwork(&store, "B", None);
    store.move_entry(a.clone(), 0, None);
    store.move_entry(b.clone(), 1, None);
    let stack = store.stack(vec![a.clone(), b.clone()]);
    let b = Path::new(&stack).join(Path::new(&b).file_name().unwrap());
    let b_doc = b.join("artwork.json");
    let to_change = b_doc.clone();
    let calls = Arc::new(AtomicUsize::new(0));
    let seen = calls.clone();
    let refused = with_child(
        Box::new(move |_, _| {
            if seen.fetch_add(1, Ordering::Relaxed) == 0 {
                fs::write(
                    &to_change,
                    br#"{"name":"Changed by actual source writer","document":{"width":64,"height":32}}"#,
                )
                .unwrap();
            }
        }),
        || store.duplicate(stack.clone()),
    );
    assert_eq!(calls.load(Ordering::Relaxed), 1);
    assert!(!Path::new(&refused).exists());
    assert!(fs::read_to_string(&b_doc).unwrap().contains("Changed by actual source writer"));
    assert_eq!(all_shown(&store), ["A", "Changed by actual source writer"]);
    assert_eq!(store.recover_lost_artworks(), 0);
    fs::remove_dir_all(root).unwrap();
}
