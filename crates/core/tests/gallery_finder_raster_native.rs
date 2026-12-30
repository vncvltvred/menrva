//! Real native-written artwork fixtures through the Linux public detached
//! Finder raster preparation API. No GUI or editable session is opened by Finder.
#![cfg(target_os = "linux")]
#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]

use menrva_core::{
    CanvasSession, FinderError, FinderIndex, FinderPrepareError, FinderSort, FinderWorker, ThumbnailImage,
};
use menrva_engine::document::Document;
use std::fs;
use std::os::unix::fs::{MetadataExt, symlink};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

static NEXT: AtomicU64 = AtomicU64::new(0);
const TITLE: &str = "Native raster fixture";
const STRAIGHT: [u8; 24] = [200, 100, 50, 128, 21, 44, 57, 255, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
const PREMULTIPLIED: [u8; 24] = [100, 50, 25, 128, 21, 44, 57, 255, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let seq = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("procraft-finder-raster-{}-{now}-{seq}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        Self(fs::canonicalize(dir).unwrap())
    }
    fn art(&self) -> PathBuf {
        self.0.join("art")
    }
    fn manifest(&self) -> PathBuf {
        self.art().join("artwork.json")
    }
    fn native() -> Self {
        let f = Self::new();
        // Exercise the actual ordinary native writer before showing/preparing
        // a GPU canvas. Do not fabricate, strip fields or flatten a saved
        // manifest to make Finder admission succeed.
        let session = CanvasSession::from_image(
            ThumbnailImage { width: 3, height: 2, rgba: STRAIGHT.to_vec() },
            TITLE.to_owned(),
        );
        let saved = session.save(f.art().to_string_lossy().into_owned());
        assert!(saved.is_ok(), "native saved ordinary raster: {saved:?}");
        drop(session);
        let raw: serde_json::Value = serde_json::from_slice(&fs::read(f.manifest()).unwrap()).unwrap();
        assert_eq!(raw["format"], "procraft-artwork");
        assert!(raw.get("undo_history").is_none(), "expected a newly saved, unedited ordinary fixture");
        f
    }
    fn document(&self) -> Document {
        let raw: serde_json::Value = serde_json::from_slice(&fs::read(self.manifest()).unwrap()).unwrap();
        serde_json::from_value(raw["document"].clone()).unwrap()
    }
    fn layer_id(&self) -> u64 {
        self.document().pixel_layer_ids().next().unwrap().0
    }
    fn layer(&self) -> PathBuf {
        self.art().join("layers").join(format!("{}.png", self.layer_id()))
    }
    fn capture(&self) -> FinderIndex {
        let index = FinderIndex::capture(self.0.clone(), || false).unwrap();
        assert_eq!(index.rows().len(), 1);
        index
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[derive(Debug, PartialEq, Eq)]
struct TreeEntry {
    relative: PathBuf,
    device: u64,
    inode: u64,
    mode: u32,
    links: u64,
    len: u64,
    modified: (i64, i64),
    changed: (i64, i64),
    bytes: Option<Vec<u8>>,
}
fn tree(root: &Path) -> Vec<TreeEntry> {
    fn scan(root: &Path, path: &Path, output: &mut Vec<TreeEntry>) {
        let m = fs::symlink_metadata(path).unwrap();
        let ty = m.file_type();
        let bytes = if ty.is_file() {
            Some(fs::read(path).unwrap())
        } else if ty.is_symlink() {
            Some(fs::read_link(path).unwrap().into_os_string().into_encoded_bytes())
        } else {
            assert!(ty.is_dir());
            None
        };
        output.push(TreeEntry {
            relative: path.strip_prefix(root).unwrap().to_owned(),
            device: m.dev(),
            inode: m.ino(),
            mode: m.mode(),
            links: m.nlink(),
            len: m.len(),
            modified: (m.mtime(), m.mtime_nsec()),
            changed: (m.ctime(), m.ctime_nsec()),
            bytes,
        });
        if ty.is_dir() {
            for entry in fs::read_dir(path).unwrap() {
                scan(root, &entry.unwrap().path(), output);
            }
        }
    }
    let mut output = Vec::new();
    scan(root, root, &mut output);
    output.sort_by(|a, b| a.relative.cmp(&b.relative));
    output
}

fn restore_mtime(path: &Path, old: SystemTime) {
    fs::OpenOptions::new().write(true).open(path).unwrap().set_times(fs::FileTimes::new().set_modified(old)).unwrap();
    assert_eq!(fs::metadata(path).unwrap().modified().unwrap(), old);
}

#[test]
fn finder_public_preview_native_written_exact_white_background_no_files_changed() {
    let f = Fixture::native();
    let before = tree(&f.0);
    let index = f.capture();
    let selected = index.select(0).unwrap();
    let image = index.begin_raster_preparation(&selected).unwrap().finish_public_preview(|| false).unwrap();
    assert_eq!((image.width, image.height), (3, 2));
    assert_eq!(
        image.rgba,
        [
            227, 177, 152, 255, 21, 44, 57, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255,
            255, 255
        ]
    );
    assert_eq!(tree(&f.0), before);
    let probes = AtomicUsize::new(0);
    let _ = index
        .begin_raster_preparation(&selected)
        .unwrap()
        .finish_public_preview(|| {
            probes.fetch_add(1, Ordering::Relaxed);
            false
        })
        .unwrap();
    let final_probe = probes.load(Ordering::Relaxed);
    let calls = AtomicUsize::new(0);
    let result = index
        .begin_raster_preparation(&selected)
        .unwrap()
        .finish_public_preview(|| calls.fetch_add(1, Ordering::Relaxed) + 1 == final_probe);
    assert_eq!(result.err(), Some(FinderPrepareError::Cancelled));
    assert_eq!(calls.load(Ordering::Relaxed), final_probe);
    assert_eq!(tree(&f.0), before);
    println!("FINDER_PUBLIC_PREVIEW_NATIVE_SAVED_READ_ONLY_EXECUTED");
}

#[test]
fn finder_raster_native_writer_detached_exact_pixels_and_no_storage_mutation() {
    let f = Fixture::native();
    let expected_doc = f.document();
    let before = tree(&f.0);
    let index = f.capture();
    let hit = index.query("Native raster", Some((3, 2)), FinderSort::GalleryOrder).unwrap();
    assert_eq!(hit, [0]);
    let selected = index.select(hit[0]).unwrap();
    let prepared = index
        .begin_raster_preparation(&selected)
        .expect("native typed read lease")
        .finish(|| false)
        .expect("verified detached native pixels");
    assert_eq!(prepared.document(), &expected_doc);
    assert_eq!(prepared.name(), TITLE);
    assert_eq!(prepared.layers().len(), 1);
    assert_eq!(prepared.layers()[0].id().0, f.layer_id());
    assert_eq!(prepared.layers()[0].rgba(), PREMULTIPLIED.as_slice());
    assert_eq!(prepared.turns(), 0);
    assert_eq!(tree(&f.0), before, "Finder must not mark, recover, rewrite, create or save anything");
    println!("FINDER_RASTER_NATIVE_PIXELS_EXECUTED");
}

#[test]
fn finder_raster_native_pinned_swaps_and_stale_generation() {
    // Manifest changed after index capture: even same size and exact mtime.
    let f = Fixture::native();
    let index = f.capture();
    let selected = index.select(0).unwrap();
    let manifest = f.manifest();
    let old_time = fs::metadata(&manifest).unwrap().modified().unwrap();
    let mut bytes = fs::read(&manifest).unwrap();
    let start = bytes.windows(TITLE.len()).position(|w| w == TITLE.as_bytes()).unwrap();
    bytes[start] = b'n';
    fs::write(&manifest, &bytes).unwrap();
    restore_mtime(&manifest, old_time);
    assert!(matches!(
        index.begin_raster_preparation(&selected),
        Err(FinderPrepareError::Selection(FinderError::StaleSelection))
    ));

    // After lease acquisition, replace the layer name with a symlink to an
    // external real native artwork. No external source bytes are accepted.
    let f = Fixture::native();
    let outside = Fixture::native();
    let path = f.layer();
    let external = outside.layer();
    let outside_before = tree(&outside.0);
    let index = f.capture();
    let selected = index.select(0).unwrap();
    let preparation = index.begin_raster_preparation(&selected).unwrap();
    fs::rename(&path, f.0.join("old.png")).unwrap();
    symlink(&external, &path).unwrap();
    assert_eq!(preparation.finish(|| false).err(), Some(FinderPrepareError::Stale));
    assert_eq!(tree(&outside.0), outside_before);

    // A same-byte replacement is a new inode, not the selected dependency.
    let f = Fixture::native();
    let path = f.layer();
    let index = f.capture();
    let selected = index.select(0).unwrap();
    let preparation = index.begin_raster_preparation(&selected).unwrap();
    let bytes = fs::read(&path).unwrap();
    fs::rename(&path, f.0.join("old.png")).unwrap();
    fs::write(&path, &bytes).unwrap();
    assert_eq!(preparation.finish(|| false).err(), Some(FinderPrepareError::Stale));

    // A directory swapped to an external symlink during preparation refuses
    // even though the external image would decode and match the original.
    let f = Fixture::native();
    let index = f.capture();
    let selected = index.select(0).unwrap();
    let preparation = index.begin_raster_preparation(&selected).unwrap();
    fs::rename(f.art().join("layers"), f.0.join("old-layers")).unwrap();
    symlink(outside.art().join("layers"), f.art().join("layers")).unwrap();
    assert_eq!(preparation.finish(|| false).err(), Some(FinderPrepareError::Stale));
    assert_eq!(tree(&outside.0), outside_before);

    // Change the held inode in place, retaining length and exact mtime.
    let f = Fixture::native();
    let path = f.layer();
    let index = f.capture();
    let selected = index.select(0).unwrap();
    let preparation = index.begin_raster_preparation(&selected).unwrap();
    let time = fs::metadata(&path).unwrap().modified().unwrap();
    let mut bytes = fs::read(&path).unwrap();
    let n = bytes.len();
    bytes[n - 1] ^= 1;
    fs::write(&path, &bytes).unwrap();
    restore_mtime(&path, time);
    assert_eq!(fs::metadata(&path).unwrap().len(), n as u64);
    assert_eq!(preparation.finish(|| false).err(), Some(FinderPrepareError::Stale));

    // Change a held input during finish via the cancellation probe. The
    // callback does not cancel; it inserts an actual late mutation so the
    // final verification/named receipt must refuse. No success is published.
    let f = Fixture::native();
    let path = f.layer();
    let index = f.capture();
    let selected = index.select(0).unwrap();
    let preparation = index.begin_raster_preparation(&selected).unwrap();
    let time = fs::metadata(&path).unwrap().modified().unwrap();
    let mut changed = fs::read(&path).unwrap();
    let n = changed.len();
    changed[n - 1] ^= 1;
    let calls = AtomicUsize::new(0);
    let did_change = AtomicBool::new(false);
    let result = preparation.finish(|| {
        if calls.fetch_add(1, Ordering::Relaxed) >= 7 && !did_change.swap(true, Ordering::Relaxed) {
            fs::write(&path, &changed).unwrap();
            restore_mtime(&path, time);
        }
        false
    });
    assert!(did_change.load(Ordering::Relaxed), "late mutation was actually executed");
    assert_eq!(result.err(), Some(FinderPrepareError::Stale));

    // Generation invalidation also revokes a fully acquired but unconsumed lease.
    let f = Fixture::native();
    let worker = FinderWorker::new().unwrap();
    let generation = worker.request(f.0.clone()).unwrap();
    let until = Instant::now() + Duration::from_secs(15);
    let done = loop {
        if let Some(done) = worker.poll() {
            break done;
        }
        assert!(Instant::now() < until, "Finder worker did not finish");
        std::thread::sleep(Duration::from_millis(2));
    };
    assert_eq!(done.generation, generation);
    let index = done.result.unwrap();
    let selected = index.select(0).unwrap();
    // Establish the actual final cancellation-probe position from a successful
    // run of this same native input, not a magic assumed iteration count.
    let probes = AtomicUsize::new(0);
    let prepared = index
        .begin_raster_preparation(&selected)
        .unwrap()
        .finish(|| {
            probes.fetch_add(1, Ordering::Relaxed);
            false
        })
        .unwrap();
    assert_eq!(prepared.layers()[0].rgba(), PREMULTIPLIED.as_slice());
    let final_probe = probes.load(Ordering::Relaxed);
    assert!(final_probe > 8);
    let count = AtomicUsize::new(0);
    let preparation = index.begin_raster_preparation(&selected).unwrap();
    assert_eq!(
        preparation.finish(|| { count.fetch_add(1, Ordering::Relaxed) + 1 == final_probe }).err(),
        Some(FinderPrepareError::Cancelled)
    );
    assert_eq!(count.load(Ordering::Relaxed), final_probe);
    // The final callback itself revokes the generation but returns false.
    // An implementation that polls the epoch only before the callback fails.
    let count = AtomicUsize::new(0);
    let preparation = index.begin_raster_preparation(&selected).unwrap();
    assert_eq!(
        preparation
            .finish(|| {
                if count.fetch_add(1, Ordering::Relaxed) + 1 == final_probe {
                    worker.cancel();
                }
                false
            })
            .err(),
        Some(FinderPrepareError::Stale)
    );
    assert_eq!(count.load(Ordering::Relaxed), final_probe);
    assert!(!index.is_current());
    println!("FINDER_RASTER_NATIVE_STALE_EXECUTED");
}

#[test]
fn finder_raster_native_unsupported_missing_linked_and_bad_png_refusals() {
    // Only test setup opens a real saved session by the ordinary native
    // route; the Finder reader must refuse an existing in-process owner.
    let f = Fixture::native();
    let owner = CanvasSession::open(f.art().to_string_lossy().into_owned()).unwrap();
    let i = f.capture();
    let s = i.select(0).unwrap();
    assert!(matches!(i.begin_raster_preparation(&s), Err(FinderPrepareError::Refused)));
    drop(owner);
    assert_eq!(
        i.begin_raster_preparation(&s).unwrap().finish(|| false).unwrap().layers()[0].rgba(),
        PREMULTIPLIED.as_slice()
    );

    let f = Fixture::native();
    fs::write(f.art().join("layers").join(format!("{}.store", f.layer_id())), b"private owner").unwrap();
    let i = f.capture();
    let s = i.select(0).unwrap();
    assert!(matches!(i.begin_raster_preparation(&s), Err(FinderPrepareError::Unsupported)));

    let f = Fixture::native();
    let mut manifest: serde_json::Value = serde_json::from_slice(&fs::read(f.manifest()).unwrap()).unwrap();
    manifest["undo_history"] = serde_json::Value::String("unsupported-history-owner".into());
    fs::write(f.manifest(), serde_json::to_vec(&manifest).unwrap()).unwrap();
    let i = f.capture();
    let s = i.select(0).unwrap();
    assert!(matches!(i.begin_raster_preparation(&s), Err(FinderPrepareError::Unsupported)));

    let f = Fixture::native();
    fs::remove_file(f.layer()).unwrap();
    let i = f.capture();
    let s = i.select(0).unwrap();
    assert!(matches!(i.begin_raster_preparation(&s), Err(FinderPrepareError::Refused)));

    let outside = Fixture::native();
    let f = Fixture::native();
    let target = f.layer();
    fs::remove_file(&target).unwrap();
    symlink(outside.layer(), &target).unwrap();
    let i = f.capture();
    let s = i.select(0).unwrap();
    assert!(matches!(i.begin_raster_preparation(&s), Err(FinderPrepareError::Refused)));
    fs::remove_file(&target).unwrap();
    fs::hard_link(outside.layer(), &target).unwrap();
    let i = f.capture();
    let s = i.select(0).unwrap();
    assert!(matches!(i.begin_raster_preparation(&s), Err(FinderPrepareError::Refused)));

    let f = Fixture::native();
    // A malformed PNG already present at acquisition must not receive the
    // native recovery path's transparent/partial-pixel fallback.
    let path = f.layer();
    let mut bytes = fs::read(&path).unwrap();
    let n = bytes.len();
    bytes[n - 1] ^= 1;
    fs::write(&path, &bytes).unwrap();
    let i = f.capture();
    let s = i.select(0).unwrap();
    assert_eq!(i.begin_raster_preparation(&s).unwrap().finish(|| false).err(), Some(FinderPrepareError::InvalidPixels));

    let f = Fixture::native();
    let i = f.capture();
    let s = i.select(0).unwrap();
    assert_eq!(i.begin_raster_preparation(&s).unwrap().finish(|| true).err(), Some(FinderPrepareError::Cancelled));
    println!("FINDER_RASTER_NATIVE_REFUSALS_EXECUTED");
}
