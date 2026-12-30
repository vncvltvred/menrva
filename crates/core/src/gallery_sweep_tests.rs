//! The gallery's sweep of folders new canvases left before their first save (see
//! `gallery::sweep_unsaved`) takes nothing else, whatever is in the artworks' folder: only a folder
//! the gallery made and noted as a new canvas's, holding nothing but that note and its time-lapse,
//! no link, and left a week. Times are each test's own (`now` given, or the files' own set back),
//! never a wait.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use crate::gallery::{UNSAVED, sweep_hook, sweep_unsaved};
use crate::{ArtworkStore, CanvasSession, GalleryEntry};

const DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// A gallery folder of the test's own, empty.
fn root(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("procraft-sweep-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn open(root: &Path) -> Arc<ArtworkStore> {
    ArtworkStore::open(root.to_string_lossy().into_owned())
}

fn put(dir: &Path, file: &str, bytes: &[u8]) {
    let path = dir.join(file);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}

/// A new canvas's folder as the gallery makes one, in `folder` (a stack's, or the gallery), holding
/// a time-lapse frame and its settings: what the app ended before a first save leaves.
fn left(store: &ArtworkStore, folder: Option<String>) -> PathBuf {
    let dir = PathBuf::from(store.new_folder(folder));
    put(&dir, "timelapse/frame-000000.jpg", b"frame");
    put(&dir, "timelapse/settings.json", b"{}");
    dir
}

fn doc(name: &str) -> String {
    serde_json::json!({ "name": name, "document": { "width": 8, "height": 8 } }).to_string()
}

/// The file or folder at `path` last changed at `when`, as its own time says.
fn set_changed(path: &Path, when: SystemTime) {
    let mut options = fs::File::options();
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // FILE_WRITE_ATTRIBUTES, and FILE_FLAG_BACKUP_SEMANTICS, which a folder opens with
        options.access_mode(0x100).custom_flags(0x0200_0000);
    }
    #[cfg(not(windows))]
    options.read(true);
    options.open(path).unwrap().set_modified(when).unwrap();
}

/// Everything in the folder `dir`, and it, last changed at `when` (through no link).
fn age(dir: &Path, when: SystemTime) {
    for entry in fs::read_dir(dir).unwrap().flatten() {
        let kind = entry.file_type().unwrap();
        if kind.is_dir() {
            age(&entry.path(), when);
        } else if !kind.is_symlink() {
            set_changed(&entry.path(), when);
        }
    }
    set_changed(dir, when);
}

/// Every folder and file under `dir` by its path there, each file with what it holds (no link
/// followed).
fn tree(dir: &Path) -> Vec<(String, Option<Vec<u8>>)> {
    fn walk(at: &Path, from: &Path, out: &mut Vec<(String, Option<Vec<u8>>)>) {
        for entry in fs::read_dir(at).into_iter().flatten().flatten() {
            let path = entry.path();
            let name = path.strip_prefix(from).unwrap().to_string_lossy().replace('\\', "/");
            let kind = entry.file_type().unwrap();
            if kind.is_dir() {
                out.push((name, None));
                walk(&path, from, out);
            } else if kind.is_symlink() {
                out.push((format!("{name} (a link)"), None));
            } else {
                out.push((name, Some(fs::read(&path).unwrap())));
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, dir, &mut out);
    out.sort();
    out
}

/// Folders the sweep left under their passing names, in `dir`.
fn passing(dir: &Path) -> Vec<String> {
    fs::read_dir(dir)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".gone"))
        .collect()
}

/// `link` made a link to the folder `to` (on Windows a junction, which needs no rights); false if
/// this computer can't make one.
fn dir_link(to: &Path, link: &Path) -> bool {
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(to, link).is_ok()
    }
    #[cfg(windows)]
    {
        std::os::windows::fs::symlink_dir(to, link).is_ok()
            || std::process::Command::new("cmd")
                .args(["/C", "mklink", "/J"])
                .arg(link)
                .arg(to)
                .output()
                .is_ok_and(|o| o.status.success())
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (to, link);
        false
    }
}

/// A folder left a week ago goes when the gallery opens (its files' times and its own set back, the
/// clock as it is); one left six days ago stays, in the gallery and in a stack. A week, not an
/// hour: a second window's canvas worked on yesterday, or one whose times a memory card's summer
/// time or a sync put back by hours, is never taken.
#[test]
fn opening_the_gallery_takes_a_folder_left_a_week_and_leaves_one_left_six_days() {
    let root = root("week");
    let store = open(&root);
    let stack = store.stack(Vec::new());
    // Seed first-save folders directly in the test-owned stack. The production
    // Stack operation no longer moves unpublished reservations.
    for _ in 0..2 {
        let dir = PathBuf::from(store.new_folder(Some(stack.clone())));
        put(&dir, "artwork.json", doc("In the stack").as_bytes());
    }
    let now = SystemTime::now();
    let week = [left(&store, None), left(&store, Some(stack.clone()))];
    let six_days = [left(&store, None), left(&store, Some(stack.clone()))];
    let an_hour = left(&store, None);
    for dir in &week {
        age(dir, now - 7 * DAY - Duration::from_secs(60));
    }
    for dir in &six_days {
        age(dir, now - 6 * DAY);
    }
    age(&an_hour, now - Duration::from_secs(61 * 60));
    let store = open(&root);
    let gone: Vec<bool> = week.iter().chain(&six_days).chain([&an_hour]).map(|d| !d.exists()).collect();
    println!("left a week, six days, an hour: taken away {gone:?}");
    assert_eq!(gone, [true, true, false, false, false]);
    assert!(passing(&root).is_empty() && passing(Path::new(&stack)).is_empty(), "a passing name left");
    assert_eq!(store.list(Some(stack)).len(), 2);
    let _ = fs::remove_dir_all(&root);
}

/// One frame written lately keeps a folder whose every other file is old; the sweep goes by the
/// newest time in it. Times ahead of the sweep's (a clock set back) keep everything.
#[test]
fn a_frame_written_lately_or_a_time_ahead_keeps_the_folder() {
    let root = root("recent");
    let store = open(&root);
    let now = SystemTime::now();
    let dir = left(&store, None);
    put(&dir, "timelapse/frame-000001.jpg", b"later");
    age(&dir, now - 30 * DAY);
    set_changed(&dir.join("timelapse/frame-000001.jpg"), now - Duration::from_secs(60 * 60));
    sweep_unsaved(&root, now);
    assert!(dir.exists(), "taken away with a frame written an hour ago");
    // its times all ahead of the sweep's, by days or by the two hours a clock set back makes
    age(&dir, now + 3 * DAY);
    sweep_unsaved(&root, now);
    assert!(dir.exists(), "taken away with times ahead of the clock");
    let just_left = left(&store, None);
    sweep_unsaved(&root, SystemTime::now() - Duration::from_secs(2 * 60 * 60));
    assert!(just_left.exists(), "taken away with times ahead of the clock");
    // all old: it goes
    age(&dir, now - 30 * DAY);
    sweep_unsaved(&root, now);
    assert!(!dir.exists());
    let _ = fs::remove_dir_all(&root);
}

/// The note is the sweep's only warrant: a folder of a new canvas's name holding only a time-lapse
/// that the gallery didn't note (an earlier version made it; or someone's copy) stays however old,
/// and the note goes with the first save, by every way a folder first gets its document: a save,
/// one the app ended once its document was written (put in place as the gallery looks), an
/// artwork file or a model's unpacked, a PSD brought in, and a copy (which never carries it).
#[test]
fn only_a_folder_noted_as_a_new_canvas_is_taken_and_its_note_goes_with_its_first_save() {
    let root = root("noted");
    let store = open(&root);
    let now = SystemTime::now();
    let unnoted = left(&store, None);
    fs::remove_file(unnoted.join(UNSAVED)).unwrap();
    let noted = left(&store, None);
    for dir in [&unnoted, &noted] {
        age(dir, now - 400 * DAY);
    }
    let before = tree(&unnoted);
    sweep_unsaved(&root, now);
    assert_eq!(tree(&unnoted), before, "a folder the gallery didn't note as new changed");
    assert!(!noted.exists());

    let note = |dir: &Path| dir.join(UNSAVED).exists();
    // saved
    let saved = PathBuf::from(store.new_folder(None));
    assert!(note(&saved), "a new folder not noted");
    let s = CanvasSession::new(16, 16);
    s.save(saved.to_string_lossy().into_owned()).unwrap();
    assert!(!note(&saved), "kept by its first save");
    // a first save the app ended once its document was written beside its place
    let mut finished = 0;
    for step in 0.. {
        let dir = PathBuf::from(store.new_folder(None));
        crate::project::cut_short::after(Some(step));
        let ended = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _ = CanvasSession::new(16, 16).save(dir.to_string_lossy().into_owned());
        }))
        .is_err();
        crate::project::cut_short::after(None);
        if !ended {
            break;
        }
        let shown = open(&root)
            .list(None)
            .iter()
            .any(|e| matches!(e, GalleryEntry::Artwork { artwork } if Path::new(&artwork.dir) == dir));
        assert_eq!(note(&dir), !shown, "step {step}: in the gallery {shown}, noted {}", note(&dir));
        finished += usize::from(shown);
        let _ = fs::remove_dir_all(&dir);
    }
    assert!(finished > 0, "no first save put in place as the gallery looked");
    // an artwork file unpacked
    let zip = root.join("artwork.zip");
    let mut w = menrva_engine::zip::ZipWriter::new();
    w.add("artwork.json", doc("Shared").as_bytes());
    w.add("timelapse/frame-000000.jpg", b"frame");
    fs::write(&zip, w.finish()).unwrap();
    let unpacked = PathBuf::from(store.new_folder(None));
    assert!(crate::gallery::unpack_artwork_file(
        zip.to_string_lossy().into_owned(),
        unpacked.to_string_lossy().into_owned()
    ));
    assert!(!note(&unpacked), "kept by an artwork file unpacked");
    // a model's artwork unpacked
    let mut w = menrva_engine::zip::ZipWriter::new();
    w.add("artwork.json", doc("Model").as_bytes());
    w.add("model.obj", b"v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n");
    fs::write(&zip, w.finish()).unwrap();
    let model = PathBuf::from(store.new_folder(None));
    assert!(crate::scene3d::unpack_model_artwork(
        zip.to_string_lossy().into_owned(),
        model.to_string_lossy().into_owned()
    ));
    assert!(!note(&model), "kept by a model's artwork unpacked");
    // a copy of an artwork whose note stayed (the app ended as its first save was put in place)
    let stale = PathBuf::from(store.new_folder(None));
    put(&stale, "artwork.json", doc("Stale").as_bytes());
    let copy = PathBuf::from(store.duplicate(stale.to_string_lossy().into_owned()));
    assert!(copy.join("artwork.json").is_file() && !note(&copy), "a copy carries the note");
    // that note goes as the gallery next opens; beside a document that doesn't read, it stays as it is
    let unread = PathBuf::from(store.new_folder(None));
    put(&unread, "artwork.json", b"{\"name\": \"Dam");
    open(&root);
    assert!(!note(&stale) && note(&unread));
    drop(s);
    let _ = fs::remove_dir_all(&root);
}

/// An import (a PSD, a package, a picture) made in a new canvas's folder takes the new canvas's note
/// away as it ends, with its own.
#[test]
fn an_import_takes_the_new_canvas_note_away_as_it_ends() {
    let root = root("import-note");
    let store = open(&root);
    let dir = PathBuf::from(store.new_folder(None));
    let importing = crate::gallery::Importing::begin(&dir).unwrap();
    put(&dir, "artwork.json", doc("Imported").as_bytes());
    assert!(dir.join(UNSAVED).exists());
    assert!(importing.done());
    assert!(!dir.join(UNSAVED).exists() && !dir.join("making.run").exists());
    let _ = fs::remove_dir_all(&root);
}

/// Any file other than the note and the time-lapse's, at any depth, keeps the folder byte for byte
/// however old: a kept version's document, one being restored, one replaced, the About page's
/// photo, and the files a computer's file browser leaves in a folder someone looked at, beside the
/// frames too.
#[test]
fn any_file_but_the_note_and_the_time_lapse_keeps_the_folder_at_any_depth() {
    let root = root("deep");
    let store = open(&root);
    let now = SystemTime::now();
    let cases: Vec<(&str, Vec<&str>)> = vec![
        ("a kept version's document", vec!["previous/artwork.json"]),
        ("a replaced version's layer", vec!["previous.replaced/layers/1.png"]),
        ("the About page's photo", vec!["about/photo.jpg"]),
        (
            "a previous version being restored, its document not yet in place",
            vec!["previous.restoring/artwork.json", "previous.restoring/layers/1.png", "previous/kept.txt"],
        ),
        ("a Finder's file", vec![".DS_Store"]),
        ("a Finder's file among the frames", vec!["timelapse/.DS_Store"]),
        ("a folder's settings on Windows", vec!["desktop.ini"]),
        ("a folder's settings on Windows among the frames", vec!["timelapse/desktop.ini"]),
        ("thumbnails on Windows", vec!["Thumbs.db"]),
        ("thumbnails on Windows among the frames", vec!["timelapse/Thumbs.db"]),
        ("someone's file two folders down", vec!["layers/old/notes.txt"]),
    ];
    let dirs: Vec<PathBuf> = cases
        .iter()
        .map(|(_, files)| {
            let dir = left(&store, None);
            for f in files {
                put(&dir, f, f.as_bytes());
            }
            age(&dir, now - 30 * DAY);
            dir
        })
        .collect();
    let control = left(&store, None);
    age(&control, now - 30 * DAY);
    let before: Vec<_> = dirs.iter().map(|d| tree(d)).collect();
    sweep_unsaved(&root, now);
    assert!(!control.exists(), "the sweep didn't run");
    for (((what, _), dir), before) in cases.iter().zip(&dirs).zip(&before) {
        assert_eq!(&tree(dir), before, "{what}: changed or taken away");
    }
    println!("{} folders holding a file at depth or a file browser's: kept", cases.len());
    let _ = fs::remove_dir_all(&root);
}

/// A link is never followed nor taken away: a link of a new canvas's name to a folder left before
/// its first save elsewhere, a link among the frames to someone's files, a time-lapse folder that is
/// a link, and a stack that is a link (what is in it is never looked at). Each stays, and what each
/// leads to stays byte for byte. (On Windows a junction, which needs no rights to make.)
#[test]
fn links_are_never_followed_nor_taken_away() {
    let root = root("links");
    let outside = std::env::temp_dir().join(format!("procraft-sweep-links-outside-{}", std::process::id()));
    let _ = fs::remove_dir_all(&outside);
    let store = open(&root);
    let now = SystemTime::now();
    // a folder left before its first save, outside the gallery, and someone's own files
    let target = outside.join("left");
    put(&target, UNSAVED, b"1");
    put(&target, "timelapse/frame-000000.jpg", b"frame");
    let theirs = outside.join("theirs");
    put(&theirs, "holiday.jpg", b"theirs");
    let named_link = root.join(crate::gallery::fresh_name());
    if !dir_link(&target, &named_link) {
        println!("this computer makes no links: nothing to look at");
        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_dir_all(&outside);
        return;
    }
    let among_frames = left(&store, None);
    assert!(dir_link(&theirs, &among_frames.join("timelapse/theirs")));
    let lapse_link = PathBuf::from(store.new_folder(None));
    let lapse_target = outside.join("lapse");
    put(&lapse_target, "frame-000000.jpg", b"frame");
    assert!(dir_link(&lapse_target, &lapse_link.join("timelapse")));
    // a stack of someone's elsewhere, linked in: one left before its first save inside
    let stack_target = outside.join("stack");
    put(&stack_target, "stack.json", br#"{"name":"Linked"}"#);
    let inside = stack_target.join(crate::gallery::fresh_name());
    put(&inside, UNSAVED, b"1");
    put(&inside, "timelapse/frame-000000.jpg", b"frame");
    let stack_link = root.join(crate::gallery::fresh_name());
    assert!(dir_link(&stack_target, &stack_link));
    for dir in [&target, &theirs, &among_frames, &lapse_link, &lapse_target, &stack_target] {
        age(dir, now - 30 * DAY);
    }
    let control = left(&store, None);
    age(&control, now - 30 * DAY);
    let seen = [&target, &theirs, &among_frames, &lapse_link, &lapse_target, &stack_target];
    let before: Vec<_> = seen.iter().map(|d| tree(d)).collect();
    sweep_unsaved(&root, now + 30 * DAY);
    assert!(!control.exists(), "the sweep didn't run");
    for link in [&named_link, &stack_link] {
        assert!(fs::symlink_metadata(link).is_ok_and(|m| m.file_type().is_symlink()), "{} taken away", link.display());
    }
    for (dir, before) in seen.iter().zip(&before) {
        assert_eq!(&tree(dir), before, "{}: changed or taken away", dir.display());
    }
    assert!(passing(&root).is_empty());
    let _ = fs::remove_dir_all(&root);
    let _ = fs::remove_dir_all(&outside);
}

/// A folder left in the gallery named as one in a stack (a stack's artwork taken out by hand, say):
/// only the one in the gallery goes. And a folder holding no stack's name (a stack whose name file
/// went: the gallery names it again) is never looked into: a folder left in it stays, and so does
/// it.
#[test]
fn a_folder_goes_alone_and_a_stack_without_its_name_is_never_looked_into() {
    let root = root("same-name");
    let store = open(&root);
    let now = SystemTime::now();
    let stack = PathBuf::from(store.stack(Vec::new()));
    // These are intentionally unpublished fixture folders, not draggable art.
    for _ in 0..2 {
        let _ = store.new_folder(Some(stack.to_string_lossy().into_owned()));
    }
    let orphan = left(&store, None);
    let name = orphan.file_name().unwrap().to_owned();
    // its namesake in the stack: an artwork, saved, its time-lapse beside it
    let namesake = stack.join(&name);
    put(&namesake, "artwork.json", doc("Namesake").as_bytes());
    put(&namesake, "timelapse/frame-000000.jpg", b"frame");
    // a stack's folder without its name file, holding one left
    let nameless = PathBuf::from(store.new_folder(None));
    let in_nameless = nameless.join(crate::gallery::fresh_name());
    put(&in_nameless, UNSAVED, b"1");
    put(&in_nameless, "timelapse/frame-000000.jpg", b"frame");
    for dir in [&orphan, &namesake, &nameless] {
        age(dir, now - 30 * DAY);
    }
    let (namesake_before, nameless_before) = (tree(&namesake), tree(&nameless));
    sweep_unsaved(&root, now);
    assert!(!orphan.exists(), "the one left in the gallery kept");
    assert_eq!(tree(&namesake), namesake_before, "its namesake in the stack changed");
    assert_eq!(tree(&nameless), nameless_before, "a stack without its name looked into");
    let _ = fs::remove_dir_all(&root);
}

/// A folder a save is being written into in this run, with only its time-lapse there yet, stays;
/// once that save is over it is looked at as any other.
#[test]
fn a_folder_being_saved_into_stays() {
    let root = root("saving");
    let store = open(&root);
    let now = SystemTime::now();
    let dir = left(&store, None);
    age(&dir, now - 30 * DAY);
    let saving = crate::project::saving_into(&dir);
    sweep_unsaved(&root, now);
    assert!(dir.exists(), "taken away as a save was written into it");
    drop(saving);
    sweep_unsaved(&root, now);
    assert!(!dir.exists());
    let _ = fs::remove_dir_all(&root);
}

/// A folder in it that can't be read keeps the folder as it is (what it holds can't be told).
#[test]
fn a_folder_that_cant_be_read_inside_keeps_it() {
    let root = root("unreadable");
    let store = open(&root);
    let now = SystemTime::now();
    let dir = left(&store, None);
    let shut = dir.join("timelapse").join("held");
    fs::create_dir_all(&shut).unwrap();
    age(&dir, now - 30 * DAY);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&shut, fs::Permissions::from_mode(0o000)).unwrap();
        if fs::read_dir(&shut).is_ok() {
            // (run with rights that read anything)
            println!("this run reads a folder shut to it: nothing to look at");
            fs::set_permissions(&shut, fs::Permissions::from_mode(0o755)).unwrap();
            let _ = fs::remove_dir_all(&root);
            return;
        }
    }
    #[cfg(windows)]
    let held = {
        use std::os::windows::fs::OpenOptionsExt;
        // FILE_LIST_DIRECTORY, shared with nothing: no one else can list it while this is held
        fs::File::options().access_mode(0x1).share_mode(0).custom_flags(0x0200_0000).open(&shut).unwrap()
    };
    assert!(fs::read_dir(&shut).is_err(), "the folder still reads");
    let before = fs::read_dir(&dir).unwrap().count();
    sweep_unsaved(&root, now);
    assert!(dir.exists() && fs::read_dir(&dir).unwrap().count() == before, "taken away though it couldn't be read");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&shut, fs::Permissions::from_mode(0o755)).unwrap();
    }
    #[cfg(windows)]
    drop(held);
    age(&dir, now - 30 * DAY);
    sweep_unsaved(&root, now);
    assert!(!dir.exists(), "readable again, still kept");
    let _ = fs::remove_dir_all(&root);
}

/// A file coming into a folder just as the sweep takes it away (another run of the app saving into
/// it, writing a frame) keeps it whole: the folder is moved out of the way and looked at once more
/// before anything in it goes, and put back if anything came. Taken as it was found, the file that
/// came was lost with it.
#[test]
fn a_file_coming_in_as_the_folder_is_taken_away_keeps_it_whole() {
    let root = root("race");
    let store = open(&root);
    let now = SystemTime::now();
    let saved_into = left(&store, None);
    let framed = left(&store, None);
    for dir in [&saved_into, &framed] {
        age(dir, now - 30 * DAY);
    }
    let (doc_written, frame_written) = (saved_into.clone(), framed.clone());
    sweep_hook::on_taking(Some(Box::new(move |dir: &Path| {
        if dir == doc_written {
            put(dir, "artwork.json", doc("Came in").as_bytes());
        } else if dir == frame_written {
            put(dir, "timelapse/frame-000001.jpg", b"a new frame");
        }
    })));
    sweep_unsaved(&root, now);
    sweep_hook::on_taking(None);
    assert_eq!(fs::read_to_string(saved_into.join("artwork.json")).unwrap(), doc("Came in"));
    assert!(saved_into.join("timelapse/frame-000000.jpg").is_file());
    assert_eq!(fs::read(framed.join("timelapse/frame-000001.jpg")).unwrap(), b"a new frame");
    assert!(framed.join("timelapse/frame-000000.jpg").is_file() && framed.join(UNSAVED).is_file());
    assert!(passing(&root).is_empty(), "left under a passing name: {:?}", passing(&root));
    let mut shown: Vec<String> = open(&root)
        .list(None)
        .into_iter()
        .filter_map(|e| match e {
            GalleryEntry::Artwork { artwork } => Some(artwork.name),
            GalleryEntry::Stack { .. } => None,
        })
        .collect();
    shown.sort();
    assert_eq!(shown, ["Came in"]);
    let _ = fs::remove_dir_all(&root);
}

/// What a sweep cut short left under a passing name (`.<name>.gone`) is settled as the gallery
/// next opens: taken away if it is still a folder a new canvas left a week ago (a frame in it or
/// not: it was being taken away), left a while yet if it changed lately, put back under its name
/// if it holds anything else (and the name is free), and left as it is if the name is taken. A
/// folder of another such name is never touched.
#[test]
fn folders_left_under_a_passing_name_are_settled_as_the_gallery_next_opens() {
    let root = root("passing");
    let now = SystemTime::now();
    let gone = |name: &str| root.join(format!(".{name}.gone"));
    let fresh: Vec<String> = (0..5).map(|_| crate::gallery::fresh_name()).collect();
    // left a week ago, whole, and with only its note left
    let whole = gone(&fresh[0]);
    put(&whole, UNSAVED, b"1");
    put(&whole, "timelapse/frame-000000.jpg", b"frame");
    let only_note = gone(&fresh[1]);
    put(&only_note, UNSAVED, b"1");
    fs::create_dir_all(only_note.join("timelapse")).unwrap();
    // changed lately
    let lately = gone(&fresh[2]);
    put(&lately, UNSAVED, b"1");
    put(&lately, "timelapse/frame-000000.jpg", b"frame");
    // saved into as it was taken, not put back: back under its name
    let came = gone(&fresh[3]);
    put(&came, UNSAVED, b"1");
    put(&came, "timelapse/frame-000000.jpg", b"frame");
    put(&came, "artwork.json", doc("Came in").as_bytes());
    // the same, its name taken since
    let taken = gone(&fresh[4]);
    put(&taken, "layers/1.png", b"layer");
    put(&root.join(&fresh[4]), "artwork.json", doc("Took its name").as_bytes());
    // other names
    // (in capitals: another name than any here, as some storage reads names either way)
    let others =
        [root.join(".My sketches.gone"), root.join(format!(".{}.gone", crate::gallery::fresh_name().to_uppercase()))];
    for other in &others {
        put(other, UNSAVED, b"1");
        put(other, "timelapse/frame-000000.jpg", b"frame");
    }
    for dir in [&whole, &only_note, &came, &taken, &others[0], &others[1]] {
        age(dir, now - 30 * DAY);
    }
    let (lately_before, taken_before) = (tree(&lately), tree(&taken));
    let others_before: Vec<_> = others.iter().map(|d| tree(d)).collect();
    let store = open(&root);
    assert!(!whole.exists() && !only_note.exists(), "left a week ago, kept");
    assert_eq!(tree(&lately), lately_before, "changed lately, not left as it was");
    assert!(!came.exists() && root.join(&fresh[3]).join("artwork.json").is_file(), "not put back under its name");
    assert_eq!(tree(&taken), taken_before, "its name taken, changed");
    for (other, before) in others.iter().zip(&others_before) {
        assert_eq!(&tree(other), before, "{}: touched", other.display());
    }
    let mut shown: Vec<String> = store
        .list(None)
        .into_iter()
        .filter_map(|e| match e {
            GalleryEntry::Artwork { artwork } => Some(artwork.name),
            GalleryEntry::Stack { .. } => None,
        })
        .collect();
    shown.sort();
    assert_eq!(shown, ["Came in", "Took its name"]);
    let _ = fs::remove_dir_all(&root);
}

/// An import another run of the app is making now (a second window on a computer) holds its note,
/// and is never taken away while it does, however old what it has written is; one whose note no run
/// holds goes once nothing in it has changed for a day (a note that can't be held: an earlier
/// version's, one synced from another computer), never sooner, nor while its times are ahead of the
/// clock.
#[test]
fn an_import_another_run_holds_is_never_taken_away_and_an_ended_one_goes_a_day_on() {
    let root = root("imports");
    let store = open(&root);
    let half = |note: &str| {
        let dir = PathBuf::from(store.new_folder(None));
        put(&dir, "layers/1.png", b"layer");
        put(&dir, note, b"1");
        dir
    };
    let held_now = half("making.run");
    let ended = half("making.run");
    let earlier = half("import.run");
    let now = SystemTime::now();
    // another run holding its note (as `Importing` does), what it wrote a month old
    let hold = fs::File::open(held_now.join("making.run")).unwrap();
    hold.lock_shared().unwrap();
    age(&held_now, now - 30 * DAY);
    let sweep = |at: SystemTime| ArtworkStore::opened_at(root.clone(), at);
    sweep(now + Duration::from_secs(23 * 60 * 60));
    sweep(now - Duration::from_secs(2 * 60 * 60));
    let left: Vec<bool> = [&held_now, &ended, &earlier].iter().map(|d| d.exists()).collect();
    assert_eq!(left, [true, true, true], "taken away within the day, or while held");
    sweep(now + DAY + Duration::from_secs(60));
    let left: Vec<bool> = [&held_now, &ended, &earlier].iter().map(|d| d.exists()).collect();
    println!("a day on: held by a run {}, ended {}, an earlier version's {}", left[0], left[1], left[2]);
    assert_eq!(left, [true, false, false]);
    // let go (its run ended): it goes as any other
    drop(hold);
    sweep(now);
    assert!(!held_now.exists());
    let _ = fs::remove_dir_all(&root);
}

/// An import holds its note from its start to its end, however it ends: one given up lets it go
/// (taken away by the app, or by the gallery a day on), one done takes it away.
#[test]
fn an_import_holds_its_note_from_its_start_to_its_end() {
    let root = root("import-hold");
    let held = |dir: &Path| {
        fs::File::open(dir.join("making.run")).is_ok_and(|f| matches!(f.try_lock(), Err(fs::TryLockError::WouldBlock)))
    };
    let done = root.join("done");
    let importing = crate::gallery::Importing::begin(&done).unwrap();
    assert!(held(&done), "not held as it goes on");
    assert_eq!(fs::read_to_string(done.join("making.run")).unwrap(), std::process::id().to_string(), "doesn't read");
    assert!(importing.done());
    assert!(!done.join("making.run").exists());
    let given_up = root.join("given-up");
    let importing = crate::gallery::Importing::begin(&given_up).unwrap();
    drop(importing);
    assert!(given_up.join("making.run").exists() && !held(&given_up), "held once given up");
    fs::remove_dir_all(&given_up).unwrap();
    let _ = fs::remove_dir_all(&root);
}

/// The home screen's widget reads the gallery after every save, the app's gallery open: its store
/// sweeps nothing (a folder left a week ago, an import an ended run left half made, a passing name
/// a sweep left all stay for the app's own), and reads the artwork changed last as the app's does.
#[test]
fn the_widgets_store_reads_the_gallery_and_takes_nothing_away() {
    let root = root("widget");
    let store = open(&root);
    let now = SystemTime::now();
    let saved = PathBuf::from(store.new_folder(None));
    put(&saved, "artwork.json", doc("Saved").as_bytes());
    let unsaved = left(&store, None);
    let half = PathBuf::from(store.new_folder(None));
    put(&half, "layers/1.png", b"layer");
    put(&half, "making.run", b"1");
    let passing = root.join(format!(".{}.gone", crate::gallery::fresh_name()));
    put(&passing, UNSAVED, b"1");
    put(&passing, "timelapse/frame-000000.jpg", b"frame");
    for dir in [&saved, &unsaved, &half, &passing] {
        age(dir, now - 30 * DAY);
    }
    let before: Vec<_> = [&unsaved, &half, &passing].iter().map(|d| tree(d)).collect();
    let widget = ArtworkStore::for_reading(root.to_string_lossy().into_owned());
    assert_eq!(widget.most_recent().map(|a| a.name).as_deref(), Some("Saved"));
    let after: Vec<_> = [&unsaved, &half, &passing].iter().map(|d| tree(d)).collect();
    assert_eq!(after, before, "the widget's store took something away");
    // the app's own does
    let app = open(&root);
    assert!(!unsaved.exists() && !half.exists() && !passing.exists());
    assert_eq!(app.most_recent().map(|a| a.name).as_deref(), Some("Saved"));
    let _ = fs::remove_dir_all(&root);
}

/// The exact Mini Recent Android route constructs a second store with for_reading. Its published
/// winner must be selected without pruning Mini's empty stack, normalizing either order file,
/// publishing an interrupted save or re-naming a lost stack. A normal opened-store most_recent
/// (widget tap, iPad) is observational too.
#[test]
fn mini_recent_widget_observes_published_artwork_without_touching_any_gallery_bytes() {
    let root = root("mini-recent-observation");
    let phone = ArtworkStore::open_keeping_empty_stacks(root.to_string_lossy().into_owned());
    let empty = PathBuf::from(phone.stack(Vec::new()));
    phone.rename_stack(empty.to_string_lossy().into_owned(), "Retained ideas".into());
    let old = PathBuf::from(phone.new_folder(None));
    put(&old, "artwork.json", doc("Old").as_bytes());
    let latest = PathBuf::from(phone.new_folder(None));
    put(&latest, "artwork.json", doc("Published latest").as_bytes());
    let group = PathBuf::from(phone.stack(vec![latest.to_string_lossy().into_owned()]));
    let new = group.join(latest.file_name().unwrap());
    let now = SystemTime::now();
    age(&old, now - 2 * DAY);
    age(&new, now - DAY);
    let cut = PathBuf::from(phone.new_folder(None));
    put(&cut, "artwork.3.tmp", doc("Unpublished first save").as_bytes());
    let hidden = PathBuf::from(phone.new_folder(None));
    put(&hidden, "artwork.json", doc("Lost name child").as_bytes());
    let lost = PathBuf::from(phone.stack(vec![hidden.to_string_lossy().into_owned()]));
    fs::remove_file(lost.join("stack.json")).unwrap();
    // Stale order and deliberately missing empty order: observations must not fix either.
    put(&root, "order.txt", format!("never-there\n{}\n", old.file_name().unwrap().to_string_lossy()).as_bytes());
    put(&group, "order.txt", b"missing-child\n");
    put(&lost, "order.txt", b"not-touched\n");
    fs::remove_file(empty.join("order.txt")).unwrap();
    let before = tree(&root);
    let widget = ArtworkStore::for_reading(root.to_string_lossy().into_owned());
    // This is the actual Android widget call (not a substitute list invocation). The old
    // implementation removes the empty stack on this exact call, deterministically.
    let first = widget.most_recent().expect("a published artwork");
    assert!(empty.join("stack.json").is_file(), "the Recent widget deleted the Mini empty stack");
    assert_eq!(tree(&root), before, "the Recent widget changed saved Gallery bytes");
    assert_eq!(Path::new(&first.dir), new.as_path());
    assert!(widget.list(None).iter().any(|e| matches!(e, GalleryEntry::Stack { dir, name, artworks }
        if Path::new(dir) == empty.as_path() && name == "Retained ideas" && artworks.is_empty())));
    for _ in 0..3 {
        for store in [&widget, &phone] {
            let recent = store.most_recent().expect("a published artwork");
            assert_eq!(Path::new(&recent.dir), new.as_path());
            assert_eq!(recent.name, "Published latest");
        }
        assert_eq!(tree(&root), before, "a Recent traversal changed Gallery bytes or names");
    }
    // The user actively opens the Mini Gallery: maintenance of a complete local list remains,
    // including the recoverable first save and missing stack marker, but its empty stack stays.
    let entries = phone.list(None);
    assert!(
        entries
            .iter()
            .any(|e| matches!(e, GalleryEntry::Artwork { artwork } if artwork.name == "Unpublished first save"))
    );
    assert!(cut.join("artwork.json").is_file());
    assert!(lost.join("stack.json").is_file());
    assert!(empty.join("stack.json").is_file());
    assert_ne!(tree(&root), before);
    fs::remove_dir_all(&root).unwrap();
}

/// An explicit Full list keeps its old empty-stack policy only for a real, complete, app-created
/// stack containing the owned metadata alone. Neither extra files nor hidden folders are erased.
#[test]
fn full_explicit_pruning_keeps_unowned_extra_or_unreadable_stack_content() {
    let root = root("full-safe-empty-prune");
    let app = open(&root);
    let old = PathBuf::from(app.stack(Vec::new()));
    let unknown = PathBuf::from(app.stack(Vec::new()));
    put(&unknown, "notes.txt", b"preserve these bytes");
    let hidden = PathBuf::from(app.stack(Vec::new()));
    put(&hidden, &format!(".{}.deleted/artwork.json", crate::gallery::fresh_name()), b"preserve hidden");
    let malformed = PathBuf::from(app.stack(Vec::new()));
    put(&malformed, "stack.json", b"invalid");
    let foreign_named = root.join("someone else's folder");
    put(&foreign_named, "stack.json", br#"{"name":"Foreign empty"}"#);
    let forward = PathBuf::from(app.stack(Vec::new()));
    put(&forward, "stack.json", br#"{"name":"Future","other":"keep"}"#);
    let hold = [&unknown, &hidden, &malformed, &foreign_named, &forward];
    let before: Vec<_> = hold.iter().map(|d| tree(d)).collect();

    // Recency on an opened Full store must not trigger the Full empty-stack pruning policy.
    assert!(app.most_recent().is_none());
    assert!(old.is_dir());
    app.list(None);
    assert!(!old.exists(), "complete explicit Full listing no longer prunes a genuinely empty stack");
    for (d, before) in hold.iter().zip(before) {
        assert!(d.is_dir(), "uncertain stack was removed: {d:?}");
        // Normalizing its own order is allowed only with a complete valid named stack; the
        // unknown/pending content itself remains byte-identical.
        let bytes = tree(d);
        for entry in before.iter().filter(|(n, _)| n != "order.txt") {
            assert!(bytes.contains(entry), "{d:?} lost {entry:?}");
        }
    }
    fs::remove_dir_all(&root).unwrap();
}

/// Inject a partial root (exactly the production dropped-entry branch) and a partial child scan,
/// then verify that both are observational even when the caller owns an opened Full Gallery.
#[test]
fn partial_root_or_stack_enumeration_never_prunes_repairs_or_rewrites_order() {
    use crate::gallery::listing_hook::with_missing;
    let root = root("partial-observation");
    let app = open(&root);
    let empty = PathBuf::from(app.stack(Vec::new()));
    let saved = PathBuf::from(app.new_folder(None));
    put(&saved, "artwork.json", doc("Do not lose").as_bytes());
    let stack = PathBuf::from(app.stack(vec![saved.to_string_lossy().into_owned()]));
    let inside = stack.join(saved.file_name().unwrap());
    let cut = PathBuf::from(app.new_folder(None));
    put(&cut, "artwork.3.tmp", doc("Recover later").as_bytes());
    put(&root, "order.txt", b"missing-root-name\n");
    put(&stack, "order.txt", b"missing-stack-name\n");
    let before = tree(&root);

    with_missing(&root, stack.file_name().unwrap(), || {
        app.list(None);
    });
    assert_eq!(tree(&root), before, "partial root listing mutated a different still-visible entry");
    with_missing(&stack, inside.file_name().unwrap(), || {
        app.list(Some(stack.to_string_lossy().into_owned()));
        app.list(None);
    });
    assert_eq!(tree(&root), before, "partial stack listing was mistaken for empty");
    assert!(empty.is_dir() && inside.join("artwork.json").is_file() && cut.join("artwork.3.tmp").is_file());

    // Positive control: a genuinely complete explicit Full list repairs and prunes, keeping the
    // real artwork and retaining the recorded presence of its stack.
    let entries = app.list(None);
    assert!(!empty.exists() && cut.join("artwork.json").is_file() && inside.join("artwork.json").is_file());
    assert!(entries.iter().any(|e| matches!(e, GalleryEntry::Stack { dir, artworks, .. }
        if Path::new(dir) == stack.as_path() && artworks.len() == 1 && artworks[0].name == "Do not lose")));
    assert_ne!(tree(&root), before);
    fs::remove_dir_all(&root).unwrap();
}

/// A newer interrupted save can be completely valid but temporarily unreadable.
/// A failed read is not a malformed document and may not authorize an older promotion.
#[test]
fn interrupted_first_save_read_refusal_preserves_all_candidates_notes_and_order() {
    use crate::project::recovery_read_hook::with_error;
    use std::io::ErrorKind;
    let root = root("first-save-read-refusal");
    let app = open(&root);
    let visible = PathBuf::from(app.new_folder(None));
    put(&visible, "artwork.json", doc("Already saved").as_bytes()); // i18n: literal — native fixture
    let stack = PathBuf::from(app.stack(vec![visible.to_string_lossy().into_owned()]));
    // Establish the ordinary persistent Windows order leases before the
    // byte-for-byte refusal snapshot (the order content below is deliberate).
    app.list(None);
    app.list(Some(stack.to_string_lossy().into_owned()));
    let empty = PathBuf::from(app.stack(Vec::new()));
    let cut = PathBuf::from(app.new_folder(Some(stack.to_string_lossy().into_owned())));
    let older_doc = doc("Older complete"); // i18n: literal — native fixture
    let newer_doc = doc("Newest complete"); // i18n: literal — native fixture
    let old_layer = crate::project::png_of(2, 1, &[255, 0, 0, 255, 255, 0, 0, 255]).unwrap();
    let new_layer = crate::project::png_of(2, 1, &[0, 0, 255, 255, 0, 0, 255, 255]).unwrap();
    put(&cut, "layers/1.png.2.tmp", &old_layer);
    put(&cut, "artwork.json.3.tmp", older_doc.as_bytes());
    put(&cut, "layers/1.png.8.tmp", &new_layer);
    put(&cut, "artwork.json.9.tmp", newer_doc.as_bytes());
    put(&root, "order.txt", b"old-root-order\n");
    put(&stack, "order.txt", b"old-stack-order\n");
    let newest = cut.join("artwork.json.9.tmp");
    let before = tree(&root);
    let shown = |entries: Vec<GalleryEntry>| {
        entries.iter().any(|e| {
            matches!(e, GalleryEntry::Artwork { artwork }
            if Path::new(&artwork.dir) == cut.as_path())
        })
    };
    // Same regular file and complete directory enumeration. Only the
    // real candidate read returns a synthetic native PermissionDenied,
    // independently of the test account's privileges.
    with_error(&newest, 0, ErrorKind::PermissionDenied, || {
        assert!(!shown(app.list(Some(stack.to_string_lossy().into_owned()))));
        app.list(None);
        assert_eq!(app.recover_lost_artworks(), 0);
    });
    assert_eq!(tree(&root), before);
    assert!(empty.is_dir() && cut.join(UNSAVED).is_file() && !cut.join("artwork.json").exists());

    // A refusal arriving only after the observational maintenance preflight
    // also cannot authorize an older document or that stack's order write.
    with_error(&newest, 1, ErrorKind::Other, || {
        assert!(!shown(app.list(Some(stack.to_string_lossy().into_owned()))));
    });
    assert_eq!(tree(&root), before);
    // The actual read succeeded on retry: the exact newer save, including
    // its corresponding staged layer, becomes visible and the note goes.
    assert!(shown(app.list(Some(stack.to_string_lossy().into_owned()))));
    assert_eq!(fs::read(cut.join("artwork.json")).unwrap(), newer_doc.as_bytes());
    assert_eq!(fs::read(cut.join("layers/1.png")).unwrap(), new_layer);
    assert_eq!(fs::read(cut.join("artwork.json.3.tmp")).unwrap(), older_doc.as_bytes());
    assert_eq!(fs::read(cut.join("layers/1.png.2.tmp")).unwrap(), old_layer);
    assert!(!cut.join(UNSAVED).exists());

    // Positive malformed fallback: a positively read but broken newer
    // record may be skipped, and only the older save's files published.
    let fallback = PathBuf::from(app.new_folder(Some(stack.to_string_lossy().into_owned())));
    put(&fallback, "artwork.json.3.tmp", older_doc.as_bytes());
    put(&fallback, "layers/1.png.2.tmp", &old_layer);
    put(&fallback, "artwork.json.9.tmp", b"{\"name\":");
    put(&fallback, "layers/1.png.8.tmp", &new_layer);
    let entries = app.list(Some(stack.to_string_lossy().into_owned()));
    assert!(entries.iter().any(|e| matches!(e, GalleryEntry::Artwork { artwork }
        if Path::new(&artwork.dir) == fallback.as_path() && artwork.name == "Older complete"))); // i18n: literal — native fixture
    assert_eq!(fs::read(fallback.join("artwork.json")).unwrap(), older_doc.as_bytes());
    assert_eq!(fs::read(fallback.join("layers/1.png")).unwrap(), old_layer);
    assert_eq!(fs::read(fallback.join("artwork.json.9.tmp")).unwrap(), b"{\"name\":");
    assert_eq!(fs::read(fallback.join("layers/1.png.8.tmp")).unwrap(), new_layer);

    // An unavailable *older* candidate does not block a known complete
    // newer numeric record. The legacy singleton, with no layers folder,
    // still repairs only after an actual successful read.
    let older_unavailable = PathBuf::from(app.new_folder(Some(stack.to_string_lossy().into_owned())));
    put(&older_unavailable, "artwork.json.3.tmp", older_doc.as_bytes());
    put(&older_unavailable, "artwork.json.9.tmp", newer_doc.as_bytes());
    with_error(&older_unavailable.join("artwork.json.3.tmp"), 0, ErrorKind::PermissionDenied, || {
        app.list(Some(stack.to_string_lossy().into_owned()));
    });
    assert_eq!(fs::read(older_unavailable.join("artwork.json")).unwrap(), newer_doc.as_bytes());
    let legacy = PathBuf::from(app.new_folder(None));
    put(&legacy, "artwork.7.tmp", doc("Legacy singleton").as_bytes()); // i18n: literal — native fixture
    let before = tree(&root);
    with_error(&legacy.join("artwork.7.tmp"), 0, ErrorKind::PermissionDenied, || {
        app.list(None);
        assert_eq!(app.recover_lost_artworks(), 0);
    });
    assert_eq!(tree(&root), before);
    assert!(!legacy.join("artwork.json").exists() && legacy.join(UNSAVED).is_file());
    app.list(None);
    assert_eq!(fs::read(legacy.join("artwork.json")).unwrap(), doc("Legacy singleton").as_bytes()); // i18n: literal — native fixture
    assert!(!legacy.join(UNSAVED).exists());

    // The actual project owner also distinguishes an existing invalid
    // layers location from the legitimate absent directory above.
    let blocked = PathBuf::from(app.new_folder(None));
    put(&blocked, "artwork.json.3.tmp", older_doc.as_bytes());
    put(&blocked, "layers", b"not an empty layers directory"); // i18n: literal — fixture bytes
    let before = tree(&blocked);
    assert!(crate::project::first_save_available(&blocked).is_err());
    assert!(crate::project::finish_first_save(&blocked).is_err());
    assert_eq!(tree(&blocked), before);
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn explicit_recovery_only_mends_a_read_damaged_document_and_checks_newest_fallback() {
    use crate::project::recovery_read_hook::with_error;
    use std::io::ErrorKind;
    let root = root("recovery-read-refusal");
    let app = open(&root);
    let source = PathBuf::from(app.new_folder(None));
    let current = source.join("artwork.json");
    let older = source.join("artwork.json.3.tmp");
    let newest = source.join("artwork.json.9.tmp");
    let original = doc("Current saved"); // i18n: literal — native fixture
    let prior = doc("Recover older"); // i18n: literal — native fixture
    let later = doc("Recover later"); // i18n: literal — native fixture
    put(&source, "artwork.json", original.as_bytes());
    app.list(None);
    put(&source, "artwork.json.3.tmp", prior.as_bytes());
    put(&source, "artwork.json.9.tmp", later.as_bytes());
    let now = SystemTime::now();
    set_changed(&older, now - 2 * DAY);
    set_changed(&newest, now - DAY);
    put(&root, "order.txt", b"old-root-order\n");
    let before = tree(&root);
    with_error(&current, 0, ErrorKind::PermissionDenied, || {
        app.list(None);
        assert_eq!(app.recover_lost_artworks(), 0);
    });
    assert_eq!(tree(&root), before);
    assert!(!source.join("artwork.json.damaged").exists());

    // Now the current bytes really are damaged, but a valid newest fallback
    // cannot be opened. Preserve even the damaged current file exactly.
    let damaged = b"{\"name\":";
    fs::write(&current, damaged).unwrap();
    let before = tree(&root);
    with_error(&newest, 0, ErrorKind::PermissionDenied, || {
        assert_eq!(app.recover_lost_artworks(), 0);
    });
    assert_eq!(tree(&root), before);
    // The same error after successful observational inventory must not
    // turn into a fallback or create a persistent empty Recovered stack.
    with_error(&newest, 1, ErrorKind::Other, || {
        assert_eq!(app.recover_lost_artworks(), 0);
    });
    assert_eq!(tree(&root), before);

    // Successfully reading malformed newest bytes permits the existing
    // mtime-based fallback. The genuinely damaged current document is
    // retained separately, with the old valid one in the recovered artwork.
    let torn = b"{\"document\":";
    fs::write(&newest, torn).unwrap();
    set_changed(&newest, now);
    assert_eq!(app.recover_lost_artworks(), 1);
    let restored = app
        .list(None)
        .into_iter()
        .find_map(|e| match e {
            GalleryEntry::Stack { artworks, .. } => artworks.into_iter().find(|a| a.name == "Recover older"), // i18n: literal — native fixture
            _ => None,
        })
        .expect("the actual recovered artwork"); // i18n: literal — native fixture
    let restored = PathBuf::from(restored.dir);
    assert_eq!(fs::read(restored.join("artwork.json")).unwrap(), prior.as_bytes());
    assert_eq!(fs::read(restored.join("artwork.json.damaged")).unwrap(), damaged);
    assert_eq!(fs::read(restored.join("artwork.json.9.tmp")).unwrap(), torn);
    fs::remove_dir_all(&root).unwrap();
}

#[cfg(unix)]
#[test]
fn damaged_recovery_keeps_original_admitted_candidate_and_current_marker() {
    use crate::gallery::mend_hook::{self, Point};
    let root = self::root("mend-original-owner");
    let app = open(&root);
    let source = PathBuf::from(app.new_folder(None));
    let current = source.join("artwork.json");
    let staged = source.join("artwork.json.9.tmp");
    let aside = source.join("artwork.json.damaged");
    let original = doc("Recovery A"); // i18n: literal — native fixture
    let replacement = doc("Recovery B"); // i18n: literal — native fixture
    assert_eq!(original.len(), replacement.len());
    let torn = b"{\"name\":";
    fs::write(&current, torn).unwrap();
    fs::write(&staged, original.as_bytes()).unwrap();
    let modified = fs::metadata(&staged).unwrap().modified().unwrap();
    let order = b"original-order-withholding-repair\n";
    fs::write(root.join("order.txt"), order).unwrap();

    // The actual discovery phase admitted the first saved marker. A
    // valid different marker at the same name/mtime before mutation
    // cannot silently become that recovery's selected evidence.
    let retired = root.join("retained-original-stage");
    let original_path = staged.clone();
    let retained_path = retired.clone();
    let newer = replacement.clone();
    let refused = mend_hook::at(
        &source,
        Point::BeforeRead,
        move || {
            fs::rename(&original_path, &retained_path).unwrap();
            fs::write(&original_path, newer.as_bytes()).unwrap();
            set_changed(&original_path, modified);
        },
        || app.recover_lost_artworks(),
    );
    assert_eq!(refused, 0);
    assert_eq!(fs::read(&current).unwrap(), torn);
    assert!(!aside.exists());
    assert_eq!(fs::read(&staged).unwrap(), replacement.as_bytes());
    assert_eq!(fs::read(&retired).unwrap(), original.as_bytes());
    assert_eq!(fs::read(root.join("order.txt")).unwrap(), order);

    // Explicit fresh recovery admits the new valid exact marker instead;
    // genuine damaged bytes and previously retained evidence both survive.
    assert_eq!(app.recover_lost_artworks(), 1);
    let made = app
        .list(None)
        .into_iter()
        .find_map(|entry| match entry {
            GalleryEntry::Stack { artworks, .. } => artworks.into_iter().find(|a| a.name == "Recovery B"), // i18n: literal — native fixture
            _ => None,
        })
        .expect("actual newly reviewed Recovery artwork"); // i18n: literal — native fixture
    let made = PathBuf::from(made.dir);
    assert_eq!(fs::read(made.join("artwork.json")).unwrap(), replacement.as_bytes());
    assert_eq!(fs::read(made.join("artwork.json.damaged")).unwrap(), torn);
    assert_eq!(fs::read(&retired).unwrap(), original.as_bytes());
    fs::remove_dir_all(&root).unwrap();

    // Replacing the current document after both actual reads likewise
    // cannot displace a now-readable independent artwork as "damaged".
    let root = self::root("mend-current-owner");
    let app = open(&root);
    let source = PathBuf::from(app.new_folder(None));
    let current = source.join("artwork.json");
    let staged = source.join("artwork.json.9.tmp");
    let aside = source.join("artwork.json.damaged");
    fs::write(&current, torn).unwrap();
    fs::write(&staged, original.as_bytes()).unwrap();
    fs::write(root.join("order.txt"), order).unwrap();
    let retired = root.join("retained-original-current");
    let old = current.clone();
    let kept = retired.clone();
    let fresh = replacement.clone();
    assert_eq!(
        mend_hook::at(
            &source,
            Point::BeforePublish,
            move || {
                fs::rename(&old, &kept).unwrap();
                fs::write(&old, fresh.as_bytes()).unwrap();
            },
            || app.recover_lost_artworks(),
        ),
        0
    );
    assert_eq!(fs::read(&current).unwrap(), replacement.as_bytes());
    assert_eq!(fs::read(&staged).unwrap(), original.as_bytes());
    assert_eq!(fs::read(&retired).unwrap(), torn);
    assert!(!aside.exists());
    assert_eq!(fs::read(root.join("order.txt")).unwrap(), order);
    assert_eq!(app.recover_lost_artworks(), 0, "a now-visible artwork is not moved");
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn damaged_recovery_does_not_ignore_changed_or_unavailable_newer_evidence() {
    use crate::gallery::mend_hook::{self, Point};
    use crate::project::recovery_read_hook::with_error;
    let root = self::root("mend-newer-evidence");
    let app = open(&root);
    let source = PathBuf::from(app.new_folder(None));
    let damaged = b"{\"name\":";
    let torn = b"{\"document\":";
    let old = doc("Older whole"); // i18n: literal — native fixture
    let newest = doc("Newer whole"); // i18n: literal — native fixture
    let current = source.join("artwork.json");
    let older = source.join("artwork.json.3.tmp");
    let most = source.join("artwork.json.9.tmp");
    fs::write(&current, damaged).unwrap();
    fs::write(&older, old.as_bytes()).unwrap();
    fs::write(&most, torn).unwrap();
    let now = SystemTime::now();
    set_changed(&older, now - DAY);
    set_changed(&most, now);
    let order = b"keep-unmodified-recovery-order\n";
    fs::write(root.join("order.txt"), order).unwrap();
    let before = tree(&root);

    // Discovery really read malformed newest bytes before selecting the
    // older marker. The independent mutation read must not ignore a later
    // I/O refusal of that newer evidence.
    with_error(&most, 1, std::io::ErrorKind::Other, || {
        assert_eq!(app.recover_lost_artworks(), 0);
    });
    assert_eq!(tree(&root), before);
    let newer_path = most.clone();
    let became_whole = newest.clone();
    assert_eq!(
        mend_hook::at(
            &source,
            Point::BeforeRead,
            move || {
                fs::write(&newer_path, became_whole.as_bytes()).unwrap();
                set_changed(&newer_path, now);
            },
            || app.recover_lost_artworks(),
        ),
        0
    );
    assert_eq!(fs::read(&current).unwrap(), damaged);
    assert_eq!(fs::read(&older).unwrap(), old.as_bytes());
    assert_eq!(fs::read(&most).unwrap(), newest.as_bytes());
    assert!(!source.join("artwork.json.damaged").exists());
    assert_eq!(fs::read(root.join("order.txt")).unwrap(), order);

    // A new explicit recovery chooses the now-whole newer marker.
    assert_eq!(app.recover_lost_artworks(), 1);
    let made = app
        .list(None)
        .into_iter()
        .find_map(|entry| match entry {
            GalleryEntry::Stack { artworks, .. } => artworks.into_iter().find(|a| a.name == "Newer whole"), // i18n: literal — native fixture
            _ => None,
        })
        .expect("fresh newer evidence"); // i18n: literal — native fixture
    let made = PathBuf::from(made.dir);
    assert_eq!(fs::read(made.join("artwork.json")).unwrap(), newest.as_bytes());
    assert_eq!(fs::read(made.join("artwork.json.damaged")).unwrap(), damaged);
    assert_eq!(fs::read(made.join("artwork.json.3.tmp")).unwrap(), old.as_bytes());
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn damaged_recovery_exclusive_moves_preserve_foreign_destinations_and_checked_rollback() {
    use crate::gallery::mend_hook::{self, Point};
    let torn = b"{\"name\":";
    let staged_doc = doc("Reviewed recovery"); // i18n: literal — native fixture
    let other_name = "Independent artwork"; // i18n: literal — native fixture
    let other = doc(other_name);
    let order = b"withhold-order-after-recovery-refusal\n";

    // A late foreign .damaged entry must never be overwritten, even if
    // the current file really was read as malformed.
    let root = self::root("mend-aside-conflict");
    let app = open(&root);
    let source = PathBuf::from(app.new_folder(None));
    let current = source.join("artwork.json");
    let staged = source.join("artwork.json.9.tmp");
    let aside = source.join("artwork.json.damaged");
    fs::write(&current, torn).unwrap();
    fs::write(&staged, staged_doc.as_bytes()).unwrap();
    fs::write(root.join("order.txt"), order).unwrap();
    let occupied = aside.clone();
    assert_eq!(
        mend_hook::at(
            &source,
            Point::BeforePublish,
            move || fs::write(&occupied, b"unrelated retained evidence").unwrap(), // i18n: literal — native fixture
            || app.recover_lost_artworks(),
        ),
        0
    );
    assert_eq!(fs::read(&current).unwrap(), torn);
    assert_eq!(fs::read(&staged).unwrap(), staged_doc.as_bytes());
    assert_eq!(fs::read(&aside).unwrap(), b"unrelated retained evidence");
    assert_eq!(fs::read(root.join("order.txt")).unwrap(), order);
    fs::remove_dir_all(&root).unwrap();

    // A new currently saved document arrives after the old malformed
    // member was exclusively put aside. Neither promotion nor rollback
    // may replace the independent final name.
    let root = self::root("mend-final-conflict");
    let app = open(&root);
    let source = PathBuf::from(app.new_folder(None));
    let current = source.join("artwork.json");
    let staged = source.join("artwork.json.9.tmp");
    let aside = source.join("artwork.json.damaged");
    fs::write(&current, torn).unwrap();
    fs::write(&staged, staged_doc.as_bytes()).unwrap();
    fs::write(root.join("order.txt"), order).unwrap();
    let occupied = current.clone();
    let external = other.clone();
    assert_eq!(
        mend_hook::at(
            &source,
            Point::AfterAside,
            move || fs::write(&occupied, external.as_bytes()).unwrap(),
            || app.recover_lost_artworks(),
        ),
        0
    );
    assert_eq!(fs::read(&current).unwrap(), other.as_bytes());
    assert_eq!(fs::read(&staged).unwrap(), staged_doc.as_bytes());
    assert_eq!(fs::read(&aside).unwrap(), torn);
    assert_eq!(fs::read(root.join("order.txt")).unwrap(), order);
    fs::remove_dir_all(&root).unwrap();

    #[cfg(unix)]
    {
        // A late selected-file identity refusal, with no other final
        // occupant, may put back only the exact retained damaged member.
        let root = self::root("mend-exact-rollback");
        let app = open(&root);
        let source = PathBuf::from(app.new_folder(None));
        let current = source.join("artwork.json");
        let staged = source.join("artwork.json.9.tmp");
        let aside = source.join("artwork.json.damaged");
        fs::write(&current, torn).unwrap();
        fs::write(&staged, staged_doc.as_bytes()).unwrap();
        fs::write(root.join("order.txt"), order).unwrap();
        let retired = root.join("retained-selected");
        let selected = staged.clone();
        let kept = retired.clone();
        let fresh = other.clone();
        assert_eq!(
            mend_hook::at(
                &source,
                Point::AfterAside,
                move || {
                    fs::rename(&selected, &kept).unwrap();
                    fs::write(&selected, fresh.as_bytes()).unwrap();
                },
                || app.recover_lost_artworks(),
            ),
            0
        );
        assert_eq!(fs::read(&current).unwrap(), torn);
        assert!(!aside.exists());
        assert_eq!(fs::read(&staged).unwrap(), other.as_bytes());
        assert_eq!(fs::read(&retired).unwrap(), staged_doc.as_bytes());
        assert_eq!(fs::read(root.join("order.txt")).unwrap(), order);
        assert_eq!(app.recover_lost_artworks(), 1);
        let made = app
            .list(None)
            .into_iter()
            .find_map(|entry| match entry {
                GalleryEntry::Stack { artworks, .. } => artworks.into_iter().find(|a| a.name == other_name),
                _ => None,
            })
            .expect("fresh reviewed recovery"); // i18n: literal — native fixture
        let made = PathBuf::from(made.dir);
        assert_eq!(fs::read(made.join("artwork.json")).unwrap(), other.as_bytes());
        assert_eq!(fs::read(made.join("artwork.json.damaged")).unwrap(), torn);
        assert_eq!(fs::read(&retired).unwrap(), staged_doc.as_bytes());
        fs::remove_dir_all(&root).unwrap();
    }
}

#[test]
fn recovery_late_read_refusal_keeps_prior_success_without_normalizing_order() {
    use crate::project::recovery_read_hook::with_error;
    let root = root("recovery-late-partial");
    let app = open(&root);
    let mut sources = [PathBuf::from(app.new_folder(None)), PathBuf::from(app.new_folder(None))];
    // The actual recovery inventory sorts local members by path.
    sources.sort();
    let [first, second] = sources;
    let torn = b"{\"name\":";
    let first_doc = doc("First repaired"); // i18n: literal — native fixture
    let second_doc = doc("Second pending"); // i18n: literal — native fixture
    for (source, document) in [(&first, &first_doc), (&second, &second_doc)] {
        put(source, "artwork.json", torn);
        put(source, "artwork.json.3.tmp", document.as_bytes());
    }
    let original_order = b"do-not-normalize-after-partial-recovery\n";
    put(&root, "order.txt", original_order);
    let second_before = tree(&second);
    // Discovery reads the second candidate successfully once; mutation
    // sees a refusal after one independent artwork has already moved.
    let moved =
        with_error(&second.join("artwork.json.3.tmp"), 1, std::io::ErrorKind::Other, || app.recover_lost_artworks());
    assert_eq!(moved, 1);
    assert_eq!(fs::read(root.join("order.txt")).unwrap(), original_order);
    assert_eq!(tree(&second), second_before);
    assert!(!first.exists());
    // Observe the actual moved source without a new maintaining list.
    let recovered = fs::read_dir(&root)
        .unwrap()
        .filter_map(Result::ok)
        .map(|e| e.path())
        .find(|p| p.join("stack.json").is_file())
        .unwrap()
        .join(first.file_name().unwrap());
    assert_eq!(fs::read(recovered.join("artwork.json")).unwrap(), first_doc.as_bytes());
    assert_eq!(fs::read(recovered.join("artwork.json.damaged")).unwrap(), torn);
    fs::remove_dir_all(&root).unwrap();
}

/// A caller-supplied folder is not permission to recover/normalize arbitrary external files; nor
/// may a symlink inside the actual Gallery become a stack or artwork entry.
#[test]
fn foreign_or_linked_listing_is_not_authority_to_read_or_repair_it() {
    let root = root("foreign-list");
    // Keep the actual sibling independently reachable even after the Gallery is removed.
    let foreign = root.parent().unwrap().join(format!("procraft-widget-foreign-{}", crate::gallery::fresh_name()));
    let via_parent = root.join("..").join(foreign.file_name().unwrap());
    put(&foreign, "stack.json", br#"{"name":"External"}"#);
    put(&foreign, "artwork/artwork.3.tmp", doc("Not local").as_bytes());
    put(&foreign, "order.txt", b"do not normalize\n");
    let app = open(&root);
    let empty = PathBuf::from(app.stack(Vec::new()));
    let before = tree(&foreign);
    assert!(!before.is_empty());
    let before_root = tree(&root);
    let widget = ArtworkStore::for_reading(root.to_string_lossy().into_owned());
    let absent = root.join("not-created");
    let unavailable = ArtworkStore::for_reading(absent.to_string_lossy().into_owned());
    assert!(unavailable.most_recent().is_none() && unavailable.list(None).is_empty() && !absent.exists());
    for store in [&app, &widget] {
        assert!(store.list(Some(foreign.to_string_lossy().into_owned())).is_empty());
        assert!(store.list(Some(via_parent.to_string_lossy().into_owned())).is_empty());
        assert!(store.list(Some(root.join("../").to_string_lossy().into_owned())).is_empty());
    }
    assert_eq!(tree(&foreign), before);
    assert_eq!(tree(&root), before_root, "foreign listing permitted root maintenance");
    let link = root.join(crate::gallery::fresh_name());
    if dir_link(&foreign, &link) {
        assert_eq!(fs::canonicalize(&link).unwrap(), fs::canonicalize(&foreign).unwrap());
        let before_root = tree(&root);
        for store in [&app, &widget] {
            assert!(store.list(Some(link.to_string_lossy().into_owned())).is_empty());
        }
        app.list(None);
        assert_eq!(tree(&foreign), before);
        assert_eq!(tree(&root), before_root, "linked/foreign entry permitted root maintenance");
        assert!(empty.exists());
    }
    fs::remove_dir_all(&root).unwrap();
    assert_eq!(tree(&foreign), before, "Gallery cleanup changed its foreign sibling");
    fs::remove_dir_all(&foreign).unwrap();
}
