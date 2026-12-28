//! A plugin's folder kept as a sync app keeps one between devices: packages written whole and
//! named after their artworks, never over a file the app didn't write; what changed there brought
//! in, both kept when both changed; nothing in the folder ever taken away; a folder out of reach
//! told once; and nothing at all with the plugin off.
//!
//! Most run twice ([`on_both`]): on a version 1 plugin made as the app's Storage folder was, the
//! app doing the work (this module), and on the version 2 Storage folder the app comes with, doing
//! it itself through the app's generic methods.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use menrva_engine::document::Document;
use serde_json::json;

use super::*;
use crate::gallery::{ArtworkStore, GalleryEntry};
use crate::plugin_file::sha256;
use crate::plugin_file::tests::pack;
use crate::plugin_run::MODULE;
use crate::plugins::PluginControl;

pub(crate) const ID: &str = "io.github.artcraftandroid.storage-folder";

/// Which Storage folder a test's app runs: version 1's, the app doing the work, or the version 2
/// one the app comes with, doing it itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Edition {
    V1,
    V2,
}

std::thread_local! {
    static EDITION: std::cell::Cell<Edition> = const { std::cell::Cell::new(Edition::V1) };
}

/// Says which edition a test failed on.
struct Running(Edition);

impl Drop for Running {
    fn drop(&mut self) {
        if std::thread::panicking() {
            eprintln!("(on the {:?} Storage folder)", self.0);
        }
        EDITION.set(Edition::V1);
    }
}

/// `test` run on version 1's Storage folder and then on version 2's: the same answers from both.
fn on_both(test: impl Fn(Edition)) {
    for edition in [Edition::V1, Edition::V2] {
        EDITION.set(edition);
        let running = Running(edition);
        test(edition);
        drop(running);
    }
}

/// Waits (up to 30 seconds) until every version 2 plugin running has done what it was told and
/// has no timer waiting.
pub(crate) fn quiet(plugins: &Plugins) {
    let started = Instant::now();
    while plugins.hooks().v2_hosts().iter().any(|h| !h.idle() || h.timers_waiting()) {
        assert!(started.elapsed() < Duration::from_secs(30), "a version 2 plugin never settled");
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// The version 2 Storage folder's file, as the app comes with it.
pub(crate) fn version_2() -> Vec<u8> {
    crate::bundled::BUNDLED.iter().find(|(n, _)| *n == "storage-folder").unwrap().1.to_vec()
}

/// The work as soon as it is asked for: no waiting for saves to stop.
pub(crate) const AT_ONCE: Timing =
    Timing { settle: Duration::ZERO, left: Duration::ZERO, longest: Duration::ZERO, again: Duration::from_millis(5) };

/// A plugin made as the app's Storage folder is: a folder at the top of its card and three features,
/// each naming the folder (control 0) while it is on and one is picked.
const MODULE_TEXT: &str = r#"(module
    (global $c0 (mut f32) (f32.const 0))
    (global $c1 (mut f32) (f32.const 0))
    (global $c2 (mut f32) (f32.const 0))
    (global $c3 (mut f32) (f32.const 0))
    (func (export "procraft_control") (param i32 f32)
        (if (i32.eq (local.get 0) (i32.const 0)) (then (global.set $c0 (local.get 1))))
        (if (i32.eq (local.get 0) (i32.const 1)) (then (global.set $c1 (local.get 1))))
        (if (i32.eq (local.get 0) (i32.const 2)) (then (global.set $c2 (local.get 1))))
        (if (i32.eq (local.get 0) (i32.const 3)) (then (global.set $c3 (local.get 1)))))
    (func $while (param f32) (result i32)
        (if (result i32)
            (i32.and (f32.ne (local.get 0) (f32.const 0)) (f32.ne (global.get $c0) (f32.const 0)))
            (then (i32.const 0)) (else (i32.const -1))))
    (func (export "procraft_artwork_saved") (result i32) (call $while (global.get $c1)))
    (func (export "procraft_video_exported") (result i32) (call $while (global.get $c2)))
    (func (export "procraft_gallery_opened") (result i32) (call $while (global.get $c3))))"#;

fn plugin_file() -> Vec<u8> {
    let module = wat::parse_str(MODULE_TEXT).unwrap();
    let manifest = json!({
        "schema": 1,
        "id": ID,
        "name": "Storage folder",
        "version": "1.0.0",
        "holds": ["hooks"],
        "publisher": { "name": "ProCraft" },
        "description": "Keeps artworks in a folder.",
        "compat": { "procraft": { "interface": 22 } },
        "permissions": [],
        "hooks": ["artwork_saved", "video_exported", "gallery_opened"],
        "files": [{ "path": MODULE, "sha256": sha256(&module), "size": module.len() }],
        "controls": [
            { "key": "folder", "type": "folder", "label": "Folder" },
            { "key": "keep_artworks", "type": "feature", "label": "Keep artworks in a folder",
              "description": "Writes each artwork there.", "hooks": ["artwork_saved"] },
            { "key": "keep_videos", "type": "feature", "label": "Save time-lapse videos there",
              "description": "Puts time-lapse videos there.", "hooks": ["video_exported"] },
            { "key": "bring_in", "type": "feature", "label": "Bring in changes from the folder",
              "description": "Brings in what changed there.", "hooks": ["gallery_opened"] },
        ],
    });
    pack(&manifest, &[(MODULE, &module)])
}

/// A folder of the system's, plain files, watched: each call counted, every file name it ever
/// listed noted, and made to fail its writes partway or to be out of reach.
#[derive(Default)]
pub(crate) struct Watched {
    pub(crate) lists: AtomicU32,
    pub(crate) writes: AtomicU32,
    pub(crate) reads: AtomicU32,
    fail_writes: AtomicBool,
    unreachable: AtomicBool,
    seen: Mutex<BTreeSet<String>>,
    /// Each rename asked for and made: from, to.
    pub(crate) renamed: Mutex<Vec<(String, String)>>,
    /// Renames fail, as a folder whose provider can't rename its files fails them.
    fail_renames: AtomicBool,
    /// Done as each file is read out: what happens in the app while a read takes its time.
    while_reading: Mutex<Option<Box<dyn Fn() + Send + Sync>>>,
}

impl Watched {
    fn calls(&self) -> u32 {
        self.lists.load(Ordering::Relaxed) + self.writes.load(Ordering::Relaxed) + self.reads.load(Ordering::Relaxed)
    }

    fn out_of_reach(&self) -> Result<(), FolderError> {
        if self.unreachable.load(Ordering::Relaxed) {
            return Err(FolderError::Unreachable { reason: "the permission was taken back".to_owned() });
        }
        Ok(())
    }
}

impl FolderAccess for Watched {
    fn list(&self, location: String) -> Result<Vec<FolderEntry>, FolderError> {
        self.lists.fetch_add(1, Ordering::Relaxed);
        self.out_of_reach()?;
        let listed = PlainFolderAccess.list(location)?;
        self.seen.lock().unwrap().extend(listed.iter().map(|e| e.name.clone()));
        Ok(listed)
    }

    fn write_whole(&self, location: String, name: String, from: String) -> Result<FolderEntry, FolderError> {
        self.writes.fetch_add(1, Ordering::Relaxed);
        self.out_of_reach()?;
        if self.fail_writes.load(Ordering::Relaxed) {
            // cut short: half of it beside, as a write that met a full disk leaves it, then let go
            let bytes = std::fs::read(&from).unwrap();
            let beside = Path::new(&location).join(format!(".{name}.partial"));
            std::fs::write(&beside, &bytes[..bytes.len() / 2]).unwrap();
            let _ = std::fs::remove_file(&beside);
            return Err(FolderError::Failed { reason: "no space left on the device".to_owned() });
        }
        PlainFolderAccess.write_whole(location, name, from)
    }

    fn read_whole(&self, location: String, name: String, to: String) -> Result<(), FolderError> {
        self.reads.fetch_add(1, Ordering::Relaxed);
        self.out_of_reach()?;
        if let Some(meanwhile) = self.while_reading.lock().unwrap().as_ref() {
            meanwhile();
        }
        PlainFolderAccess.read_whole(location, name, to)
    }

    fn rename(&self, location: String, from: String, to: String) -> Result<FolderEntry, FolderError> {
        self.out_of_reach()?;
        if self.fail_renames.load(Ordering::Relaxed) {
            return Err(FolderError::Failed { reason: "this folder can't rename its files".to_owned() });
        }
        let entry = PlainFolderAccess.rename(location, from.clone(), to.clone())?;
        self.renamed.lock().unwrap().push((from, to));
        Ok(entry)
    }
}

/// A layered package of a little canvas named `name`, its one layer all `colour`.
pub(crate) fn package_bytes(name: &str, colour: [u8; 4]) -> Vec<u8> {
    let doc = Document::new(8, 8);
    let mut pixels = std::collections::HashMap::new();
    pixels.insert(doc.current(), colour.repeat(64));
    let composite = colour.repeat(64);
    menrva_engine::native::write(&menrva_engine::native::Export {
        document: &doc,
        pixels: &pixels,
        composite: &composite,
        thumbnail_png: &[],
        name,
        author: "",
        strokes: 0,
        tracked_seconds: 0.0,
        seed: 1,
        time_lapse: None,
        reference: None,
        reference_picture: None,
        turns: 0,
    })
}

/// The colour of the one layer of the package `bytes`, and its name.
pub(crate) fn package_says(bytes: &[u8]) -> (String, [u8; 4]) {
    let read = menrva_engine::native::read(bytes).unwrap();
    let (_, pixels) = read.pixels.first().unwrap();
    (read.name, [pixels[0], pixels[1], pixels[2], pixels[3]])
}

/// Packages made on the CPU from what an artwork's folder says: its name, and a colour of its file
/// (another each time it is saved differently). Busy only the first `busy` times it is asked.
#[derive(Default)]
pub(crate) struct CpuPackages {
    pub(crate) made: AtomicU32,
    busy: AtomicU32,
}

impl MakesPackages for CpuPackages {
    fn make(&self, _: Option<Arc<CanvasSession>>, dir: &Path, to: &Path) -> Result<bool, String> {
        let busy = self.busy.load(Ordering::Relaxed);
        if busy > 0 && self.busy.compare_exchange(busy, busy - 1, Ordering::Relaxed, Ordering::Relaxed).is_ok() {
            return Ok(false);
        }
        self.made.fetch_add(1, Ordering::Relaxed);
        let mut bytes = std::fs::read(dir.join("artwork.json")).map_err(|e| e.to_string())?;
        let mut layers: Vec<PathBuf> =
            std::fs::read_dir(dir.join("layers")).into_iter().flatten().flatten().map(|e| e.path()).collect();
        layers.sort();
        for layer in layers {
            bytes.extend(std::fs::read(layer).unwrap_or_default());
        }
        let h = bytes.iter().fold(7u32, |h, &b| h.wrapping_mul(31).wrapping_add(u32::from(b)));
        let colour = [(h & 0xFF) as u8, ((h >> 8) & 0xFF) as u8, ((h >> 16) & 0xFF) as u8, 255];
        std::fs::write(to, package_bytes(&artwork_name(dir), colour)).map_err(|e| e.to_string())?;
        Ok(true)
    }
}

/// A test's app: its plugins (the storage folder's imported and on, of the edition the test runs
/// on), its gallery, the folder picked (watched), and where packages are made.
struct App {
    root: PathBuf,
    plugins: Arc<Plugins>,
    store: Arc<ArtworkStore>,
    folder: PathBuf,
    access: Arc<Watched>,
    cpu: Arc<CpuPackages>,
}

impl App {
    /// With the features `on` turned on (none: the plugin imported but off), packages made on the
    /// CPU, the work at once.
    fn new(name: &str, on: &[&str]) -> App {
        let app = App::bare(name);
        if !on.is_empty() {
            assert!(app.plugins.set_on(ID.to_owned(), true));
            for feature in on {
                assert!(app.plugins.set_switch(format!("{ID}.{feature}"), true), "{feature}");
            }
        }
        app.done();
        app
    }

    /// The feature `feature` turned on or off, and taken in.
    fn switch(&self, feature: &str, on: bool) {
        assert!(self.plugins.set_switch(format!("{ID}.{feature}"), on), "{feature}");
        self.done();
    }

    /// What the plugin was told is done: the app's work for version 1's, and version 2's own.
    fn done(&self) {
        assert!(self.folders().wait_done(Duration::from_secs(20)));
        quiet(&self.plugins);
    }

    /// What was told since this was last asked: version 1's folder out of reach, through the app,
    /// or what version 2's said.
    fn told(&self) -> Vec<String> {
        let mut told: Vec<String> = self.folders().take_notice().into_iter().collect();
        told.extend(self.plugins.hooks().take_said());
        told
    }

    /// The time-lapse video at `video`, of the artwork named `name`, exported, and the plugin's work
    /// on it done.
    fn video(&self, video: &Path, name: &str) {
        self.plugins.video_exported(video.to_string_lossy().into_owned(), name.to_owned());
        self.done();
    }

    fn bare(name: &str) -> App {
        App::bare_with(name, None)
    }

    /// Another device's app, with the features `on`, keeping its artworks in the same `folder` as
    /// the first (as a sync app keeps the two the same).
    fn sharing(name: &str, on: &[&str], folder: &Path) -> App {
        let app = App::bare_with(name, Some(folder));
        assert!(app.plugins.set_on(ID.to_owned(), true));
        for feature in on {
            assert!(app.plugins.set_switch(format!("{ID}.{feature}"), true), "{feature}");
        }
        app.done();
        app
    }

    fn bare_with(name: &str, folder: Option<&Path>) -> App {
        let edition = EDITION.get();
        let root = std::env::temp_dir().join(format!("procraft-folders-{name}-{edition:?}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let folder = folder.map_or_else(|| root.join("synced"), Path::to_path_buf);
        std::fs::create_dir_all(&folder).unwrap();
        let plugins = Plugins::with_store(root.join("plugins").to_string_lossy().into_owned());
        match edition {
            Edition::V1 => assert_eq!(plugins.install(plugin_file()), None),
            Edition::V2 => {
                assert_eq!(plugins.install(version_2()), None);
                assert!(plugins.set_restricted(false));
                // its waits at once (the least a timer waits)
                plugins.scale_timers(0.0);
            }
        }
        let key = format!("{ID}.folder");
        assert!(plugins.set_folder(key, folder.to_string_lossy().into_owned(), "Synced".to_owned()));
        let access = Arc::new(Watched::default());
        plugins.use_folder_access(
            Arc::clone(&access) as Arc<dyn FolderAccess>,
            root.join("work").to_string_lossy().into_owned(),
        );
        let cpu = Arc::new(CpuPackages::default());
        plugins.folders().use_maker(Arc::clone(&cpu) as Arc<dyn MakesPackages>, AT_ONCE);
        let store = ArtworkStore::open(root.join("gallery").to_string_lossy().into_owned());
        // the gallery shown, as the app shows it first
        plugins.folders().note_gallery(PathBuf::from(store.root()));
        App { root, plugins, store, folder, access, cpu }
    }

    fn folders(&self) -> Arc<Folders> {
        self.plugins.folders()
    }

    /// A new artwork in the gallery named `name`, its layer all `colour`: its folder.
    fn artwork(&self, name: &str, colour: [u8; 4]) -> PathBuf {
        let dir = PathBuf::from(self.store.new_folder(None));
        self.save_over(&dir, name, colour);
        dir
    }

    /// The artwork in `dir` saved again as `name`, its layer all `colour` (no plugin told).
    fn save_over(&self, dir: &Path, name: &str, colour: [u8; 4]) {
        let package = self.root.join("making.procraft");
        std::fs::write(&package, package_bytes(name, colour)).unwrap();
        let s = CanvasSession::open_package(package.to_string_lossy().into_owned()).unwrap();
        s.save(dir.to_string_lossy().into_owned()).unwrap();
    }

    /// What paints the artwork in `dir` all `colour`, saves it and shuts it, each time it is done.
    fn painter(&self, dir: &Path, colour: [u8; 4]) -> impl Fn() + Send + Sync + use<> {
        let (dir, package) = (dir.to_string_lossy().into_owned(), self.root.join("painted.procraft"));
        std::fs::write(&package, package_bytes("Dragon", colour)).unwrap();
        move || {
            let s = CanvasSession::open_package(package.to_string_lossy().into_owned()).unwrap();
            s.save(dir.clone()).unwrap();
        }
    }

    /// Beside the artwork in `dir` the gallery has one other, all `colour`, brought in once: nothing
    /// comes in as the gallery is looked at again.
    fn kept_beside(&self, dir: &Path, colour: [u8; 4]) {
        let others: Vec<PathBuf> = self.gallery().into_iter().map(|(_, d)| d).filter(|d| d != dir).collect();
        assert_eq!(others.len(), 1, "{others:?}");
        assert_eq!(artwork_colour(&others[0]), colour);
        assert_eq!(self.plugins.gallery_opened(Arc::clone(&self.store)), FolderBroughtIn::default());
    }

    /// The artwork in `dir` was saved: the plugin told, as the session tells it, and its work done.
    fn saved(&self, dir: &Path) {
        self.folders().note_saved(dir);
        self.folders().artwork_saved(Weak::new(), dir);
        let event = crate::plugin_host::PluginEvent::DocumentSave;
        self.plugins.hooks().post_v2(event, &crate::project::document_saved(dir));
        self.done();
    }

    /// The folder's files, by name, with what each holds.
    fn folder_files(&self) -> BTreeMap<String, Vec<u8>> {
        std::fs::read_dir(&self.folder)
            .unwrap()
            .flatten()
            .map(|e| (e.file_name().to_string_lossy().into_owned(), std::fs::read(e.path()).unwrap()))
            .collect()
    }

    /// The gallery's artworks, in its order: their names and folders.
    fn gallery(&self) -> Vec<(String, PathBuf)> {
        self.store
            .list(None)
            .into_iter()
            .flat_map(|e| match e {
                GalleryEntry::Artwork { artwork } => vec![artwork],
                GalleryEntry::Stack { artworks, .. } => artworks,
            })
            .map(|a| (a.name, PathBuf::from(a.dir)))
            .collect()
    }

    /// The file `name` in the folder written anew as another device writes it: `bytes`, a few
    /// seconds on.
    fn written_elsewhere(&self, name: &str, bytes: &[u8]) {
        let path = self.folder.join(name);
        std::fs::write(&path, bytes).unwrap();
        let later = std::time::SystemTime::now() + Duration::from_secs(5);
        std::fs::File::options().write(true).open(&path).unwrap().set_modified(later).unwrap();
    }
}

impl Drop for App {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// The colour of the one layer of the artwork in `dir`, as it opens.
pub(crate) fn artwork_colour(dir: &Path) -> [u8; 4] {
    let s = CanvasSession::open(dir.to_string_lossy().into_owned()).unwrap();
    let mut st = s.shared.lock();
    let (w, h) = (st.doc.width(), st.doc.height());
    let (_, opened) = st.pending_pixels.pop().unwrap();
    let pixels = opened.pixels(w, h).unwrap();
    [pixels[0], pixels[1], pixels[2], pixels[3]]
}

#[test]
fn a_plugin_names_a_folder_by_its_place_and_the_first_by_id_that_names_one_is_used() {
    use crate::plugin_run::{Running, Stop};
    let naming = |hook: &str, at: i32| {
        let text = format!(r#"(module (func (export "procraft_{hook}") (result i32) (i32.const {at})))"#);
        Running::start(&wat::parse_str(text).unwrap(), &[]).unwrap()
    };
    for (hook, name) in [
        (Hook::ArtworkSaved, "artwork_saved"),
        (Hook::VideoExported, "video_exported"),
        (Hook::GalleryOpened, "gallery_opened"),
    ] {
        assert_eq!(naming(name, -1).folder(hook), Ok(None));
        assert_eq!(naming(name, -9).folder(hook), Ok(None));
        assert_eq!(naming(name, 0).folder(hook), Ok(Some(0)));
        assert_eq!(naming(name, 63).folder(hook), Ok(Some(63)));
        assert_eq!(naming(name, 64).folder(hook), Err(Stop::Nonsense), "past its controls");
    }
    assert_eq!(naming("artwork_saved", 0).folder(Hook::GalleryOpened), Ok(None), "a hook it doesn't answer");
    // each a bit of its own in a set of hooks, none another hook's
    let folders = [Hook::ArtworkSaved, Hook::VideoExported, Hook::GalleryOpened];
    let others = crate::hooks::tests::every_hook().iter().fold(0u64, |all, h| all | h.bit());
    let bits = folders.iter().fold(0u64, |all, h| all | h.bit());
    assert_eq!((bits.count_ones(), bits & others), (3, 0));
    assert_eq!(naming("artwork_saved", 0).folder(Hook::Position), Ok(None), "not a folder's hook");
    let hooks = Hooks::default();
    assert_eq!(hooks.folder(Hook::ArtworkSaved), None, "none on");
    hooks.put_on("b".to_owned(), naming("artwork_saved", 2), &[Hook::ArtworkSaved]);
    hooks.put_on("a".to_owned(), naming("artwork_saved", -1), &[Hook::ArtworkSaved]);
    assert_eq!(hooks.folder(Hook::ArtworkSaved), Some(("b".to_owned(), 2)));
    hooks.put_on("a".to_owned(), naming("artwork_saved", 1), &[Hook::ArtworkSaved]);
    assert_eq!(hooks.folder(Hook::ArtworkSaved), Some(("a".to_owned(), 1)));
    assert_eq!(hooks.folder(Hook::VideoExported), None);
}

#[test]
fn a_package_is_named_after_its_artwork_and_never_goes_over_a_file_the_app_didnt_write() {
    use ArtworkKey::Changes;
    let entry = |name: &str, size: u64, modified_ms: i64| FolderEntry { name: name.to_owned(), size, modified_ms };
    let write = |name: &str| Plan::Write(name.to_owned());
    let mut records = Records::default();
    // nothing there: its own name, as Share names it
    let listing = vec![entry("Notes.txt", 3, 1)];
    assert_eq!(Folders::file_for(&mut records, &listing, "a", "Dragon", Changes(0)), write("Dragon.procraft"));
    // someone else's of that name (case aside): one of its own beside it, never over it
    let listing = vec![entry("dragon.PROCRAFT", 10, 1), entry("Dragon_2.procraft", 10, 1)];
    assert_eq!(Folders::file_for(&mut records, &listing, "a", "Dragon", Changes(0)), write("Dragon_3.procraft"));
    // its own, as written: written over once it changed here, else left as it is
    let mine = |stamp: (u64, i64), changes: u64, named: &str| Record {
        stamp: Some(Stamp { size: stamp.0, modified: stamp.1 }),
        sha256: None,
        artwork: Some("a".to_owned()),
        artwork_key: Some(Changes(changes)),
        named: Some(named.to_owned()),
        video: false,
    };
    records.files.insert("Dragon_3.procraft".to_owned(), mine((9, 5), 4, "Dragon"));
    let mut listing = listing;
    listing.push(entry("Dragon_3.procraft", 9, 5));
    assert_eq!(Folders::file_for(&mut records, &listing, "a", "Dragon", Changes(5)), write("Dragon_3.procraft"));
    assert_eq!(Folders::file_for(&mut records, &listing, "a", "Dragon", Changes(4)), Plan::Nothing, "as it was");
    // renamed here: its file renamed, never a second one written
    assert_eq!(
        Folders::file_for(&mut records, &listing, "a", "Wyvern", Changes(4)),
        Plan::Rename {
            from: "Dragon_3.procraft".to_owned(),
            to: "Wyvern.procraft".to_owned(),
            was: "Dragon".to_owned()
        }
    );
    // written over there since (another device): unchanged here, it waits to come in; changed here
    // too, let go, never written over, a name of its own
    listing.last_mut().unwrap().modified_ms = 6;
    assert_eq!(Folders::file_for(&mut records, &listing, "a", "Dragon", Changes(4)), Plan::Nothing);
    assert_eq!(records.files.get("Dragon_3.procraft").and_then(|r| r.artwork.clone()).as_deref(), Some("a"), "kept");
    assert_eq!(Folders::file_for(&mut records, &listing, "a", "Dragon", Changes(5)), write("Dragon_4.procraft"));
    assert_eq!(records.files.get("Dragon_3.procraft").and_then(|r| r.artwork.clone()), None);
    // gone from the folder (taken away, or renamed elsewhere): not put back unless it changed here
    records.files.insert("Dragon_4.procraft".to_owned(), mine((9, 7), 4, "Dragon"));
    for _ in 0..2 {
        assert_eq!(Folders::file_for(&mut records, &listing, "a", "Dragon", Changes(4)), Plan::Nothing);
    }
    assert_eq!(records.files.get("Dragon_4.procraft").and_then(|r| r.artwork.clone()).as_deref(), Some("a"), "kept");
    assert_eq!(Folders::file_for(&mut records, &listing, "a", "Dragon", Changes(5)), write("Dragon_5.procraft"));
    assert!(records.files.values().all(|r| r.artwork.is_none()), "let go once it changed");
    // noted before names were: renamed by its file's name
    let old = Record { named: None, ..mine((9, 8), 1, "") };
    records.files.insert("Dragon_5.procraft".to_owned(), old);
    listing.push(entry("Dragon_5.procraft", 9, 8));
    assert_eq!(Folders::file_for(&mut records, &listing, "a", "Dragon", Changes(1)), Plan::Nothing);
    assert!(matches!(Folders::file_for(&mut records, &listing, "a", "Wyvern", Changes(1)), Plan::Rename { .. }));
    assert!(named_after("Dragon_12.procraft", "Dragon", "_", "procraft"));
    assert!(!named_after("Dragon_x.procraft", "Dragon", "_", "procraft"));
    assert!(!named_after("Dragon.png", "Dragon", "_", "procraft"));
}

#[test]
fn what_was_noted_reads_leniently_and_another_folder_starts_afresh() {
    let dir = std::env::temp_dir().join(format!("procraft-folders-noted-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let target =
        Target { key: format!("{ID}.folder"), location: "here".to_owned(), records: Some(dir.join("noted.json")) };
    let mut records = Records { location: "here".to_owned(), ..Records::default() };
    records.files.insert(
        "A.procraft".to_owned(),
        Record {
            stamp: Some(Stamp { size: 1, modified: 2 }),
            sha256: Some("a".repeat(64)),
            artwork: Some("x".to_owned()),
            artwork_key: Some(ArtworkKey::Changes(3)),
            named: Some("A".to_owned()),
            video: false,
        },
    );
    // noted by a version before changes were counted: by the artwork's file's stamp
    records.files.insert(
        "B.procraft".to_owned(),
        Record {
            stamp: Some(Stamp { size: 7, modified: 8 }),
            artwork: Some("y".to_owned()),
            artwork_key: Some(ArtworkKey::Saved(Stamp { size: 3, modified: 4 })),
            ..Record::default()
        },
    );
    records.files.insert(
        "A time-lapse.mp4".to_owned(),
        Record { stamp: Some(Stamp { size: 5, modified: 6 }), video: true, ..Record::default() },
    );
    assert!(records.write(&target));
    assert_eq!(Records::read(&target), records);
    // one bad field costs only itself; an entry with nothing that reads goes
    std::fs::write(
        dir.join("noted.json"),
        r#"{"location":"here","files":{"A.procraft":{"size":"one","modified_ms":2,"artwork":"x"},"B":{"video":1},"C":7}}"#,
    )
    .unwrap();
    let read = Records::read(&target);
    assert_eq!(read.files.len(), 1);
    assert_eq!(read.files.get("A.procraft").map(|r| (r.stamp, r.artwork.clone())), Some((None, Some("x".to_owned()))));
    // unreadable, or another folder's: nothing known, so nothing there is written over
    std::fs::write(dir.join("noted.json"), b"{ not json").unwrap();
    assert!(Records::read(&target).files.is_empty());
    assert!(records.write(&target));
    assert!(Records::read(&Target { location: "elsewhere".to_owned(), ..target }).files.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

/// A malformed/unreadable or ambiguous durable table cannot authorize either direction, even
/// when the other ownership fields match. Test both actual legacy and bundled plugin routes.
#[test]
fn storage_folder_quarantines_partial_ambiguous_and_unreadable_receipts() {
    on_both(|_| {
        let app = App::new("bad-ownership", &["keep_artworks", "bring_in"]);
        let dir = app.artwork("Cat", [1, 2, 3, 255]);
        app.saved(&dir);
        let path = app.plugins.folder_grants(ID).notes_path("folder").unwrap();
        let durable = std::fs::read(&path).unwrap();
        let valid: serde_json::Value = serde_json::from_slice(&durable).unwrap();
        let external = app.folder.join("Cat.procraft");
        let original = std::fs::read(&external).unwrap();
        let stamp = std::fs::metadata(&external).unwrap().modified().unwrap();
        let writes = app.access.writes.load(Ordering::Relaxed);
        let reads = app.access.reads.load(Ordering::Relaxed);
        let made = app.cpu.made.load(Ordering::Relaxed);

        // Inbound: valid document ID/revision but missing or impossible previous provider stamp.
        let mut partial = valid.clone();
        partial["files"]["Cat.procraft"]["size"] = json!(-1);
        let bad = serde_json::to_vec(&partial).unwrap();
        std::fs::write(&path, &bad).unwrap();
        app.written_elsewhere("Cat.procraft", &package_bytes("Unrelated on this device", [90, 91, 92, 255]));
        let incoming = std::fs::read(&external).unwrap();
        assert_eq!(app.plugins.gallery_opened(Arc::clone(&app.store)), FolderBroughtIn::default());
        assert_eq!(artwork_colour(&dir), [1, 2, 3, 255]);
        assert_eq!(std::fs::read(&external).unwrap(), incoming);
        assert_eq!(std::fs::read(&path).unwrap(), bad);
        assert_eq!(app.access.reads.load(Ordering::Relaxed), reads);

        // Put the provider file back exactly as the valid note saw it. Outbound: matching
        // stamp+document ID with malformed/missing revision must not rename or overwrite.
        std::fs::write(&external, &original).unwrap();
        std::fs::File::options().write(true).open(&external).unwrap().set_modified(stamp).unwrap();
        app.save_over(&dir, "Renamed", [4, 5, 6, 255]);
        let mut partial = valid.clone();
        let fields = partial["files"]["Cat.procraft"].as_object_mut().unwrap();
        for key in ["revision", "artwork_changes", "artwork_size", "artwork_modified_ns"] {
            fields.remove(key);
        }
        fields.insert("revision".into(), json!(false));
        let mut duplicate = valid.clone();
        duplicate["files"]["other.procraft"] = valid["files"]["Cat.procraft"].clone();
        let mut case_alias = valid.clone();
        case_alias["files"]["CAT.procraft"] = valid["files"]["Cat.procraft"].clone();
        for bytes in [
            serde_json::to_vec(&partial).unwrap(),
            serde_json::to_vec(&duplicate).unwrap(),
            serde_json::to_vec(&case_alias).unwrap(),
            b"{ unreadable JSON".to_vec(),
        ] {
            std::fs::write(&path, &bytes).unwrap();
            app.saved(&dir);
            assert_eq!(std::fs::read(&path).unwrap(), bytes);
            assert_eq!(std::fs::read(&external).unwrap(), original);
            assert_eq!(app.access.writes.load(Ordering::Relaxed), writes);
            assert_eq!(app.cpu.made.load(Ordering::Relaxed), made);
            assert!(app.access.renamed.lock().unwrap().is_empty());
        }
        // A complete known receipt is still useful; the actual provider rename+export runs once.
        std::fs::write(&path, &durable).unwrap();
        app.saved(&dir);
        assert!(!external.exists());
        assert_eq!(app.access.writes.load(Ordering::Relaxed), writes + 1);
        assert_eq!(app.access.renamed.lock().unwrap().len(), 1);
        assert!(app.folder.join("Renamed.procraft").is_file());
        assert_ne!(std::fs::read(&path).unwrap(), durable);
    });
}

/// If a successful provider rename cannot be noted durably, stop before a second write based on
/// the uncommitted receipt. The original provider bytes and last good durable receipt survive.
#[test]
fn storage_folder_stops_after_failed_receipt_write_without_destroying_last_good_note() {
    on_both(|_| {
        let app = App::new("failed-note", &["keep_artworks"]);
        let dir = app.artwork("Old", [11, 12, 13, 255]);
        app.saved(&dir);
        let note = app.plugins.folder_grants(ID).notes_path("folder").unwrap();
        let before = std::fs::read(&note).unwrap();
        let old = std::fs::read(app.folder.join("Old.procraft")).unwrap();
        app.save_over(&dir, "New", [14, 15, 16, 255]);
        let writes = app.access.writes.load(Ordering::Relaxed);
        let made = app.cpu.made.load(Ordering::Relaxed);
        let disk = crate::storage::FullDisk::at(note.parent().unwrap(), 0);
        app.saved(&dir);
        drop(disk);
        assert_eq!(std::fs::read(&note).unwrap(), before);
        assert_eq!(app.access.writes.load(Ordering::Relaxed), writes);
        assert_eq!(app.cpu.made.load(Ordering::Relaxed), made);
        assert_eq!(app.access.renamed.lock().unwrap().len(), 1);
        assert_eq!(std::fs::read(app.folder.join("New.procraft")).unwrap(), old);
        assert_eq!(artwork_colour(&dir), [14, 15, 16, 255]);
    });
}

#[test]
fn v2_successful_import_with_failed_receipt_retries_only_the_note_not_the_artwork() {
    on_both(|edition| {
        if edition != Edition::V2 {
            return; // the legacy V1 synchronization implementation is independent.
        }
        for changed_note in [false, true] {
            let app = App::new(&format!("pending-import-receipt-{changed_note}"), &["keep_artworks", "bring_in"]);
            // i18n: literal — synthetic artwork.
            let other = app.artwork("Other", [1, 2, 3, 255]);
            app.saved(&other);
            let note = app.plugins.folder_grants(ID).notes_path("folder").unwrap();
            let before = std::fs::read(&note).unwrap();
            // i18n: literal — synthetic artwork.
            let bytes = package_bytes("Incoming", [40, 50, 60, 255]);
            app.written_elsewhere("Incoming.procraft", &bytes);
            let reads = app.access.reads.load(Ordering::Relaxed);

            // Only the app's note namespace is full, never the actual Gallery or provider.
            let disk = crate::storage::FullDisk::at(note.parent().unwrap(), 0);
            let imported = app.plugins.gallery_opened(Arc::clone(&app.store));
            assert_eq!((imported.added, imported.updated, imported.copies), (1, 0, 0));
            assert!(disk.refused() > 0);
            let gallery = app.gallery();
            assert_eq!(gallery.len(), 2);
            // i18n: literal — synthetic artwork.
            let incoming = gallery.iter().find(|(name, _)| name == "Incoming").unwrap().1.clone();
            assert_eq!(artwork_colour(&incoming), [40, 50, 60, 255]);
            assert_eq!(std::fs::read(&note).unwrap(), before);
            assert_eq!(app.access.reads.load(Ordering::Relaxed), reads + 1);

            // Another opening while the note still cannot be written does not import again.
            assert_eq!(app.plugins.gallery_opened(Arc::clone(&app.store)), FolderBroughtIn::default());
            assert_eq!(app.access.reads.load(Ordering::Relaxed), reads + 1);
            assert_eq!(app.gallery().len(), 2);
            assert_eq!(std::fs::read(&note).unwrap(), before);
            drop(disk);

            let foreign = if changed_note {
                // Same valid parsed receipt, different actual raw bytes.
                let mut foreign = b" \n".to_vec();
                foreign.extend_from_slice(&before);
                std::fs::write(&note, &foreign).unwrap();
                Some(foreign)
            } else {
                None
            };
            assert_eq!(app.plugins.gallery_opened(Arc::clone(&app.store)), FolderBroughtIn::default());
            assert_eq!(app.access.reads.load(Ordering::Relaxed), reads + 1);
            assert_eq!(app.gallery().len(), 2);
            assert_eq!(artwork_colour(&incoming), [40, 50, 60, 255]);
            assert_eq!(artwork_colour(&other), [1, 2, 3, 255]);
            assert_eq!(std::fs::read(app.folder.join("Incoming.procraft")).unwrap(), bytes);
            let persisted = std::fs::read(&note).unwrap();
            if let Some(foreign) = foreign {
                assert_eq!(persisted, foreign);
            } else {
                let saved: serde_json::Value = serde_json::from_slice(&persisted).unwrap();
                let record = &saved["files"]["Incoming.procraft"];
                assert_eq!(record["artwork"], folder_name(&incoming));
                assert_eq!(record["revision"], revision_of(&incoming).unwrap());
                assert_eq!(record["sha256"], sha256(&bytes));
                assert_ne!(persisted, before);
            }
            assert_eq!(app.plugins.gallery_opened(Arc::clone(&app.store)), FolderBroughtIn::default());
            assert_eq!(app.access.reads.load(Ordering::Relaxed), reads + 1);
            assert_eq!(std::fs::read(&note).unwrap(), persisted);
        }
    });
}

#[test]
fn twenty_saves_keep_one_whole_package_in_the_folder() {
    on_both(|_edition| {
        let app = App::new("twenty", &["keep_artworks"]);
        let dir = app.artwork("Dragon", [200, 10, 10, 255]);
        let mut colours = BTreeSet::new();
        for i in 0..20u8 {
            app.save_over(&dir, "Dragon", [i * 10, 255 - i * 10, 7, 255]);
            app.saved(&dir);
            let files = app.folder_files();
            assert_eq!(files.keys().collect::<Vec<_>>(), ["Dragon.procraft"], "save {i}");
            // whole and readable, as the artwork now is
            let (name, colour) = package_says(files.get("Dragon.procraft").unwrap());
            assert_eq!(name, "Dragon");
            colours.insert(colour);
        }
        let writes = app.access.writes.load(Ordering::Relaxed);
        println!(
            "20 saves: {writes} packages written, {} distinct, {} made",
            colours.len(),
            app.cpu.made.load(Ordering::Relaxed)
        );
        assert_eq!(writes, 20);
        assert_eq!(colours.len(), 20, "each package was the artwork as saved");
        // nothing half written left beside it, in the folder or where packages are made
        assert!(std::fs::read_dir(&app.folder).unwrap().count() == 1);
        assert_eq!(std::fs::read_dir(app.root.join("work")).map_or(0, Iterator::count), 0);
    });
}

/// Set (to anything), the test below leaves the folders' work unguarded, as it was: for checking
/// that it sees the fault, which it must then fail.
const FOLDERS_UNGUARDED: &str = "PROCRAFT_FOLDERS_UNGUARDED";

/// A piece of the folders' work that panics is not the last done: the panic ended their thread
/// with the piece still said to run and the thread to be there, so no artwork was kept in a
/// plugin's folder again until the app started anew. Here the first save's package panics: it is
/// let go, the work is over at once, and the next save is kept.
#[test]
fn a_piece_of_the_folders_work_that_panics_is_not_the_last_done() {
    let app = App::new("panic", &["keep_artworks"]);
    let timing = Timing { settle: Duration::from_millis(50), longest: Duration::from_secs(5), ..AT_ONCE };
    app.folders().use_maker(Arc::clone(&app.cpu) as Arc<dyn MakesPackages>, timing);
    app.folders().panic_next(1, std::env::var_os(FOLDERS_UNGUARDED).is_some());
    let dir = app.artwork("Panicked", [1, 2, 3, 255]);
    let started = Instant::now();
    app.folders().artwork_saved(Weak::new(), &dir);
    assert!(app.folders().wait_done(Duration::from_secs(10)), "the work never ended after a panic");
    let ended = started.elapsed();
    assert_eq!((app.cpu.made.load(Ordering::Relaxed), app.folder_files().len()), (0, 0));
    app.folders().artwork_saved(Weak::new(), &dir);
    assert!(app.folders().wait_done(Duration::from_secs(10)), "the next save's work never ended");
    assert_eq!((app.cpu.made.load(Ordering::Relaxed), app.folder_files().len()), (1, 1), "the next save not kept");
    println!("a piece of the folders' work panicked: over in {} ms, the next save kept", ended.as_millis());
}

#[test]
fn saves_close_together_are_one_package_once_they_stop() {
    let app = App::new("settle", &["keep_artworks"]);
    let timing = Timing { settle: Duration::from_millis(150), longest: Duration::from_secs(5), ..AT_ONCE };
    app.folders().use_maker(Arc::clone(&app.cpu) as Arc<dyn MakesPackages>, timing);
    let dir = app.artwork("Settled", [1, 2, 3, 255]);
    let started = Instant::now();
    for _ in 0..20 {
        app.folders().artwork_saved(Weak::new(), &dir);
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(app.folders().wait_done(Duration::from_secs(10)));
    let made = app.cpu.made.load(Ordering::Relaxed);
    println!("20 saves 10 ms apart: {made} package, written {:?} after the first", started.elapsed());
    assert_eq!(made, 1);
    assert_eq!(app.folder_files().len(), 1);
}

#[test]
fn a_write_that_fails_leaves_the_last_good_package() {
    on_both(|_edition| {
        let app = App::new("failed", &["keep_artworks"]);
        let dir = app.artwork("Kept", [10, 20, 30, 255]);
        app.saved(&dir);
        let good = app.folder_files();
        assert_eq!(good.len(), 1);
        app.access.fail_writes.store(true, Ordering::Relaxed);
        for i in 0..5u8 {
            app.save_over(&dir, "Kept", [i, i, i, 255]);
            app.saved(&dir);
            // byte for byte as it was, readable, and nothing half written beside it
            assert_eq!(app.folder_files(), good, "failed write {i}");
            assert_eq!(package_says(good.values().next().unwrap()).0, "Kept");
        }
        // not a folder out of reach: nothing told
        assert_eq!(app.told(), Vec::<String>::new());
        app.access.fail_writes.store(false, Ordering::Relaxed);
        app.save_over(&dir, "Kept", [99, 98, 97, 255]);
        app.saved(&dir);
        assert_ne!(app.folder_files(), good, "written again once writes work");
        assert_eq!(app.access.writes.load(Ordering::Relaxed), 7);
    });
}

#[test]
fn a_package_dropped_into_the_folder_comes_into_the_gallery_once() {
    on_both(|_edition| {
        let app = App::new("dropped", &["bring_in"]);
        let mine = app.artwork("Already here", [5, 5, 5, 255]);
        app.written_elsewhere("From_the_phone.procraft", &package_bytes("From the phone", [0, 128, 255, 255]));
        app.written_elsewhere("notes.txt", b"not a package");
        let brought = app.plugins.gallery_opened(Arc::clone(&app.store));
        assert_eq!((brought.added, brought.updated, brought.copies, brought.notice), (1, 0, 0, None));
        let gallery = app.gallery();
        assert_eq!(gallery.len(), 2);
        let (_, new) = gallery.iter().find(|(n, _)| n == "From the phone").unwrap();
        assert_eq!(artwork_colour(new), [0, 128, 255, 255]);
        assert!(gallery.iter().any(|(_, d)| *d == mine));
        // opened again: nothing new, nothing twice
        for _ in 0..3 {
            assert_eq!(app.plugins.gallery_opened(Arc::clone(&app.store)), FolderBroughtIn::default());
        }
        assert_eq!(app.gallery().len(), 2);
        // deleted from the gallery, it stays deleted until it changes there
        app.store.delete(new.to_string_lossy().into_owned());
        assert_eq!(app.plugins.gallery_opened(Arc::clone(&app.store)).added, 0);
        app.written_elsewhere("From_the_phone.procraft", &package_bytes("From the phone", [1, 2, 3, 255]));
        assert_eq!(app.plugins.gallery_opened(Arc::clone(&app.store)).added, 1);
        assert_eq!(app.access.reads.load(Ordering::Relaxed), 2);
    });
}

/// Brought in on a thread with an iPad dispatch queue's stack (512 KB; an Android thread has 1 MB),
/// as the apps bring artworks in as the gallery opens.
#[test]
fn a_package_comes_in_on_a_queues_small_stack() {
    on_both(|_edition| {
        let app = App::new("small-stack", &["bring_in"]);
        app.written_elsewhere("Small.procraft", &package_bytes("Small", [3, 4, 5, 255]));
        let (plugins, store) = (Arc::clone(&app.plugins), Arc::clone(&app.store));
        let brought = std::thread::Builder::new()
            .name("bringing in on a 512 KB stack".into())
            .stack_size(512 * 1024)
            .spawn(move || plugins.gallery_opened(store))
            .unwrap()
            .join()
            .unwrap();
        assert_eq!(brought.added, 1);
    });
}

#[test]
fn newer_there_comes_in_over_the_gallerys_copy_in_its_place() {
    on_both(|_edition| {
        let app = App::new("newer", &["keep_artworks", "bring_in"]);
        let first = app.artwork("First", [1, 1, 1, 255]);
        let dragon = app.artwork("Dragon", [2, 2, 2, 255]);
        let last = app.artwork("Last", [3, 3, 3, 255]);
        app.saved(&dragon);
        let order = |app: &App| app.gallery().into_iter().map(|(n, _)| n).collect::<Vec<_>>();
        let before = order(&app);
        assert_eq!(before, ["Last", "Dragon", "First"]);
        // the app's own package is no change: nothing comes in
        assert_eq!(app.plugins.gallery_opened(Arc::clone(&app.store)), FolderBroughtIn::default());
        // another device painted on it
        app.written_elsewhere("Dragon.procraft", &package_bytes("Dragon", [40, 50, 60, 255]));
        let brought = app.plugins.gallery_opened(Arc::clone(&app.store));
        assert_eq!((brought.added, brought.updated, brought.copies), (0, 1, 0));
        assert_eq!(order(&app), before, "in its place");
        let now = app.gallery().into_iter().find(|(n, _)| n == "Dragon").unwrap().1;
        assert_ne!(now, dragon);
        assert!(!dragon.exists());
        assert_eq!(artwork_colour(&now), [40, 50, 60, 255]);
        assert!(first.exists() && last.exists());
        // and from then on it is the one written there, over the same file
        app.save_over(&now, "Dragon", [7, 8, 9, 255]);
        app.saved(&now);
        assert_eq!(app.folder_files().keys().collect::<Vec<_>>(), ["Dragon.procraft"]);
        assert_eq!(app.plugins.gallery_opened(Arc::clone(&app.store)), FolderBroughtIn::default());
    });
}

/// The V2 plugin has already listed the Gallery when verifying a different file's exact rename
/// receipt. A local edit then changes the revision before it asks the host for a replacement.
#[test]
fn v2_checked_replacement_keeps_an_edit_after_gallery_snapshot_before_host_read() {
    on_both(|edition| {
        if edition != Edition::V2 {
            return; // V1 has its separate existing synchronization contract.
        }
        let app = App::new("checked-snapshot", &["keep_artworks", "bring_in"]);
        // i18n: literal — synthetic artwork.
        let original = app.artwork("Dragon", [2, 2, 2, 255]);
        // i18n: literal — synthetic artwork.
        let other = app.artwork("Bird", [31, 32, 33, 255]);
        app.saved(&original);
        app.saved(&other);
        let expected = revision_of(&original).unwrap();
        // A real uniquely identified rename forces the V2 plugin's synchronous fingerprint read
        // after its Gallery list and before any replacement plan runs.
        std::fs::rename(app.folder.join("Bird.procraft"), app.folder.join("Kite.procraft")).unwrap();
        // i18n: literal — synthetic artwork.
        let incoming = package_bytes("Dragon", [40, 50, 60, 255]);
        app.written_elsewhere("Dragon.procraft", &incoming);
        let paints = app.painter(&original, [11, 12, 13, 255]);
        let fired = Arc::new(AtomicBool::new(false));
        let did_paint = Arc::clone(&fired);
        let before_reads = app.access.reads.load(Ordering::Relaxed);
        *app.access.while_reading.lock().unwrap() = Some(Box::new(move || {
            if !did_paint.swap(true, Ordering::Relaxed) {
                paints();
            }
        }));
        let brought = app.plugins.gallery_opened(Arc::clone(&app.store));
        *app.access.while_reading.lock().unwrap() = None;
        assert!(fired.load(Ordering::Relaxed), "the pre-replacement fingerprint did not run");
        assert_eq!(app.access.reads.load(Ordering::Relaxed) - before_reads, 2);
        assert_eq!((brought.added, brought.updated, brought.copies), (0, 0, 1));
        assert_ne!(revision_of(&original).unwrap(), expected);
        assert_eq!(artwork_colour(&original), [11, 12, 13, 255]);
        assert_eq!(artwork_colour(&other), [31, 32, 33, 255]);
        assert_eq!(std::fs::read(app.folder.join("Dragon.procraft")).unwrap(), incoming);
        let gallery = app.gallery();
        assert_eq!(gallery.len(), 3);
        let copy = gallery.iter().find(|(_, dir)| *dir != original && *dir != other).unwrap();
        assert_eq!(artwork_colour(&copy.1), [40, 50, 60, 255]);
        assert_eq!(app.plugins.gallery_opened(Arc::clone(&app.store)), FolderBroughtIn::default());
    });
}

#[test]
fn checked_app_document_import_never_captures_a_newer_original_revision_as_intent() {
    use craft_plugin_host::documents::{DocumentAccess, DocumentError, Naming};

    let app = App::bare("checked-native-admission");
    // i18n: literal — synthetic artwork.
    let original = app.artwork("Dragon", [2, 2, 2, 255]);
    let id = folder_name(&original);
    let folders = app.folders();
    let documents = crate::documents::AppDocuments { folders: &folders, open: None };
    let observed = documents.list().unwrap().into_iter().find(|d| d.document == id).unwrap().revision;
    // i18n: literal — synthetic artwork.
    app.save_over(&original, "Dragon", [11, 12, 13, 255]);
    let actual = revision_of(&original).unwrap();
    assert_ne!(actual, observed);
    let package = app.root.join("Checked.procraft");
    // i18n: literal — synthetic artwork.
    let bytes = package_bytes("Dragon", [40, 50, 60, 255]);
    std::fs::write(&package, &bytes).unwrap();
    assert!(matches!(
        documents.import_checked(&package, "Checked.procraft", &id, &observed, Naming::AsItCame),
        Err(DocumentError::Busy(_))
    ));
    assert_eq!(app.gallery().len(), 1);
    assert_eq!(artwork_colour(&original), [11, 12, 13, 255]);
    assert_eq!(folders.take_brought(), FolderBroughtIn::default());
    let published = documents.import_checked(&package, "Checked.procraft", &id, &actual, Naming::AsItCame).unwrap();
    assert_ne!(published.document, id);
    let gallery = app.gallery();
    assert_eq!(gallery.len(), 1);
    assert!(!original.exists());
    assert_eq!(artwork_colour(&gallery[0].1), [40, 50, 60, 255]);
    assert_eq!(folders.take_brought(), FolderBroughtIn { updated: 1, ..FolderBroughtIn::default() });
    assert_eq!(std::fs::read(package).unwrap(), bytes);
}

#[test]
fn checked_app_document_import_refuses_same_revision_duplicate_gallery_ids() {
    use craft_plugin_host::documents::{DocumentAccess, DocumentError, Naming};

    for late in [false, true] {
        let app = App::bare(&format!("checked-duplicate-{late}"));
        // i18n: literal — synthetic artwork.
        let original = app.artwork("Dragon", [2, 2, 2, 255]);
        // i18n: literal — synthetic artwork.
        let other = app.artwork("Bird", [31, 32, 33, 255]);
        let id = folder_name(&original);
        let stack = PathBuf::from(app.store.stack(vec![other.to_string_lossy().into_owned()]));
        assert!(!stack.as_os_str().is_empty());
        let other = stack.join(other.file_name().unwrap());
        let duplicate = stack.join(&id);
        let expected = revision_of(&original).unwrap();
        assert_eq!(revision_of(&other).as_ref(), Some(&expected));
        let package = app.root.join("Checked.procraft");
        // i18n: literal — synthetic artwork.
        let bytes = package_bytes("Dragon", [40, 50, 60, 255]);
        std::fs::write(&package, &bytes).unwrap();
        let folders = app.folders();
        let documents = crate::documents::AppDocuments { folders: &folders, open: None };
        let published = Arc::new(Mutex::new(None));
        if late {
            let (from, to, seen) = (other.clone(), duplicate.clone(), Arc::clone(&published));
            crate::documents::brought_hook::on_brought(Box::new(move |new| {
                std::fs::rename(from, to).unwrap();
                *seen.lock().unwrap() = Some(new.to_path_buf());
            }));
        } else {
            std::fs::rename(&other, &duplicate).unwrap();
        }
        let result = documents.import_checked(&package, "Checked.procraft", &id, &expected, Naming::AsItCame);
        let error = result.unwrap_err();
        assert_eq!(error.to_api().code, if late { "retained" } else { "refused" });
        assert_eq!(artwork_colour(&original), [2, 2, 2, 255]);
        assert_eq!(artwork_colour(&duplicate), [31, 32, 33, 255]);
        assert_eq!(revision_of(&original), revision_of(&duplicate));
        if late {
            let incoming = published.lock().unwrap().take().unwrap();
            assert_eq!(artwork_colour(&incoming), [40, 50, 60, 255]);
            assert_eq!(folders.take_brought(), FolderBroughtIn { copies: 1, ..FolderBroughtIn::default() });
        } else {
            assert_eq!(folders.take_brought(), FolderBroughtIn::default());
            assert!(published.lock().unwrap().is_none());
        }
        assert_eq!(std::fs::read(package).unwrap(), bytes);
    }
}

#[test]
fn checked_app_document_import_keeps_same_path_equal_revision_substituted_original() {
    use craft_plugin_host::documents::{DocumentAccess, DocumentError, Naming};

    let app = App::bare("checked-original-owner");
    // i18n: literal — synthetic artwork.
    let original = app.artwork("Dragon", [2, 2, 2, 255]);
    // i18n: literal — synthetic artwork.
    let substitute = app.artwork("Bird", [31, 32, 33, 255]);
    let expected = revision_of(&original).unwrap();
    assert_eq!(revision_of(&substitute).as_ref(), Some(&expected));
    let id = folder_name(&original);
    let package = app.root.join("Checked.procraft");
    // i18n: literal — synthetic artwork.
    let bytes = package_bytes("Dragon", [40, 50, 60, 255]);
    std::fs::write(&package, &bytes).unwrap();
    let preserved = app.root.join("preserved-original");
    let (old, away) = (original.clone(), preserved.clone());
    let published = Arc::new(Mutex::new(None));
    let seen = Arc::clone(&published);
    crate::documents::brought_hook::on_brought(Box::new(move |new| {
        std::fs::rename(&old, away).unwrap();
        std::fs::rename(substitute, old).unwrap();
        *seen.lock().unwrap() = Some(new.to_path_buf());
    }));
    let folders = app.folders();
    let documents = crate::documents::AppDocuments { folders: &folders, open: None };
    let result = documents.import_checked(&package, "Checked.procraft", &id, &expected, Naming::AsItCame);
    assert!(matches!(result, Err(DocumentError::Retained(_))));
    assert_eq!(revision_of(&original).as_ref(), Some(&expected));
    assert_eq!(artwork_colour(&original), [31, 32, 33, 255]);
    assert_eq!(artwork_colour(&preserved), [2, 2, 2, 255]);
    let incoming = published.lock().unwrap().take().unwrap();
    assert_eq!(artwork_colour(&incoming), [40, 50, 60, 255]);
    assert_eq!(folders.take_brought(), FolderBroughtIn { copies: 1, ..FolderBroughtIn::default() });
    assert_eq!(std::fs::read(package).unwrap(), bytes);
}

#[test]
fn checked_app_document_import_refuses_to_retire_a_legacy_stamp_only_original() {
    use craft_plugin_host::documents::{DocumentAccess, DocumentError, Naming};

    let app = App::bare("checked-legacy-revision");
    // i18n: literal — synthetic artwork.
    let original = app.artwork("Dragon", [2, 2, 2, 255]);
    let metadata = original.join("artwork.json");
    let mut saved: serde_json::Value = serde_json::from_slice(&std::fs::read(&metadata).unwrap()).unwrap();
    assert!(saved.as_object_mut().unwrap().remove("changes").is_some());
    std::fs::write(&metadata, serde_json::to_vec(&saved).unwrap()).unwrap();
    let legacy_revision = revision_of(&original).unwrap();
    assert!(legacy_revision.contains(':'));
    let id = folder_name(&original);
    let package = app.root.join("Checked.procraft");
    // i18n: literal — synthetic artwork.
    let bytes = package_bytes("Dragon", [40, 50, 60, 255]);
    std::fs::write(&package, &bytes).unwrap();
    let folders = app.folders();
    let documents = crate::documents::AppDocuments { folders: &folders, open: None };
    let result = documents.import_checked(&package, "Checked.procraft", &id, &legacy_revision, Naming::AsItCame);
    assert!(matches!(result, Err(DocumentError::Busy(_))));
    assert_eq!(app.gallery().len(), 1);
    assert_eq!(artwork_colour(&original), [2, 2, 2, 255]);
    assert_eq!(folders.take_brought(), FolderBroughtIn::default());
    assert_eq!(std::fs::read(package).unwrap(), bytes);
}

#[test]
fn location_checked_app_document_import_refuses_real_moves_with_same_saved_revision() {
    use craft_plugin_host::documents::{DocumentAccess, DocumentError, Naming};

    for mode in ["root-stack", "stack-root", "stack-stack"] {
        let app = App::bare(&format!("checked-parent-{mode}"));
        let root = PathBuf::from(app.store.root());
        // i18n: literal — synthetic artwork.
        let mut original = app.artwork("Dragon", [2, 2, 2, 255]);
        // i18n: literal — synthetic artwork.
        let anchor_a = app.artwork("Anchor A", [11, 12, 13, 255]);
        // i18n: literal — synthetic artwork.
        let anchor_b = app.artwork("Anchor B", [21, 22, 23, 255]);
        let a = PathBuf::from(app.store.stack(vec![anchor_a.to_string_lossy().into_owned()]));
        let b = PathBuf::from(app.store.stack(vec![anchor_b.to_string_lossy().into_owned()]));
        let id = folder_name(&original);
        if mode != "root-stack" {
            app.store.move_entry(original.to_string_lossy().into_owned(), 1, Some(a.to_string_lossy().into_owned()));
            original = a.join(&id);
        }
        let folders = app.folders();
        let documents = crate::documents::AppDocuments { folders: &folders, open: None };
        let listed = documents.list().unwrap().into_iter().find(|doc| doc.document == id).unwrap();
        assert_eq!(listed.stack, (mode != "root-stack").then(|| folder_name(&a)));
        let saved = std::fs::read(original.join("artwork.json")).unwrap();
        let dest = match mode {
            "root-stack" => &a,
            "stack-root" => &root,
            _ => &b,
        };
        app.store.move_entry(original.to_string_lossy().into_owned(), 0, Some(dest.to_string_lossy().into_owned()));
        let moved = dest.join(&id);
        assert!(!original.exists());
        assert_eq!(std::fs::read(moved.join("artwork.json")).unwrap(), saved);
        assert_eq!(revision_of(&moved).as_ref(), Some(&listed.revision));
        let current = documents.list().unwrap().into_iter().find(|doc| doc.document == id).unwrap();
        assert_ne!(current.stack, listed.stack);

        let package = app.root.join("Checked.procraft");
        // i18n: literal — synthetic artwork.
        let bytes = package_bytes("Dragon", [40, 50, 60, 255]);
        std::fs::write(&package, &bytes).unwrap();
        assert!(matches!(
            documents.import_checked_at(
                &package,
                "Checked.procraft",
                &id,
                &listed.revision,
                listed.stack.as_deref(),
                Naming::AsItCame,
            ),
            Err(DocumentError::Busy(_))
        ));
        assert_eq!(app.gallery().len(), 3);
        assert_eq!(artwork_colour(&moved), [2, 2, 2, 255]);
        assert_eq!(folders.take_brought(), FolderBroughtIn::default());

        // A stack's display name and the member's order change no replacement location.
        if dest != &root {
            // i18n: literal — synthetic stack display name.
            app.store.rename_stack(dest.to_string_lossy().into_owned(), "Renamed stack".into());
            let renamed = documents.list().unwrap().into_iter().find(|doc| doc.document == id).unwrap();
            assert_eq!(renamed.stack, current.stack);
        }
        app.store.move_entry(moved.to_string_lossy().into_owned(), 1, None);
        let published = documents
            .import_checked_at(
                &package,
                "Checked.procraft",
                &id,
                &current.revision,
                current.stack.as_deref(),
                Naming::AsItCame,
            )
            .unwrap();
        assert_eq!(published.stack, current.stack);
        assert_ne!(published.document, id);
        assert_eq!(app.gallery().len(), 3);
        assert!(!moved.exists());
        assert_eq!(artwork_colour(&dest.join(&published.document)), [40, 50, 60, 255]);
        assert_eq!(folders.take_brought(), FolderBroughtIn { updated: 1, ..FolderBroughtIn::default() });
        assert_eq!(std::fs::read(package).unwrap(), bytes);
    }
}

#[test]
fn location_checked_app_document_import_keeps_published_copy_if_original_moves_late() {
    use craft_plugin_host::documents::{DocumentAccess, DocumentError, Naming};

    let app = App::bare("checked-parent-late");
    // i18n: literal — synthetic artwork.
    let original = app.artwork("Dragon", [2, 2, 2, 255]);
    // i18n: literal — synthetic artwork.
    let anchor = app.artwork("Anchor", [11, 12, 13, 255]);
    let stack = PathBuf::from(app.store.stack(vec![anchor.to_string_lossy().into_owned()]));
    let id = folder_name(&original);
    let moved = stack.join(&id);
    let folders = app.folders();
    let documents = crate::documents::AppDocuments { folders: &folders, open: None };
    let listed = documents.list().unwrap().into_iter().find(|doc| doc.document == id).unwrap();
    assert_eq!(listed.stack, None);
    let package = app.root.join("Checked.procraft");
    // i18n: literal — synthetic artwork.
    let bytes = package_bytes("Dragon", [40, 50, 60, 255]);
    std::fs::write(&package, &bytes).unwrap();
    let (store, source, dest) = (Arc::clone(&app.store), original.clone(), stack.clone());
    let published = Arc::new(Mutex::new(None));
    let seen = Arc::clone(&published);
    crate::documents::brought_hook::on_brought(Box::new(move |new| {
        store.move_entry(source.to_string_lossy().into_owned(), 0, Some(dest.to_string_lossy().into_owned()));
        *seen.lock().unwrap() = Some(new.to_path_buf());
    }));
    let result =
        documents.import_checked_at(&package, "Checked.procraft", &id, &listed.revision, None, Naming::AsItCame);
    assert!(matches!(result, Err(DocumentError::Retained(_))));
    assert!(!original.exists());
    assert_eq!(artwork_colour(&moved), [2, 2, 2, 255]);
    assert_eq!(revision_of(&moved).as_ref(), Some(&listed.revision));
    let new = published.lock().unwrap().take().unwrap();
    assert_eq!(artwork_colour(&new), [40, 50, 60, 255]);
    assert_eq!(new.parent(), Some(Path::new(&app.store.root())));
    assert_eq!(app.gallery().len(), 3);
    assert_eq!(folders.take_brought(), FolderBroughtIn { copies: 1, ..FolderBroughtIn::default() });
    assert_eq!(std::fs::read(package).unwrap(), bytes);
}

/// The bundled V2 plugin actually observes the old root location, then another genuine Gallery
/// move happens during the earlier rename proof or during the replacement's own provider read.
#[test]
fn v2_location_checked_replacement_preserves_moved_original_and_copies_beside_it() {
    on_both(|edition| {
        if edition != Edition::V2 {
            return;
        }
        for earlier in [true, false] {
            let app = App::new(&format!("checked-move-between-{earlier}"), &["keep_artworks", "bring_in"]);
            // i18n: literal — synthetic artwork.
            let original = app.artwork("Dragon", [2, 2, 2, 255]);
            // i18n: literal — synthetic artwork.
            let anchor = app.artwork("Anchor", [11, 12, 13, 255]);
            let stack = PathBuf::from(app.store.stack(vec![anchor.to_string_lossy().into_owned()]));
            let id = folder_name(&original);
            let moved = stack.join(&id);
            app.saved(&original);
            let saved = std::fs::read(original.join("artwork.json")).unwrap();
            let revision = revision_of(&original).unwrap();
            if earlier {
                // i18n: literal — synthetic artwork.
                let probe = app.artwork("Bird", [31, 32, 33, 255]);
                app.saved(&probe);
                std::fs::rename(app.folder.join("Bird.procraft"), app.folder.join("Kite.procraft")).unwrap();
            }
            // i18n: literal — synthetic artwork.
            let bytes = package_bytes("Dragon", [40, 50, 60, 255]);
            app.written_elsewhere("Dragon.procraft", &bytes);
            let (store, source, dest) = (Arc::clone(&app.store), original.clone(), stack.clone());
            let fired = Arc::new(AtomicBool::new(false));
            let did_move = Arc::clone(&fired);
            let before_reads = app.access.reads.load(Ordering::Relaxed);
            *app.access.while_reading.lock().unwrap() = Some(Box::new(move || {
                if !did_move.swap(true, Ordering::Relaxed) {
                    store.move_entry(
                        source.to_string_lossy().into_owned(),
                        0,
                        Some(dest.to_string_lossy().into_owned()),
                    );
                }
            }));
            let brought = app.plugins.gallery_opened(Arc::clone(&app.store));
            *app.access.while_reading.lock().unwrap() = None;
            assert!(fired.load(Ordering::Relaxed));
            // Early proof + copy, or checked provider read + copy. No second replacement.
            assert_eq!(app.access.reads.load(Ordering::Relaxed) - before_reads, 2);
            assert_eq!((brought.added, brought.updated, brought.copies), (0, 0, 1));
            assert!(!original.exists());
            assert_eq!(std::fs::read(moved.join("artwork.json")).unwrap(), saved);
            assert_eq!(revision_of(&moved).as_ref(), Some(&revision));
            assert_eq!(artwork_colour(&moved), [2, 2, 2, 255]);
            let gallery = app.gallery();
            assert_eq!(gallery.len(), if earlier { 4 } else { 3 });
            // i18n: literal — synthetic artwork name and the existing copy suffix.
            let copy = gallery.iter().find(|(name, _)| name == "Dragon (from folder)").unwrap();
            assert_eq!(copy.1.parent(), Some(stack.as_path()));
            assert_eq!(artwork_colour(&copy.1), [40, 50, 60, 255]);
            assert_eq!(std::fs::read(app.folder.join("Dragon.procraft")).unwrap(), bytes);
            assert_eq!(app.plugins.gallery_opened(Arc::clone(&app.store)), FolderBroughtIn::default());
            assert_eq!(app.gallery().len(), if earlier { 4 } else { 3 });
        }
    });
}

/// An artwork opened while its newer package is read out of the folder (the gallery was looked at
/// before that) is never brought in over: its folder stays, and what came is kept beside it.
#[test]
fn an_artwork_opened_while_its_newer_package_is_read_is_not_brought_in_over() {
    on_both(|_edition| {
        let app = App::new("opened-meanwhile", &["keep_artworks", "bring_in"]);
        let dragon = app.artwork("Dragon", [2, 2, 2, 255]);
        app.saved(&dragon);
        app.written_elsewhere("Dragon.procraft", &package_bytes("Dragon", [40, 50, 60, 255]));
        let open = CanvasSession::open(dragon.to_string_lossy().into_owned()).unwrap();
        let (dir, session) = (dragon.clone(), Arc::downgrade(&open));
        let meanwhile: Box<dyn Fn() + Send + Sync> = Box::new(move || opened(&dir, session.clone()));
        *app.access.while_reading.lock().unwrap() = Some(meanwhile);
        let brought = app.plugins.gallery_opened(Arc::clone(&app.store));
        *app.access.while_reading.lock().unwrap() = None;
        assert_eq!((brought.updated, brought.copies), (0, 1));
        assert!(dragon.exists(), "the open artwork's folder was taken away");
        assert_eq!(artwork_colour(&dragon), [2, 2, 2, 255]);
        app.kept_beside(&dragon, [40, 50, 60, 255]);
    });
}

/// One painted on, saved and shut again while its newer package is read out of the folder is no
/// longer as the two were: what was painted stays, and what came is kept beside it.
#[test]
fn an_artwork_painted_on_while_its_newer_package_is_read_keeps_what_was_painted() {
    on_both(|_edition| {
        let app = App::new("painted-meanwhile", &["keep_artworks", "bring_in"]);
        let dragon = app.artwork("Dragon", [2, 2, 2, 255]);
        app.saved(&dragon);
        app.written_elsewhere("Dragon.procraft", &package_bytes("Dragon", [40, 50, 60, 255]));
        let paints = app.painter(&dragon, [11, 12, 13, 255]);
        *app.access.while_reading.lock().unwrap() = Some(Box::new(paints));
        let brought = app.plugins.gallery_opened(Arc::clone(&app.store));
        *app.access.while_reading.lock().unwrap() = None;
        assert_eq!((brought.updated, brought.copies), (0, 1));
        assert_eq!(artwork_colour(&dragon), [11, 12, 13, 255]);
        app.kept_beside(&dragon, [40, 50, 60, 255]);
    });
}

/// An artwork is in use from the moment it is opened, not only once it is kept saved in its folder: a
/// plugin's import in its place is refused, before the package is read and after. A late refusal
/// leaves the already published document beside the original; an early refusal makes no copy.
/// Shut, it is replaced; opened only to be read, or as it can't be opened, its folder isn't held.
#[test]
fn a_plugins_import_never_takes_the_folder_of_an_artwork_just_opened() {
    use craft_plugin_host::documents::{DocumentAccess, DocumentError, Placing};
    EDITION.set(Edition::V2);
    let app = App::new("import-open", &[]);
    let (dragon, other) = (app.artwork("Dragon", [2, 2, 2, 255]), app.artwork("Other", [3, 3, 3, 255]));
    let package = app.root.join("Newer.procraft");
    std::fs::write(&package, package_bytes("Dragon", [40, 50, 60, 255])).unwrap();
    let folders = app.folders();
    folders.note_gallery(PathBuf::from(app.store.root()));
    let documents = crate::documents::AppDocuments { folders: &folders, open: None };
    let id = folder_name(&dragon);
    let import = || documents.import(&package, "Newer.procraft", Placing::Replace(&id), Naming::AsItCame);
    let artworks = || std::fs::read_dir(app.store.root()).unwrap().flatten().filter(|e| e.path().is_dir()).count();
    let open = |dir: &Path| CanvasSession::open(dir.to_string_lossy().into_owned());
    let (before, held) = (artworks(), Arc::new(Mutex::new(None)));

    // opened while the package was read
    let (dir, opened) = (dragon.clone(), Arc::clone(&held));
    crate::documents::brought_hook::on_brought(Box::new(move |_| {
        *opened.lock().unwrap() = Some(open(&dir).unwrap());
    }));
    assert!(matches!(import(), Err(DocumentError::Retained(_))));
    assert_eq!(folders.take_brought().copies, 1);
    // open before: no second copy
    assert!(matches!(import(), Err(DocumentError::Busy(_))));
    assert_eq!((artworks(), artwork_colour(&dragon)), (before + 1, [2, 2, 2, 255]));
    assert_eq!(folders.take_brought(), FolderBroughtIn::default());
    // being opened
    let opening = Opening::begin(&dragon);
    *held.lock().unwrap() = None;
    assert!(matches!(import(), Err(DocumentError::Busy(_))));
    drop(opening);

    // painted on, saved and shut again while the package was read. The incoming artwork is
    // already visible too: actually adopt and edit it in another saved session before refusal.
    let paint_original = app.painter(&dragon, [11, 12, 13, 255]);
    let adopted_package = app.root.join("Adopted.procraft");
    std::fs::write(&adopted_package, package_bytes("Adopted", [71, 72, 73, 255])).unwrap();
    let adopted = Arc::new(Mutex::new(None));
    let captured = Arc::clone(&adopted);
    crate::documents::brought_hook::on_brought(Box::new(move |new| {
        assert_eq!(artwork_colour(new), [40, 50, 60, 255]);
        paint_original();
        let session = CanvasSession::open_package(adopted_package.to_string_lossy().into_owned()).unwrap();
        session.save(new.to_string_lossy().into_owned()).unwrap();
        drop(session);
        let open = open(new).unwrap();
        *captured.lock().unwrap() = Some((new.to_path_buf(), open));
    }));
    let error = import().unwrap_err();
    assert!(matches!(&error, DocumentError::Retained(_)));
    let api = error.to_api();
    assert_eq!(api.code, "retained");
    let (kept, open_adopted) = adopted.lock().unwrap().take().unwrap();
    assert!(api.message.contains(&folder_name(&kept)));
    assert!(unless_in_use(&kept, || ()).is_none());
    assert_eq!((artworks(), artwork_colour(&dragon)), (before + 2, [11, 12, 13, 255]));
    assert_eq!(folders.take_brought(), FolderBroughtIn { copies: 1, ..FolderBroughtIn::default() });
    drop(open_adopted);
    assert_eq!(artwork_colour(&kept), [71, 72, 73, 255]);
    assert_eq!(artwork_name(&kept), "Adopted");

    // another one open, this one only read or not openable: replaced
    let _other = open(&other).unwrap();
    let _read = CanvasSession::open_to_read(dragon.to_string_lossy().into_owned()).unwrap();
    let whole = std::fs::read(dragon.join("artwork.json")).unwrap();
    std::fs::write(dragon.join("artwork.json"), b"{").unwrap();
    assert!(open(&dragon).is_err());
    std::fs::write(dragon.join("artwork.json"), whole).unwrap();
    let placed = import().unwrap();
    assert!(!dragon.exists());
    let new = Path::new(&app.store.root()).join(placed.document);
    assert_eq!((artworks(), artwork_colour(&new)), (before + 2, [40, 50, 60, 255]));
    assert_eq!(artwork_colour(&kept), [71, 72, 73, 255]);
    assert_eq!(folders.take_brought(), FolderBroughtIn { updated: 1, ..FolderBroughtIn::default() });
}

#[test]
fn a_plugins_import_with_refused_gallery_order_keeps_both_published_artworks() {
    use craft_plugin_host::documents::{DocumentAccess, DocumentError, Placing};
    EDITION.set(Edition::V2);
    let app = App::new("import-order-refused", &[]);
    let original = app.artwork("Original", [4, 5, 6, 255]);
    let package = app.root.join("Incoming.procraft");
    let bytes = package_bytes("Incoming", [81, 82, 83, 255]);
    std::fs::write(&package, &bytes).unwrap();
    let folders = app.folders();
    let documents = crate::documents::AppDocuments { folders: &folders, open: None };
    let root = PathBuf::from(app.store.root());
    let id = folder_name(&original);
    // Keep this incoming artwork unmodified: the order admission itself must refuse.
    crate::documents::brought_hook::on_brought(Box::new(move |new| {
        assert_eq!(artwork_colour(new), [81, 82, 83, 255]);
        assert_eq!(unless_in_use(new, || ()), Some(()));
    }));
    let error = crate::gallery::listing_hook::with_missing(&root, original.file_name().unwrap(), || {
        documents.import(&package, "Incoming.procraft", Placing::Replace(&id), Naming::AsItCame)
    })
    .unwrap_err();
    assert!(matches!(&error, DocumentError::Retained(_)));
    let gallery = app.gallery();
    assert_eq!(gallery.len(), 2);
    // i18n: literal — synthetic fixture title.
    let (_, incoming) = gallery.iter().find(|(name, _)| name == "Incoming").unwrap();
    assert!(error.to_api().message.contains(&folder_name(incoming)));
    assert_eq!(artwork_colour(&original), [4, 5, 6, 255]);
    assert_eq!(artwork_colour(incoming), [81, 82, 83, 255]);
    assert_eq!(std::fs::read(package).unwrap(), bytes);
    assert_eq!(folders.take_brought(), FolderBroughtIn { copies: 1, ..FolderBroughtIn::default() });
}

/// An import that already published the artwork isn't a fresh failed import if the user moves it
/// before its entry is reconstructed. All three placement routes report the actual publication.
#[test]
fn a_plugins_import_with_moved_published_artwork_returns_retained_receipt() {
    use craft_plugin_host::documents::{DocumentAccess, DocumentError, Placing};
    EDITION.set(Edition::V2);
    for mode in ["new", "beside", "replace"] {
        let app = App::new(&format!("import-receipt-{mode}"), &[]);
        let original = app.artwork("Original", [4, 5, 6, 255]);
        let anchor = app.artwork("Stack anchor", [7, 8, 9, 255]);
        let stack = app.store.stack(vec![anchor.to_string_lossy().into_owned()]);
        assert!(!stack.is_empty());
        let package = app.root.join("Incoming.procraft");
        let bytes = package_bytes("Incoming", [81, 82, 83, 255]);
        std::fs::write(&package, &bytes).unwrap();
        let id = folder_name(&original);
        let placing = match mode {
            "new" => Placing::New,
            "beside" => Placing::Beside(&id),
            "replace" => Placing::Replace(&id),
            _ => unreachable!(),
        };
        let folders = app.folders();
        let documents = crate::documents::AppDocuments { folders: &folders, open: None };
        let moved = Arc::new(Mutex::new(None));
        let (captured, store, into) = (Arc::clone(&moved), Arc::clone(&app.store), stack.clone());
        crate::documents::brought_hook::on_before_receipt(Box::new(move |new| {
            assert!(new.join("artwork.json").is_file());
            let dest = Path::new(&into).join(new.file_name().unwrap());
            store.move_entry(new.to_string_lossy().into_owned(), 0, Some(into));
            assert!(!new.exists(), "the real Gallery move must retire the old path");
            assert!(dest.join("artwork.json").is_file());
            *captured.lock().unwrap() = Some(dest);
        }));

        let error = documents.import(&package, "Incoming.procraft", placing, Naming::AsItCame).unwrap_err();
        assert!(matches!(&error, DocumentError::Retained(_)));
        let api = error.to_api();
        assert_eq!(api.code, "retained");
        let dest = moved.lock().unwrap().take().unwrap();
        let incoming = folder_name(&dest);
        assert!(api.message.contains(&incoming));
        assert_eq!(artwork_colour(&dest), [81, 82, 83, 255]);
        let listed = documents.list().unwrap();
        let kept = listed.iter().find(|doc| doc.document == incoming).unwrap();
        assert_eq!(kept.name, "Incoming");
        let stack_id = folder_name(Path::new(&stack));
        assert_eq!(kept.stack.as_deref(), Some(stack_id.as_str()));
        assert_eq!(listed.len(), if mode == "replace" { 2 } else { 3 }, "{mode}");
        assert_eq!(original.exists(), mode != "replace");
        if mode != "replace" {
            assert_eq!(artwork_colour(&original), [4, 5, 6, 255]);
        }
        assert_eq!(std::fs::read(package).unwrap(), bytes);
        let expected = match mode {
            "new" => FolderBroughtIn { added: 1, ..FolderBroughtIn::default() },
            "beside" => FolderBroughtIn { copies: 1, ..FolderBroughtIn::default() },
            "replace" => FolderBroughtIn { updated: 1, ..FolderBroughtIn::default() },
            _ => unreachable!(),
        };
        assert_eq!(folders.take_brought(), expected);
    }
}

/// The exact old pathname may now contain a different, perfectly valid saved document, even
/// with the same change count. A completed publication is not an association with that occupant.
#[test]
fn a_plugins_import_with_substituted_published_artwork_returns_retained_receipt() {
    use craft_plugin_host::documents::{DocumentAccess, DocumentError, Placing};
    EDITION.set(Edition::V2);
    for (mode, before_placement) in [("new", false), ("beside", false), ("replace", false), ("replace", true)] {
        let app = App::new(&format!("import-substituted-{mode}-{before_placement}"), &[]);
        // i18n: literal — synthetic fixture content.
        let original = app.artwork("Original", [4, 5, 6, 255]);
        let original_header = std::fs::read(original.join("artwork.json")).unwrap();
        // i18n: literal — synthetic fixture content.
        let foreign = app.artwork("Foreign", [12, 13, 14, 255]);
        let foreign_header = std::fs::read(foreign.join("artwork.json")).unwrap();
        // i18n: literal — synthetic fixture content.
        let sentinel = b"foreign bytes outside the import";
        std::fs::write(foreign.join("foreign.keep"), sentinel).unwrap();
        // i18n: literal — synthetic fixture content.
        let anchor = app.artwork("Stack anchor", [7, 8, 9, 255]);
        let stack = app.store.stack(vec![anchor.to_string_lossy().into_owned()]);
        assert!(!stack.is_empty());
        let package = app.root.join("Incoming.procraft");
        // i18n: literal — synthetic fixture content.
        let bytes = package_bytes("Incoming", [81, 82, 83, 255]);
        std::fs::write(&package, &bytes).unwrap();
        let id = folder_name(&original);
        let placing = match mode {
            "new" => Placing::New,
            "beside" => Placing::Beside(&id),
            "replace" => Placing::Replace(&id),
            _ => unreachable!(),
        };
        let folders = app.folders();
        let documents = crate::documents::AppDocuments { folders: &folders, open: None };
        let moved = Arc::new(Mutex::new(None));
        let (captured, store, into) = (Arc::clone(&moved), Arc::clone(&app.store), stack.clone());
        let hook = Box::new(move |new: &Path| {
            assert_eq!(artwork_colour(new), [81, 82, 83, 255]);
            // Both freshly saved packages have the same first-save change count.
            assert_eq!(revision_of(new).as_deref(), Some("0"));
            assert_eq!(revision_of(&foreign), revision_of(new));
            let dest = Path::new(&into).join(new.file_name().unwrap());
            let incoming_header = std::fs::read(new.join("artwork.json")).unwrap();
            store.move_entry(new.to_string_lossy().into_owned(), 0, Some(into));
            assert!(!new.exists(), "the actual Gallery move vacates the published pathname");
            // A different document taking that name is visible and readable, not an I/O error.
            std::fs::rename(&foreign, new).unwrap();
            assert_eq!(artwork_name(new), "Foreign");
            assert_eq!(revision_of(new), revision_of(&dest));
            *captured.lock().unwrap() = Some((dest, new.to_path_buf(), incoming_header));
        });
        if before_placement {
            crate::documents::brought_hook::on_brought(hook);
        } else {
            crate::documents::brought_hook::on_before_receipt(hook);
        }
        let error = documents.import(&package, "Incoming.procraft", placing, Naming::AsItCame).unwrap_err();
        assert!(matches!(&error, DocumentError::Retained(_)));
        let (dest, occupant, incoming_header) = moved.lock().unwrap().take().unwrap();
        let api = error.to_api();
        assert_eq!(api.code, "retained");
        assert!(api.message.contains(&folder_name(&dest)));
        assert_eq!(std::fs::read(dest.join("artwork.json")).unwrap(), incoming_header);
        assert_eq!(std::fs::read(occupant.join("artwork.json")).unwrap(), foreign_header);
        assert_eq!(std::fs::read(occupant.join("foreign.keep")).unwrap().as_slice(), sentinel);
        assert_eq!(artwork_colour(&dest), [81, 82, 83, 255]);
        assert_eq!(artwork_colour(&occupant), [12, 13, 14, 255]);
        assert_eq!(original.exists(), mode != "replace" || before_placement);
        if original.exists() {
            assert_eq!(std::fs::read(original.join("artwork.json")).unwrap(), original_header);
            assert_eq!(artwork_colour(&original), [4, 5, 6, 255]);
        }
        assert_eq!(std::fs::read(package).unwrap(), bytes);
        let expected = match (mode, before_placement) {
            ("new", _) => FolderBroughtIn { added: 1, ..FolderBroughtIn::default() },
            ("beside", _) | ("replace", true) => FolderBroughtIn { copies: 1, ..FolderBroughtIn::default() },
            ("replace", false) => FolderBroughtIn { updated: 1, ..FolderBroughtIn::default() },
            _ => unreachable!(),
        };
        assert_eq!(folders.take_brought(), expected);
    }
}

/// A save to the same incoming directory is also a different receipt, even without a move.
#[test]
fn a_plugins_replacement_with_edited_incoming_returns_retained_receipt() {
    use craft_plugin_host::documents::{DocumentAccess, DocumentError, Placing};
    EDITION.set(Edition::V2);
    for before_placement in [false, true] {
        let app = App::new(&format!("import-edited-incoming-{before_placement}"), &[]);
        // i18n: literal — synthetic fixture content.
        let original = app.artwork("Original", [4, 5, 6, 255]);
        let original_header = std::fs::read(original.join("artwork.json")).unwrap();
        let package = app.root.join("Incoming.procraft");
        // i18n: literal — synthetic fixture content.
        let bytes = package_bytes("Incoming", [81, 82, 83, 255]);
        std::fs::write(&package, &bytes).unwrap();
        let edited = app.root.join("Edited.procraft");
        // i18n: literal — synthetic fixture content.
        std::fs::write(&edited, package_bytes("Edited", [91, 92, 93, 255])).unwrap();
        let folders = app.folders();
        let documents = crate::documents::AppDocuments { folders: &folders, open: None };
        let kept = Arc::new(Mutex::new(None));
        let captured = Arc::clone(&kept);
        let hook = Box::new(move |new: &Path| {
            let before = revision_of(new).unwrap();
            let session = CanvasSession::open_package(edited.to_string_lossy().into_owned()).unwrap();
            session.save(new.to_string_lossy().into_owned()).unwrap();
            drop(session);
            assert_ne!(revision_of(new).unwrap(), before);
            *captured.lock().unwrap() = Some(new.to_path_buf());
        });
        if before_placement {
            crate::documents::brought_hook::on_brought(hook);
        } else {
            crate::documents::brought_hook::on_before_receipt(hook);
        }
        let id = folder_name(&original);
        let error =
            documents.import(&package, "Incoming.procraft", Placing::Replace(&id), Naming::AsItCame).unwrap_err();
        assert!(matches!(&error, DocumentError::Retained(_)));
        let kept = kept.lock().unwrap().take().unwrap();
        assert!(error.to_api().message.contains(&folder_name(&kept)));
        assert_eq!(artwork_name(&kept), "Edited");
        assert_eq!(artwork_colour(&kept), [91, 92, 93, 255]);
        assert_eq!(original.exists(), before_placement);
        if before_placement {
            assert_eq!(std::fs::read(original.join("artwork.json")).unwrap(), original_header);
            assert_eq!(artwork_colour(&original), [4, 5, 6, 255]);
        }
        assert_eq!(std::fs::read(package).unwrap(), bytes);
        let expected = if before_placement {
            FolderBroughtIn { copies: 1, ..FolderBroughtIn::default() }
        } else {
            FolderBroughtIn { updated: 1, ..FolderBroughtIn::default() }
        };
        assert_eq!(folders.take_brought(), expected);
    }
}

/// The order file may be staged while the incoming document changes. The order's directory
/// membership can still be correct; do not retire the original after that change.
#[cfg(unix)]
#[test]
fn a_plugins_replacement_rechecks_incoming_after_order_publication() {
    use craft_plugin_host::documents::{DocumentAccess, DocumentError, Placing};
    EDITION.set(Edition::V2);
    let app = App::new("import-order-incoming-changed", &[]);
    // i18n: literal — synthetic fixture content.
    let original = app.artwork("Original", [4, 5, 6, 255]);
    let original_header = std::fs::read(original.join("artwork.json")).unwrap();
    let package = app.root.join("Incoming.procraft");
    // i18n: literal — synthetic fixture content.
    let bytes = package_bytes("Incoming", [81, 82, 83, 255]);
    std::fs::write(&package, &bytes).unwrap();
    let held = Arc::new(Mutex::new(None::<PathBuf>));
    let captured = Arc::clone(&held);
    crate::documents::brought_hook::on_brought(Box::new(move |new| {
        *captured.lock().unwrap() = Some(new.to_path_buf());
    }));
    let captured = Arc::clone(&held);
    let root = PathBuf::from(app.store.root());
    let folders = app.folders();
    let documents = crate::documents::AppDocuments { folders: &folders, open: None };
    let id = folder_name(&original);
    let error = crate::gallery::listing_hook::after_order_stage(
        &root,
        move || {
            let dir = captured.lock().unwrap().clone().unwrap();
            // An external valid metadata update while the same order's members are admitted.
            let file = dir.join("artwork.json");
            let mut metadata: serde_json::Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
            // i18n: literal — synthetic fixture content.
            metadata["name"] = json!("Edited during order");
            metadata["changes"] = json!(metadata["changes"].as_u64().unwrap() + 1);
            std::fs::write(file, serde_json::to_vec(&metadata).unwrap()).unwrap();
        },
        || documents.import(&package, "Incoming.procraft", Placing::Replace(&id), Naming::AsItCame),
    )
    .unwrap_err();
    assert!(matches!(&error, DocumentError::Retained(_)));
    let incoming = held.lock().unwrap().take().unwrap();
    assert!(error.to_api().message.contains(&folder_name(&incoming)));
    assert_eq!(artwork_name(&incoming), "Edited during order");
    assert_eq!(artwork_colour(&incoming), [81, 82, 83, 255]);
    assert_eq!(std::fs::read(original.join("artwork.json")).unwrap(), original_header);
    assert_eq!(artwork_colour(&original), [4, 5, 6, 255]);
    assert_eq!(std::fs::read(package).unwrap(), bytes);
    assert_eq!(folders.take_brought(), FolderBroughtIn { copies: 1, ..FolderBroughtIn::default() });
}

#[test]
fn an_artwork_changed_on_both_sides_is_kept_both_ways() {
    on_both(|_edition| {
        let app = App::new("both", &["keep_artworks", "bring_in"]);
        let dragon = app.artwork("Dragon", [2, 2, 2, 255]);
        app.saved(&dragon);
        // changed here (saved, its package not written yet) and there
        app.switch("keep_artworks", false);
        app.save_over(&dragon, "Dragon", [11, 12, 13, 255]);
        app.saved(&dragon);
        let theirs = package_bytes("Dragon", [70, 80, 90, 255]);
        app.written_elsewhere("Dragon.procraft", &theirs);
        let brought = app.plugins.gallery_opened(Arc::clone(&app.store));
        assert_eq!((brought.added, brought.updated, brought.copies), (0, 0, 1));
        // the gallery's as it was, and theirs beside it as a copy, named plainly
        assert_eq!(artwork_colour(&dragon), [11, 12, 13, 255]);
        let copy = app.gallery().into_iter().find(|(n, _)| n == "Dragon (from folder)").unwrap().1;
        assert_eq!(artwork_colour(&copy), [70, 80, 90, 255]);
        assert_eq!(app.folder_files().get("Dragon.procraft"), Some(&theirs), "the folder's left as it was");
        // not brought in twice
        assert_eq!(app.plugins.gallery_opened(Arc::clone(&app.store)), FolderBroughtIn::default());
        // writing again: ours goes there (theirs is kept as the copy), and the copy has a file of its own
        app.switch("keep_artworks", true);
        app.saved(&dragon);
        app.saved(&copy);
        let files = app.folder_files();
        assert_eq!(files.keys().collect::<Vec<_>>(), ["Dragon.procraft", "Dragon_from_folder.procraft"]);
        assert_eq!(package_says(files.get("Dragon_from_folder.procraft").unwrap()).0, "Dragon (from folder)");
        // an artwork open here is changed here: never brought in over
        app.written_elsewhere("Dragon.procraft", &package_bytes("Dragon", [1, 1, 1, 255]));
        let open = CanvasSession::open(dragon.to_string_lossy().into_owned()).unwrap();
        opened(&dragon, Arc::downgrade(&open));
        let brought = app.plugins.gallery_opened(Arc::clone(&app.store));
        assert_eq!((brought.updated, brought.copies), (0, 1));
        assert!(dragon.exists());
    });
}

#[test]
fn nothing_in_the_folder_is_ever_taken_away() {
    on_both(|_edition| {
        let app = App::new("kept", &["keep_artworks", "keep_videos", "bring_in"]);
        app.written_elsewhere("Theirs.procraft", &package_bytes("Theirs", [9, 9, 9, 255]));
        app.written_elsewhere("Dragon.procraft", &package_bytes("Someone else's dragon", [9, 9, 9, 255]));
        app.written_elsewhere("readme.txt", b"hello");
        let a = app.artwork("Dragon", [1, 0, 0, 255]);
        let b = app.artwork("Wyvern", [0, 1, 0, 255]);
        for round in 0..4u8 {
            app.save_over(&a, "Dragon", [round, 0, 0, 255]);
            app.saved(&a);
            app.saved(&b);
            app.plugins.gallery_opened(Arc::clone(&app.store));
            app.written_elsewhere("Wyvern.procraft", &package_bytes("Wyvern", [round, round, 1, 255]));
            app.plugins.gallery_opened(Arc::clone(&app.store));
            // renamed: its file renamed with it
            app.store.rename(a.to_string_lossy().into_owned(), format!("Dragon {round}"));
            app.saved(&a);
            let video = app.root.join("lapse.mp4");
            std::fs::write(&video, [round; 64]).unwrap();
            app.video(&video, "Wyvern");
            app.store.delete(b.to_string_lossy().into_owned());
        }
        let seen = app.access.seen.lock().unwrap().clone();
        let there: BTreeSet<String> = app.folder_files().into_keys().collect();
        // a file of the app's renamed with its artwork is still there, under the name it took
        let renamed = app.access.renamed.lock().unwrap().clone();
        let gone: Vec<&String> =
            seen.difference(&there).filter(|n| !renamed.iter().any(|(from, _)| from == *n)).collect();
        println!(
            "{} files seen in the folder over the run, {} there now, {} renamed with their artworks, {} gone",
            seen.len(),
            there.len(),
            renamed.len(),
            gone.len()
        );
        assert!(gone.is_empty(), "taken away: {gone:?}");
        assert!(renamed.len() >= 4, "{renamed:?}");
        assert!(renamed.iter().all(|(from, _)| from != "Dragon.procraft" && from != "Theirs.procraft"), "{renamed:?}");
        assert_eq!(app.folder_files().get("readme.txt").map(Vec::as_slice), Some(b"hello".as_slice()));
        let someone = app.folder_files().get("Dragon.procraft").cloned().unwrap();
        assert_eq!(
            package_says(&someone).0,
            "Someone else's dragon",
            "a file the app didn't write is never written over"
        );
    });
}

#[test]
fn a_folder_out_of_reach_is_told_once_and_again_after_it_was_reached() {
    on_both(|edition| {
        let app = App::new("reach", &["keep_artworks", "bring_in"]);
        let dir = app.artwork("Out of reach", [1, 2, 3, 255]);
        app.access.unreachable.store(true, Ordering::Relaxed);
        let mut told = Vec::new();
        // what each says: the app's words for version 1's, the plugin's own for version 2's
        let said = |told: &[String]| {
            told.len() == 1
                && match edition {
                    Edition::V1 => told[0] == FOLDER_UNREACHABLE,
                    Edition::V2 => told[0].contains("can't be reached"),
                }
        };
        for _ in 0..5 {
            app.saved(&dir);
            told.extend(app.told());
            told.extend(app.plugins.gallery_opened(Arc::clone(&app.store)).notice);
            told.extend(app.told());
        }
        println!("folder out of reach through 5 saves and 5 gallery openings: told {} time(s)", told.len());
        assert!(said(&told), "{told:?}");
        // the app goes on: the artwork as it was, nothing in the gallery changed
        assert_eq!(app.gallery().len(), 1);
        assert!(Stamp::of_artwork(&dir).is_some());
        // reached again: works, and the next time it can't be, told again, once
        app.access.unreachable.store(false, Ordering::Relaxed);
        app.saved(&dir);
        assert_eq!(app.folder_files().len(), 1);
        app.access.unreachable.store(true, Ordering::Relaxed);
        let mut again = Vec::new();
        for _ in 0..3 {
            app.saved(&dir);
            again.extend(app.told());
            again.extend(app.plugins.gallery_opened(Arc::clone(&app.store)).notice);
            again.extend(app.told());
        }
        assert!(said(&again), "{again:?}");
        // a folder picked again starts afresh
        app.access.unreachable.store(false, Ordering::Relaxed);
        assert!(app.plugins.set_folder(
            format!("{ID}.folder"),
            app.folder.to_string_lossy().into_owned(),
            "Synced".to_owned()
        ));
        app.done();
        assert_eq!(app.told(), Vec::<String>::new());
    });
}

#[test]
fn a_session_tells_a_folder_out_of_reach_with_its_other_notices() {
    let app = App::new("session-told", &["keep_artworks"]);
    let s = CanvasSession::new(16, 16);
    s.use_plugins(Arc::clone(&app.plugins));
    app.folders().unreachable("gone");
    assert_eq!(s.take_failure().as_deref(), Some(FOLDER_UNREACHABLE));
    assert_eq!(s.take_failure(), None);
}

#[test]
fn with_the_plugin_off_nothing_goes_to_a_folder_or_comes_from_one() {
    on_both(|edition| {
        for (name, on) in [("off", &[][..]), ("features-off", &["none"][..]), ("no-folder", &["all"][..])] {
            let app = App::new(name, &[]);
            if on == ["none"] {
                // on, its features each off
                assert!(app.plugins.set_on(ID.to_owned(), true));
            }
            if on == ["all"] {
                // on, every feature on, but no folder picked
                assert!(app.plugins.clear_file(format!("{ID}.folder")));
                assert!(app.plugins.set_on(ID.to_owned(), true));
                for feature in ["keep_artworks", "keep_videos", "bring_in"] {
                    assert!(app.plugins.set_switch(format!("{ID}.{feature}"), true));
                }
            }
            app.done();
            app.written_elsewhere("Theirs.procraft", &package_bytes("Theirs", [9, 9, 9, 255]));
            let dir = app.artwork("Mine", [1, 1, 1, 255]);
            let package = app.root.join("mine.procraft");
            std::fs::write(&package, package_bytes("Mine", [1, 1, 1, 255])).unwrap();
            let s = CanvasSession::open_package(package.to_string_lossy().into_owned()).unwrap();
            s.use_plugins(Arc::clone(&app.plugins));
            for _ in 0..20 {
                s.save(dir.to_string_lossy().into_owned()).unwrap();
            }
            let video = app.root.join("lapse.mp4");
            std::fs::write(&video, [1u8; 16]).unwrap();
            assert!(!app.plugins.video_exported(video.to_string_lossy().into_owned(), "Mine".to_owned()));
            assert_eq!(app.plugins.gallery_opened(Arc::clone(&app.store)), FolderBroughtIn::default());
            app.done();
            println!("{name}: 20 saves, a video and the gallery: {} calls on the folder", app.access.calls());
            assert_eq!(app.access.calls(), 0, "{name}");
            assert_eq!(app.cpu.made.load(Ordering::Relaxed), 0, "{name}");
            let folders = app.folders();
            let queue = locked(&folders.queue);
            // (version 1's features on wake the app's worker, which finds no folder and stops a
            // second later; off, nothing wakes it)
            let woken = edition == Edition::V1 && name == "no-folder";
            assert!(queue.jobs.is_empty() && (woken || !queue.worker), "{name}");
            drop(queue);
            assert_eq!(app.folder_files().keys().collect::<Vec<_>>(), ["Theirs.procraft"]);
            assert_eq!(app.gallery().len(), 1);
        }
    });
}

/// Durable card choice is one publication. Failed clear or reselection cannot change the last
/// committed location/display label or its receipts; a successful tombstone wins over old files.
#[test]
fn folder_card_selection_and_clear_are_atomic_across_restart_and_old_receipt_namespace() {
    on_both(|_| {
        let app = App::new("atomic-folder-choice", &["keep_artworks"]);
        let dir = app.artwork("Mine", [8, 9, 10, 255]);
        app.saved(&dir);
        let plugins_dir = app.root.join("plugins");
        let key = format!("{ID}.folder");
        let location = app.folder.to_string_lossy().into_owned();
        let prior = app.plugins.folder_grants(ID).notes_path("folder").unwrap();
        let receipt = std::fs::read(&prior).unwrap();
        let state = crate::plugin_file::folder_choice_path(&plugins_dir, ID, &key);
        let first = std::fs::read(&state).unwrap();
        let (legacy, label_path, _) = crate::plugin_file::chosen_folder_paths(&plugins_dir, ID, &key);
        // Simulate older installation files the modern committed choice explicitly supersedes.
        std::fs::write(&legacy, &location).unwrap();
        std::fs::write(&label_path, "Stale legacy label").unwrap();
        let other = app.root.join("Other");
        std::fs::create_dir(&other).unwrap();
        let new_location = other.to_string_lossy().into_owned();
        let old_generation = app.folders().generation();
        let disk = crate::storage::FullDisk::at(state.parent().unwrap(), 0);
        assert!(!app.plugins.clear_file(key.clone()));
        assert!(!app.plugins.set_folder(key.clone(), new_location.clone(), "Other label".into()));
        drop(disk);
        assert_eq!(app.folders().generation(), old_generation);
        assert_eq!(std::fs::read(&state).unwrap(), first);
        assert_eq!(std::fs::read(&prior).unwrap(), receipt);
        assert_eq!(app.plugins.folder_grants(ID).get("folder").unwrap().location, location);
        let reload = Plugins::with_store(plugins_dir.to_string_lossy().into_owned());
        let grant = reload.folder_grants(ID);
        assert_eq!(grant.get("folder").unwrap().location, location);
        assert_eq!(grant.get("folder").unwrap().label, "Synced");
        assert_eq!(grant.notes_path("folder"), Some(prior.clone()));
        drop(reload);

        // Capture a real guarded native provider capability before revocation. Admission after
        // successful clear cannot write via this old generation, even if the folder still exists.
        let access: Arc<dyn FolderAccess> = app.access.clone();
        let stale = HostAccess(access, app.folders(), old_generation);
        let source = app.root.join("stale.procraft");
        std::fs::write(&source, package_bytes("Stale", [1, 1, 1, 255])).unwrap();
        assert!(app.plugins.clear_file(key.clone()));
        assert_ne!(app.folders().generation(), old_generation);
        assert!(app.plugins.folder_grants(ID).get("folder").is_none());
        assert!(
            craft_plugin_host::folders::FolderAccess::write_whole(&stale, &location, "Stale.procraft", &source)
                .is_err()
        );
        assert!(!app.folder.join("Stale.procraft").exists());
        assert_eq!(std::fs::read(&prior).unwrap(), receipt);
        assert!(legacy.is_file(), "legacy location may survive; its tombstone is authoritative");
        let reload = Plugins::with_store(plugins_dir.to_string_lossy().into_owned());
        assert!(reload.folder_grants(ID).get("folder").is_none(), "must not resurrect the legacy destination");
        drop(reload);

        assert!(app.plugins.set_folder(key.clone(), new_location.clone(), "Other label".into()));
        let next = app.plugins.folder_grants(ID);
        assert_eq!(next.get("folder").unwrap().location, new_location);
        assert_eq!(next.get("folder").unwrap().label, "Other label");
        let fresh = next.notes_path("folder").unwrap();
        assert_ne!(fresh, prior);
        assert!(!fresh.exists());
        assert_eq!(std::fs::read(&prior).unwrap(), receipt);
        // Choosing the same location under a different label preserves its generation namespace.
        assert!(app.plugins.set_folder(key, new_location, "Updated label".into()));
        assert_eq!(app.plugins.folder_grants(ID).notes_path("folder"), Some(fresh));
    });
}

/// A version 2 message admitted before a successful clear cannot resolve a newer folder midway
/// through its multi-call plan, and an already queued legacy job cannot run under the new owner.
#[test]
fn storage_folder_pending_message_and_job_refuse_newly_selected_destination() {
    EDITION.set(Edition::V2);
    let app = App::new("stale-folder-message", &["keep_artworks"]);
    let old = app.folders().generation();
    let host = app.plugins.hooks().v2_host(ID).unwrap();
    let mut state = crate::plugin_host::tests::state_of(host);
    state.begin_message();
    let key = format!("{ID}.folder");
    assert!(app.plugins.clear_file(key.clone()));
    assert!(app.plugins.set_folder(key, app.folder.to_string_lossy().into_owned(), "Again".into()));
    assert_eq!(
        crate::plugin_api::call(&mut state, "files.note", json!({ "folder": "folder" }))
            .map_err(|e| e.to_json()["error"].clone()),
        Err(json!("refused"))
    );
    assert_eq!(
        crate::plugin_api::call(&mut state, "timers.after", json!({ "ms": 10 }))
            .map_err(|e| e.to_json()["error"].clone()),
        Err(json!("refused"))
    );
    let dir = app.artwork("Stale job", [1, 2, 3, 255]);
    let job = Job {
        work: Work::Artwork { dir, session: Weak::new(), first: Instant::now(), tries: 0 },
        due: Instant::now(),
        generation: old,
    };
    assert!(app.folders().run(job).is_none());
    assert_eq!(app.cpu.made.load(Ordering::Relaxed), 0);
    assert_eq!(app.access.writes.load(Ordering::Relaxed), 0);
    state.begin_message();
    assert!(crate::plugin_api::call(&mut state, "files.note", json!({ "folder": "folder" })).is_ok());
}

/// A legacy opaque provider location is not a human label: trimming distinct filesystem names
/// redirects synchronization. Actual Unix directories with trailing space and NBSP are distinct.
#[cfg(unix)]
#[test]
fn legacy_folder_choice_preserves_exact_location_whitespace_on_restart() {
    let app = App::new("legacy-folder-whitespace", &[]);
    let plugins_dir = app.root.join("plugins");
    let key = format!("{ID}.folder");
    let state = crate::plugin_file::folder_choice_path(&plugins_dir, ID, &key);
    std::fs::remove_file(state).unwrap();
    let (legacy, label, _) = crate::plugin_file::chosen_folder_paths(&plugins_dir, ID, &key);
    let plain = app.root.join("Art");
    std::fs::create_dir(&plain).unwrap();
    let source = app.root.join("art.procraft");
    let bytes = package_bytes("Exact", [1, 2, 3, 255]);
    std::fs::write(&source, &bytes).unwrap();
    for leaf in ["Art ", "Art\u{00a0}"] {
        let actual = app.root.join(leaf);
        std::fs::create_dir(&actual).unwrap();
        let location = actual.to_string_lossy().into_owned();
        std::fs::write(&legacy, &location).unwrap();
        std::fs::write(&label, "  Art shelf  ").unwrap();
        let reload = Plugins::with_store(plugins_dir.to_string_lossy().into_owned());
        let grants = reload.folder_grants(ID);
        let grant = grants.get("folder").unwrap();
        assert_eq!(grant.location, location);
        assert_eq!(grant.label, "Art shelf");
        PlainFolderAccess
            .write_whole(grant.location.clone(), "kept.procraft".into(), source.to_string_lossy().into_owned())
            .unwrap();
        assert_eq!(std::fs::read(actual.join("kept.procraft")).unwrap(), bytes);
        assert!(!plain.join("kept.procraft").exists());
    }
}

#[test]
fn each_feature_names_the_folder_only_while_it_is_on_and_one_is_picked() {
    let app = App::new("features", &[]);
    let folders = app.folders();
    let named = |folders: &Folders| {
        [Hook::ArtworkSaved, Hook::VideoExported, Hook::GalleryOpened].map(|h| folders.target(h).is_some())
    };
    assert_eq!(named(&folders), [false; 3], "the plugin off");
    assert!(app.plugins.set_on(ID.to_owned(), true));
    assert_eq!(named(&folders), [false; 3], "on, no feature on");
    assert!(app.plugins.set_switch(format!("{ID}.keep_videos"), true));
    assert_eq!(named(&folders), [false, true, false]);
    assert!(app.plugins.set_switch(format!("{ID}.bring_in"), true));
    assert_eq!(named(&folders), [false, true, true]);
    // no folder picked: none named
    assert!(app.plugins.clear_file(format!("{ID}.folder")));
    assert_eq!(named(&folders), [false; 3]);
    let card = app.plugins.plugins().into_iter().find(|p| p.id == ID).unwrap();
    assert!(matches!(card.top.as_slice(), [PluginControl::Folder { control }] if control.location.is_none()));
    assert!(card.features.iter().all(|f| f.controls.is_empty()));
    // picked again, kept through a start
    let location = app.folder.to_string_lossy().into_owned();
    assert!(app.plugins.set_folder(format!("{ID}.folder"), location.clone(), "Synced".to_owned()));
    let again = Plugins::with_store(app.root.join("plugins").to_string_lossy().into_owned());
    let card = again.plugins().into_iter().find(|p| p.id == ID).unwrap();
    match card.top.as_slice() {
        [PluginControl::Folder { control }] => {
            assert_eq!(
                (control.chosen.as_deref(), control.location.as_deref()),
                (Some("Synced"), Some(location.as_str()))
            );
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_storage_folder_the_app_comes_with_names_its_folder_as_its_features_say() {
    let root = std::env::temp_dir().join(format!("procraft-folders-bundled-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("synced")).unwrap();
    let plugins = Plugins::with_bundled(root.join("plugins").to_string_lossy().into_owned());
    let card = plugins.plugins().into_iter().find(|p| p.id == ID).unwrap();
    assert!(!card.on, "it comes off");
    // version 2: it does the work itself, told what each feature needs (nothing while it is off)
    assert_eq!(card.api, 1);
    let hooks = plugins.hooks();
    let told = |plugins: &Plugins| {
        quiet(plugins);
        [Hook::ArtworkSaved, Hook::VideoExported, Hook::GalleryOpened].map(|h| hooks.listens(h))
    };
    let location = root.join("synced").to_string_lossy().into_owned();
    assert!(plugins.set_folder(format!("{ID}.folder"), location.clone(), "Synced".to_owned()));
    assert_eq!(told(&plugins), [false; 3], "off");
    assert!(plugins.set_on(ID.to_owned(), true));
    let started = Instant::now();
    while hooks.v2_host(ID).is_none() {
        assert!(started.elapsed() < Duration::from_secs(30), "it never ran");
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(told(&plugins), [false; 3], "on, every feature off");
    for (feature, now) in
        [("keep_artworks", [true, false, false]), ("keep_videos", [true, true, false]), ("bring_in", [true; 3])]
    {
        assert!(plugins.set_switch(format!("{ID}.{feature}"), true));
        assert_eq!(told(&plugins), now, "{feature}");
    }
    // the folder granted to it by its card's key, its notes kept where the app keeps a card's
    let grants = plugins.folder_grants(ID);
    assert_eq!(grants.get("folder").map(|g| g.location.as_str()), Some(location.as_str()));
    let notes =
        crate::plugin_file::chosen_folder_paths(Path::new(&root.join("plugins")), ID, &format!("{ID}.folder")).2;
    assert_eq!(grants.notes_path("folder"), Some(notes));
    // and the version 1 work done for none of it
    let folders = plugins.folders();
    assert!(
        [Hook::ArtworkSaved, Hook::VideoExported, Hook::GalleryOpened].iter().all(|h| folders.target(*h).is_none())
    );
    // the card: the folder at its top, the three features under it with their words
    let card = plugins.plugins().into_iter().find(|p| p.id == ID).unwrap();
    assert!(
        matches!(card.top.as_slice(), [PluginControl::Folder { control }] if control.chosen.as_deref() == Some("Synced"))
    );
    let features: Vec<&str> = card.features.iter().map(|f| f.control.label.as_str()).collect();
    assert_eq!(
        features,
        ["Keep artworks in a folder", "Save time-lapse videos there", "Bring in changes from the folder"]
    );
    assert!(card.features.iter().all(|f| !f.description.is_empty()));
    assert!(card.features.last().unwrap().description.starts_with("Careful"));
    assert!(plugins.clear_file(format!("{ID}.folder")));
    assert!(plugins.folder_grants(ID).get("folder").is_none(), "no folder picked");
    drop(plugins);
    let _ = std::fs::remove_dir_all(&root);
}

/// Version 2's own waits: saves close together are one package once they stop, as version 1's
/// were (its waits made 1/66 as long).
#[test]
fn version_2_s_saves_close_together_are_one_package_once_they_stop() {
    EDITION.set(Edition::V2);
    let running = Running(Edition::V2);
    let app = App::new("settle-v2", &["keep_artworks"]);
    // 150 ms after the last save, at most 1.8 s after the first
    app.plugins.scale_timers(0.015);
    let dir = app.artwork("Settled", [1, 2, 3, 255]);
    let started = Instant::now();
    for _ in 0..20 {
        app.plugins
            .hooks()
            .post_v2(crate::plugin_host::PluginEvent::DocumentSave, &crate::project::document_saved(&dir));
        std::thread::sleep(Duration::from_millis(10));
    }
    app.done();
    let made = app.cpu.made.load(Ordering::Relaxed);
    println!("20 saves 10 ms apart: {made} package, written {:?} after the first", started.elapsed());
    assert_eq!(made, 1);
    assert_eq!(app.folder_files().len(), 1);
    drop(running);
}

/// An artwork busy each time its package is asked for (a stroke under way) is asked again before
/// long, and written once it can be.
#[test]
fn a_busy_artwork_is_written_once_it_can_be() {
    on_both(|_edition| {
        let app = App::new("busy", &["keep_artworks"]);
        let dir = app.artwork("Busy", [1, 2, 3, 255]);
        app.cpu.busy.store(3, Ordering::Relaxed);
        app.saved(&dir);
        assert_eq!(app.cpu.made.load(Ordering::Relaxed), 1);
        assert_eq!(app.folder_files().keys().collect::<Vec<_>>(), ["Busy.procraft"]);
        assert_eq!(app.access.writes.load(Ordering::Relaxed), 1);
    });
}

#[test]
fn a_time_lapse_video_goes_into_the_folder_too() {
    on_both(|_edition| {
        let app = App::new("video", &["keep_videos"]);
        let video = app.root.join("export.mp4");
        std::fs::write(&video, [1u8; 100]).unwrap();
        app.video(&video, "Dragon");
        assert_eq!(app.folder_files().get("Dragon time-lapse.mp4").map(Vec::len), Some(100));
        // exported again: over its own
        std::fs::write(&video, [2u8; 50]).unwrap();
        app.video(&video, "Dragon");
        assert_eq!(app.folder_files().get("Dragon time-lapse.mp4").map(Vec::len), Some(50));
        // one there someone else wrote under that name: never over it
        app.written_elsewhere("Wyvern time-lapse.mp4", &[9u8; 10]);
        app.video(&video, "Wyvern");
        let files = app.folder_files();
        assert_eq!(files.get("Wyvern time-lapse.mp4").map(Vec::len), Some(10));
        assert_eq!(files.get("Wyvern time-lapse 2.mp4").map(Vec::len), Some(50));
        // the video stays where the app made it, and the copy version 2's was handed is let go
        assert!(video.exists());
        let handed = app.root.join("plugins").join(ID).join("data").join(crate::plugin_host::EXPORTS);
        assert_eq!(std::fs::read_dir(handed).map_or(0, Iterator::count), 0);
    });
}

/// In an app whose videos are animations (`export.done` of kind `video`), version 2's puts each one
/// exported in the folder under the name the app gave it, over its own as a time-lapse goes over
/// its own; another kind of export (a picture) stays out.
#[test]
fn an_animation_video_exported_goes_into_the_folder_under_its_own_name() {
    EDITION.set(Edition::V2);
    let running = Running(Edition::V2);
    let app = App::new("animation", &["keep_videos"]);
    let video = app.root.join("Walk cycle.mp4");
    std::fs::write(&video, [3u8; 40]).unwrap();
    app.plugins.export_done("video", &video, "Walk cycle");
    app.done();
    std::fs::write(&video, [4u8; 30]).unwrap();
    app.plugins.export_done("video", &video, "Walk cycle");
    app.done();
    let picture = app.root.join("Walk cycle.png");
    std::fs::write(&picture, [5u8; 20]).unwrap();
    app.plugins.export_done("image", &picture, "Walk cycle");
    app.done();
    let files = app.folder_files();
    assert_eq!(files.keys().collect::<Vec<_>>(), ["Walk cycle.mp4"]);
    assert_eq!(files.get("Walk cycle.mp4").map(Vec::len), Some(30));
    drop(running);
}

/// The packages written for the folder are Share's, byte for byte: made from the artwork while it
/// is open (20 saves of it, painted between), and from its folder once it was left.
#[test]
fn twenty_saves_of_an_open_artwork_write_shares_package_each_time() {
    on_both(|_edition| {
        use crate::tests::{pixel, sample, session};
        let Some(s) = session(96, 96) else { return };
        let app = App::new("share", &["keep_artworks"]);
        app.folders().use_maker(Arc::new(SharePackages), AT_ONCE);
        let dir = PathBuf::from(app.store.new_folder(None));
        let at = dir.to_string_lossy().into_owned();
        s.set_name("Share's".to_owned());
        s.use_plugins(Arc::clone(&app.plugins));
        // open there, as the app keeps it saved there
        opened(&dir, Arc::downgrade(&s));
        let share = app.root.join("share.procraft");
        let mut took = Duration::ZERO;
        for i in 0..20 {
            let y = 8.0 + i as f32 * 4.0;
            s.set_color((i as f32 * 0.37).fract(), 0.5, 0.2);
            s.stroke_begin(crate::PointerKind::Stylus, vec![sample(8.0, y, 0.0)]);
            s.stroke_add(vec![sample(80.0, y + 3.0, 16.0)]);
            s.stroke_end(vec![]);
            let _ = pixel(&s, 0, 0);
            s.save(at.clone()).unwrap();
            let started = Instant::now();
            app.done();
            took += started.elapsed();
            s.export_package(share.to_string_lossy().into_owned(), seed_of(&dir), time_lapse_of(&dir)).unwrap();
            let files = app.folder_files();
            assert_eq!(files.len(), 1, "save {i}");
            assert_eq!(files.get("Shares.procraft"), Some(&std::fs::read(&share).unwrap()), "save {i}");
        }
        println!("20 saves: 20 packages identical to Share's, {:?} each on average", took / 20);
        assert_eq!(app.access.writes.load(Ordering::Relaxed), 20);
        // painted on once more and left: written again from its folder, as Share makes it of the
        // artwork opened again
        s.stroke_begin(crate::PointerKind::Stylus, vec![sample(8.0, 90.0, 0.0)]);
        s.stroke_add(vec![sample(80.0, 92.0, 16.0)]);
        s.stroke_end(vec![]);
        let _ = pixel(&s, 0, 0);
        let saved = Arc::clone(&s).save_to_leave(at.clone());
        assert_eq!(saved, crate::project::Leaving::Left);
        s.release_canvas();
        app.saved(&dir);
        let again = CanvasSession::open(at.clone()).unwrap();
        assert!(again.prepare_offscreen());
        again.export_package(share.to_string_lossy().into_owned(), seed_of(&dir), time_lapse_of(&dir)).unwrap();
        assert_eq!(app.folder_files().get("Shares.procraft"), Some(&std::fs::read(&share).unwrap()));
    });
}

/// The package made for a plugin's folder waits for a stroke under way, and never cuts it short.
#[test]
fn a_package_waits_for_a_stroke_under_way() {
    use crate::tests::{pixel, sample, session};
    let Some(s) = session(64, 64) else { return };
    let to = std::env::temp_dir().join(format!("procraft-folders-busy-{}.procraft", std::process::id()));
    s.stroke_begin(crate::PointerKind::Stylus, vec![sample(8.0, 8.0, 0.0)]);
    s.stroke_add(vec![sample(40.0, 20.0, 16.0)]);
    let made = s.export_package_when(to.to_string_lossy().into_owned(), 1, None, true).unwrap();
    assert!(!made && !to.exists(), "not while a stroke is under way");
    assert!(s.shared.lock().stroke.is_some(), "the stroke goes on");
    s.stroke_end(vec![]);
    let _ = pixel(&s, 0, 0);
    assert!(s.export_package_when(to.to_string_lossy().into_owned(), 1, None, true).unwrap());
    assert!(menrva_engine::native::read(&std::fs::read(&to).unwrap()).is_ok());
    let _ = std::fs::remove_file(&to);
}

/// The artwork in `dir` opened in the app and left as it was: its time on it counted, saved as
/// leaving saves it, the plugin told (as the session tells it) and its work done.
fn opened_and_left(app: &App, dir: &Path) {
    let at = dir.to_string_lossy().into_owned();
    let s = CanvasSession::open(at.clone()).unwrap();
    s.use_plugins(Arc::clone(&app.plugins));
    Arc::clone(&s).start_autosave(at.clone());
    s.add_tracked_time(90_000);
    s.stop_autosave();
    s.save(at).unwrap();
    app.done();
}

#[test]
fn renaming_an_artwork_renames_its_file_in_the_folder_and_writes_no_second_one() {
    on_both(|_edition| {
        // #441: renamed in the app, it was written under its new name beside the old file, which
        // every other device then brought in as a second artwork
        let app = App::new("rename", &["keep_artworks", "bring_in"]);
        let dir = app.artwork("1", [5, 6, 7, 255]);
        app.saved(&dir);
        assert_eq!(app.folder_files().keys().collect::<Vec<_>>(), ["1.procraft"]);
        app.store.rename(dir.to_string_lossy().into_owned(), "2".to_owned());
        app.saved(&dir);
        let files = app.folder_files();
        assert_eq!(files.keys().collect::<Vec<_>>(), ["2.procraft"], "one file, renamed");
        assert_eq!(package_says(files.get("2.procraft").unwrap()).0, "2");
        assert_eq!(*app.access.renamed.lock().unwrap(), [("1.procraft".to_owned(), "2.procraft".to_owned())]);
        // nothing comes back in from it, and saves as it was write nothing more
        assert_eq!(app.plugins.gallery_opened(Arc::clone(&app.store)), FolderBroughtIn::default());
        let writes = app.access.writes.load(Ordering::Relaxed);
        opened_and_left(&app, &dir);
        assert_eq!(app.access.writes.load(Ordering::Relaxed), writes, "left as it was: not written again");
        assert_eq!(app.gallery().len(), 1);
        // a folder that can't rename its files: written on under the name it has, never a second file
        app.access.fail_renames.store(true, Ordering::Relaxed);
        app.store.rename(dir.to_string_lossy().into_owned(), "3".to_owned());
        app.saved(&dir);
        let files = app.folder_files();
        assert_eq!(files.keys().collect::<Vec<_>>(), ["2.procraft"]);
        assert_eq!(package_says(files.get("2.procraft").unwrap()).0, "3");
        // and renamed once it can be
        app.access.fail_renames.store(false, Ordering::Relaxed);
        app.save_over(&dir, "3", [8, 8, 8, 255]);
        app.saved(&dir);
        assert_eq!(app.folder_files().keys().collect::<Vec<_>>(), ["3.procraft"]);
        assert_eq!(app.plugins.gallery_opened(Arc::clone(&app.store)), FolderBroughtIn::default());
        assert_eq!(app.gallery().len(), 1);
    });
}

#[test]
fn an_artwork_opened_and_left_as_it_was_takes_a_newer_one_from_the_folder_over_it() {
    on_both(|_edition| {
        // #441: edited on another device, then opened (and left) here before the gallery brought it
        // in: leaving saved it, which counted as a change here, so the newer one came in beside it as
        // a copy "(from folder)", and this one went to the folder under a name of its own
        let app = App::new("left-as-it-was", &["keep_artworks", "bring_in"]);
        let dragon = app.artwork("Dragon", [2, 2, 2, 255]);
        app.saved(&dragon);
        let writes = app.access.writes.load(Ordering::Relaxed);
        app.written_elsewhere("Dragon.procraft", &package_bytes("Dragon", [40, 50, 60, 255]));
        opened_and_left(&app, &dragon);
        assert_eq!(app.access.writes.load(Ordering::Relaxed), writes, "nothing written over theirs, nor beside it");
        let brought = app.plugins.gallery_opened(Arc::clone(&app.store));
        assert_eq!((brought.added, brought.updated, brought.copies), (0, 1, 0));
        let gallery = app.gallery();
        assert_eq!(gallery.len(), 1, "{gallery:?}");
        let now = &gallery[0].1;
        assert_eq!(artwork_colour(now), [40, 50, 60, 255]);
        // painted on here from then on, it goes over the same file
        app.save_over(now, "Dragon", [9, 9, 9, 255]);
        app.saved(now);
        let files = app.folder_files();
        assert_eq!(files.keys().collect::<Vec<_>>(), ["Dragon.procraft"]);
        assert_ne!(files.get("Dragon.procraft"), Some(&package_bytes("Dragon", [40, 50, 60, 255])), "written over");
        assert_eq!(app.plugins.gallery_opened(Arc::clone(&app.store)), FolderBroughtIn::default());
    });
}

#[test]
fn a_file_renamed_in_the_folder_by_another_device_is_followed_not_brought_in_again() {
    on_both(|_edition| {
        let app = App::new("renamed-there", &["keep_artworks", "bring_in"]);
        let dragon = app.artwork("Dragon", [2, 2, 2, 255]);
        app.saved(&dragon);
        // another device's artwork renamed: the file renamed as it was (its size and time kept)
        std::fs::rename(app.folder.join("Dragon.procraft"), app.folder.join("Wyvern.procraft")).unwrap();
        let brought = app.plugins.gallery_opened(Arc::clone(&app.store));
        assert_eq!(brought, FolderBroughtIn::default(), "followed, nothing brought in");
        // saved here as it was: nothing written, the old name not put back
        opened_and_left(&app, &dragon);
        assert_eq!(app.folder_files().keys().collect::<Vec<_>>(), ["Wyvern.procraft"]);
        // then written there with its new name: it comes in over this one
        app.written_elsewhere("Wyvern.procraft", &package_bytes("Wyvern", [3, 3, 3, 255]));
        let brought = app.plugins.gallery_opened(Arc::clone(&app.store));
        assert_eq!((brought.added, brought.updated, brought.copies), (0, 1, 0));
        let gallery = app.gallery();
        assert_eq!(gallery.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(), ["Wyvern"]);
        // and painted on here, it goes over that file
        app.save_over(&gallery[0].1, "Wyvern", [4, 4, 4, 255]);
        app.saved(&gallery[0].1);
        assert_eq!(app.folder_files().keys().collect::<Vec<_>>(), ["Wyvern.procraft"]);
    });
}

#[test]
fn same_stamp_unrelated_folder_package_keeps_its_own_artwork_and_bytes() {
    on_both(|_edition| {
        let app = App::new("renamed-unrelated", &["keep_artworks", "bring_in"]);
        // Two real, independently readable packages. Equalize only their ZIP comment length,
        // not their actual document bytes: a deterministic collision in size/time metadata.
        let mut old = package_bytes("Dragon", [2, 4, 6, 255]);
        let mut unrelated = package_bytes("Wyvern", [7, 9, 11, 255]);
        let size = old.len().max(unrelated.len());
        for bytes in [&mut old, &mut unrelated] {
            let end = bytes.len();
            assert_eq!(&bytes[end - 22..end - 18], b"PK\x05\x06");
            assert_eq!(&bytes[end - 2..], &[0, 0]);
            bytes[end - 2..end].copy_from_slice(&u16::try_from(size - end).unwrap().to_le_bytes());
            bytes.resize(size, 0);
        }
        assert_ne!(old, unrelated);
        assert_eq!(package_says(&old), ("Dragon".into(), [2, 4, 6, 255]));
        assert_eq!(package_says(&unrelated), ("Wyvern".into(), [7, 9, 11, 255]));
        app.written_elsewhere("Dragon.procraft", &old);
        let imported = app.plugins.gallery_opened(Arc::clone(&app.store));
        assert_eq!((imported.added, imported.updated, imported.copies), (1, 0, 0));
        let original = app.gallery().into_iter().find(|(n, _)| n == "Dragon").unwrap().1;
        let from = app.folder.join("Dragon.procraft");
        let to = app.folder.join("Wyvern.procraft");
        let time = std::fs::metadata(&from).unwrap().modified().unwrap();
        std::fs::remove_file(&from).unwrap();
        std::fs::write(&to, &unrelated).unwrap();
        std::fs::File::options().write(true).open(&to).unwrap().set_modified(time).unwrap();
        assert_eq!(std::fs::metadata(&to).unwrap().modified().unwrap(), time);
        let brought = app.plugins.gallery_opened(Arc::clone(&app.store));
        assert_eq!((brought.added, brought.updated, brought.copies), (1, 0, 0));
        let gallery = app.gallery();
        assert_eq!(gallery.len(), 2);
        assert!(gallery.iter().any(|(n, d)| n == "Dragon" && d == &original));
        let other = gallery.iter().find(|(n, _)| n == "Wyvern").unwrap().1.clone();
        assert_ne!(original, other);
        assert_eq!(artwork_colour(&original), [2, 4, 6, 255]);
        assert_eq!(artwork_colour(&other), [7, 9, 11, 255]);
        app.save_over(&original, "Dragon", [33, 44, 55, 255]);
        assert_eq!(artwork_colour(&original), [33, 44, 55, 255]);
        // The CPU export double encodes a fingerprint of document and layer files,
        // not the input's paint colour. Independently make the expected package
        // from the exact original owner before invoking the sync path.
        let expected_path = app.root.join("expected-dragon.procraft");
        assert!(CpuPackages::default().make(None, &original, &expected_path).unwrap());
        let expected = std::fs::read(expected_path).unwrap();
        app.saved(&original);
        let files = app.folder_files();
        assert_eq!(files.get("Wyvern.procraft"), Some(&unrelated), "never overwrite an unrelated file");
        assert_eq!(package_says(files.get("Dragon_2.procraft").unwrap()), package_says(&expected));
        assert_eq!(package_says(&expected).0, "Dragon");
        assert_eq!(app.plugins.gallery_opened(Arc::clone(&app.store)), FolderBroughtIn::default());
        assert_eq!(artwork_colour(&other), [7, 9, 11, 255]);
    });
}

#[test]
fn a_file_taken_out_of_the_folder_is_not_put_back_unless_its_artwork_changes() {
    on_both(|_edition| {
        let app = App::new("taken-out", &["keep_artworks"]);
        let dragon = app.artwork("Dragon", [2, 2, 2, 255]);
        app.saved(&dragon);
        std::fs::remove_file(app.folder.join("Dragon.procraft")).unwrap();
        opened_and_left(&app, &dragon);
        assert!(app.folder_files().is_empty(), "not put back");
        app.save_over(&dragon, "Dragon", [3, 3, 3, 255]);
        app.saved(&dragon);
        let files = app.folder_files();
        assert_eq!(files.len(), 1, "{:?}", files.keys());
        assert_eq!(package_says(files.values().next().unwrap()).0, "Dragon");
    });
}

#[test]
fn saves_count_what_changed_an_artwork_not_its_being_saved() {
    use crate::tests::{sample, session};
    let Some(s) = session(32, 32) else { return };
    let root = std::env::temp_dir().join(format!("procraft-folders-changes-{}", crate::gallery::fresh_name()));
    let store = ArtworkStore::open(root.to_string_lossy().into_owned());
    let at = store.new_folder(None);
    let dir = PathBuf::from(&at);
    s.save(at.clone()).unwrap();
    assert_eq!(crate::project::changes_in(&dir), Some(0), "a new artwork");
    s.save(at.clone()).unwrap();
    assert_eq!(crate::project::changes_in(&dir), Some(0), "saved again as it was");
    s.stroke_begin(crate::PointerKind::Stylus, vec![sample(4.0, 4.0, 0.0)]);
    s.stroke_end(vec![sample(20.0, 20.0, 16.0)]);
    s.save(at.clone()).unwrap();
    assert_eq!(crate::project::changes_in(&dir), Some(1), "painted on");
    s.add_tracked_time(60_000);
    s.save(at.clone()).unwrap();
    assert_eq!(crate::project::changes_in(&dir), Some(1), "only its time counted");
    assert!(s.set_name("Renamed".to_owned()));
    s.save(at.clone()).unwrap();
    assert_eq!(crate::project::changes_in(&dir), Some(2), "renamed");
    // opened again: counted on from there, and opening it is no change
    let again = CanvasSession::open(at.clone()).unwrap();
    Arc::clone(&again).start_autosave(at.clone());
    again.stop_autosave();
    again.save(at.clone()).unwrap();
    assert_eq!(crate::project::changes_in(&dir), Some(2));
    assert!(again.set_name("Again".to_owned()));
    again.save(at.clone()).unwrap();
    assert_eq!(crate::project::changes_in(&dir), Some(3));
    // Leave the actual Gallery artwork before editing its saved title.
    again.release_canvas();
    drop(again);
    s.release_canvas();
    drop(s);
    store.rename(at.clone(), "From the gallery".to_owned());
    assert_eq!(crate::project::changes_in(&dir), Some(4));
    store.rename(at.clone(), "From the gallery".to_owned());
    assert_eq!(crate::project::changes_in(&dir), Some(4), "the same name: no change");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn two_devices_sharing_a_folder_keep_one_file_through_edits_on_each_and_a_rename() {
    on_both(|_edition| {
        // #441 end to end: two devices' apps keeping their artworks in one folder
        let pause = || std::thread::sleep(Duration::from_millis(30));
        let a = App::new("two-a", &["keep_artworks", "bring_in"]);
        let b = App::sharing("two-b", &["keep_artworks", "bring_in"], &a.folder);
        let dragon = a.artwork("Dragon", [1, 2, 3, 255]);
        a.saved(&dragon);
        assert_eq!(b.plugins.gallery_opened(Arc::clone(&b.store)).added, 1);
        let on_b = b.gallery()[0].1.clone();
        // B opened and left it as it was: nothing written back
        opened_and_left(&b, &on_b);
        assert_eq!(b.access.writes.load(Ordering::Relaxed), 0);
        // edited on B, written over the same file
        pause();
        b.save_over(&on_b, "Dragon", [4, 5, 6, 255]);
        b.saved(&on_b);
        assert_eq!(a.folder_files().keys().collect::<Vec<_>>(), ["Dragon.procraft"]);
        // A opens and leaves it before its gallery brings that in: nothing written, beside or over
        let writes = a.access.writes.load(Ordering::Relaxed);
        opened_and_left(&a, &dragon);
        assert_eq!(a.access.writes.load(Ordering::Relaxed), writes);
        // then its gallery brings B's in over its own: one artwork, B's picture, one file
        let brought = a.plugins.gallery_opened(Arc::clone(&a.store));
        assert_eq!((brought.added, brought.updated, brought.copies), (0, 1, 0));
        let on_a = a.gallery()[0].1.clone();
        assert_eq!(a.gallery().len(), 1);
        let in_folder = |app: &App| package_says(app.folder_files().get("Dragon.procraft").unwrap()).1;
        assert_eq!(artwork_colour(&on_a), in_folder(&a), "B's, as it wrote it");
        assert_eq!(b.plugins.gallery_opened(Arc::clone(&b.store)), FolderBroughtIn::default());
        // edited on A in turn: B takes it over its own
        pause();
        a.save_over(&on_a, "Dragon", [7, 8, 9, 255]);
        a.saved(&on_a);
        let brought = b.plugins.gallery_opened(Arc::clone(&b.store));
        assert_eq!((brought.added, brought.updated, brought.copies), (0, 1, 0));
        assert_eq!(b.gallery().len(), 1);
        assert_eq!(artwork_colour(&b.gallery()[0].1), in_folder(&b), "A's, as it wrote it");
        // renamed on A: the file renamed and written; never a second file
        pause();
        a.store.rename(on_a.to_string_lossy().into_owned(), "Wyvern".to_owned());
        a.saved(&on_a);
        assert_eq!(a.folder_files().keys().collect::<Vec<_>>(), ["Wyvern.procraft"]);
        // B (which saw only the file renamed and rewritten at once) brings it in, and its own copy,
        // left as it was, is never put back in the folder under its old name
        assert_eq!(b.plugins.gallery_opened(Arc::clone(&b.store)).added, 1);
        let old_on_b = b.gallery().into_iter().find(|(n, _)| n == "Dragon").unwrap().1;
        opened_and_left(&b, &old_on_b);
        b.saved(&old_on_b);
        assert_eq!(a.folder_files().keys().collect::<Vec<_>>(), ["Wyvern.procraft"]);
        println!(
            "two devices: {} writes and {} renames by A, {} writes by B, files at the end: {:?}",
            a.access.writes.load(Ordering::Relaxed),
            a.access.renamed.lock().unwrap().len(),
            b.access.writes.load(Ordering::Relaxed),
            a.folder_files().keys().collect::<Vec<_>>()
        );
        drop(b);
    });
}
