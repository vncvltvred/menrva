//! Small independent integration-test executable for the Linux Finder's public
//! Rust APIs. The core unit tests remain necessary for private instrumentation
//! (zero enumeration on choose and the synthetic 10,000-row case).
#![cfg(target_os = "linux")]
#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]

use menrva_core::{FinderCompletion, FinderError, FinderIndex, FinderSort, FinderWorker};
use sha2::{Digest, Sha256};
use std::fs;
use std::os::unix::fs::{MetadataExt, symlink};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

static FIXTURE_SEQUENCE: AtomicU64 = AtomicU64::new(0);

struct Gallery(PathBuf);
impl Gallery {
    fn new() -> Self {
        let seq = FIXTURE_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let directory = std::env::temp_dir().join(format!("procraft-finder-public-{}-{now}-{seq}", std::process::id()));
        fs::create_dir(&directory).unwrap();
        // The fixture root has no symlink ancestors, as required by the
        // explicitly Linux-only production implementation.
        Self(fs::canonicalize(directory).unwrap())
    }

    fn write(&self, relative: &str, bytes: &[u8]) {
        let path = self.0.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }

    fn artwork(&self, relative: &str, title: &str, width: u32) {
        let bytes = serde_json::to_vec(&serde_json::json!({
            "name": title, "turns": 6,
            "document": {"width": width, "height": 32, "layers": []}
        }))
        .unwrap();
        self.write(&format!("{relative}/artwork.json"), &bytes);
    }

    fn capture(&self) -> FinderIndex {
        FinderIndex::capture(self.0.clone(), || false).unwrap()
    }
}
impl Drop for Gallery {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

// Capture identities, byte contents, and write/change times (not access times)
// for all ordinary fixtures. A recovery rewrite of identical bytes, a deleted
// empty stack, or a rewritten order file is not allowed to pass as unchanged.
#[derive(Debug, PartialEq, Eq)]
struct TreeEntry {
    relative: PathBuf,
    device: u64,
    inode: u64,
    mode: u32,
    links: u64,
    length: u64,
    modified: (i64, i64),
    changed: (i64, i64),
    contents: Option<Vec<u8>>,
}
fn tree(root: &Path) -> Vec<TreeEntry> {
    fn recurse(root: &Path, path: &Path, rows: &mut Vec<TreeEntry>) {
        let meta = fs::symlink_metadata(path).unwrap();
        let ty = meta.file_type();
        let contents = if ty.is_file() {
            Some(fs::read(path).unwrap())
        } else if ty.is_symlink() {
            Some(fs::read_link(path).unwrap().into_os_string().into_encoded_bytes())
        } else {
            assert!(ty.is_dir());
            None
        };
        rows.push(TreeEntry {
            relative: path.strip_prefix(root).unwrap().to_owned(),
            device: meta.dev(),
            inode: meta.ino(),
            mode: meta.mode(),
            links: meta.nlink(),
            length: meta.len(),
            modified: (meta.mtime(), meta.mtime_nsec()),
            changed: (meta.ctime(), meta.ctime_nsec()),
            contents,
        });
        if ty.is_dir() {
            for entry in fs::read_dir(path).unwrap() {
                recurse(root, &entry.unwrap().path(), rows);
            }
        }
    }
    let mut rows = Vec::new();
    recurse(root, root, &mut rows);
    rows.sort_by(|a, b| a.relative.cmp(&b.relative));
    rows
}

fn mtime(path: &Path, time: SystemTime) {
    fs::OpenOptions::new().write(true).open(path).unwrap().set_times(fs::FileTimes::new().set_modified(time)).unwrap();
}

#[test]
fn finder_public_read_only_gallery_order_and_exact_selection() {
    let g = Gallery::new();
    g.artwork("new-a", "Duplicate", 8);
    g.artwork("new-b", "Duplicate", 16);
    g.artwork("saved", "Duplicate", 128);
    g.artwork("stack/s1", "Duplicate", 32);
    g.artwork("stack/s2", "Other", 64);
    g.write("stack/stack.json", br#"{"name":"Ink Lab"}"#);
    g.write("stack/order.txt", b"s2\ns1\ns2\n");
    g.write("order.txt", b"stack\nsaved\nsaved\nnot-present\n");
    g.write("empty/stack.json", br#"{"name":"Empty Stack"}"#);
    g.write("interrupted/artwork.1.tmp", b"must remain untouched");
    g.write("interrupted/unsaved.new", b"old marker");
    g.artwork("importing", "Not a result", 256);
    g.write("importing/making.run", b"interrupted import");
    g.artwork("old-importing", "Not a result", 512);
    g.write("old-importing/import.run", b"legacy interrupted import");
    g.artwork("previous", "Previous", 1024);
    g.artwork(".01234567-89ab-4cde-8f01-23456789abcd.deleted", "Deleted", 2048);
    g.artwork("bad-name", "Invalid JSON", 4096);
    g.write("bad-name/artwork.json", br#"{"name":[],"document":{"width":4096,"height":32}}"#);

    // The newest unplaced entries deliberately have identical timestamps.
    // Stable tie order follows actual directory iteration, not a guessed
    // alphabetic order. Saved duplicates appear only once.
    let equal = UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    for path in ["new-a/artwork.json", "new-b/artwork.json"] {
        mtime(&g.0.join(path), equal);
    }
    let mut expected: Vec<u32> = fs::read_dir(&g.0)
        .unwrap()
        .filter_map(|entry| match entry.unwrap().file_name().to_str().unwrap() {
            "new-a" => Some(8),
            "new-b" => Some(16),
            _ => None,
        })
        .collect();
    expected.extend([64, 32, 128]);
    let before = tree(&g.0);
    let index = g.capture();
    assert!(index.is_current());
    assert_eq!(index.rows().iter().map(|r| r.width).collect::<Vec<_>>(), expected);
    assert_eq!(index.rows()[2].stack_title(), Some("Ink Lab"));
    assert_eq!(index.rows()[0].turns, 2);
    let hits = index.query("DUPLICATE ink", Some((32, 32)), FinderSort::GalleryOrder).unwrap();
    assert_eq!(hits, [3]);
    let selected = index.select(hits[0]).unwrap();
    let receipt = index.validate(&selected).unwrap();
    assert_eq!(receipt.bytes(), fs::read(g.0.join("stack/s1/artwork.json")).unwrap().as_slice());
    assert_eq!(index.query("duplicate", None, FinderSort::Title).unwrap(), [0, 1, 3, 4]);
    assert_eq!(index.query("other", None, FinderSort::MostRecent).unwrap(), [2]);
    assert_eq!(index.query(&"a".repeat(1025), None, FinderSort::Title), Err(FinderError::QueryTooLong));
    assert!(index.select(index.rows().len()).is_none());
    assert!(index.coverage().incomplete());
    assert!(!index.coverage().budget_limited);
    assert!(index.coverage().omitted >= 3);
    assert_eq!(tree(&g.0), before, "capture/query/validation must not repair, sweep, rewrite or reorder");
    println!("FINDER_PUBLIC_READ_ONLY_EXECUTED");
}

#[test]
fn finder_public_stale_targets_links_and_foreign_snapshot() {
    let g = Gallery::new();
    let outside = Gallery::new();
    outside.artwork("real", "Outside", 99);
    g.artwork("real", "Original", 12);
    g.artwork("stack/child", "Child", 24);
    g.write("stack/stack.json", br#"{"name":"Stack A"}"#);
    symlink(outside.0.join("real"), g.0.join("linked-directory")).unwrap();
    symlink(&outside.0, g.0.join("linked-root")).unwrap();
    fs::create_dir(g.0.join("symbolic-file")).unwrap();
    symlink(outside.0.join("real/artwork.json"), g.0.join("symbolic-file/artwork.json")).unwrap();
    fs::create_dir(g.0.join("linked-file")).unwrap();
    fs::hard_link(outside.0.join("real/artwork.json"), g.0.join("linked-file/artwork.json")).unwrap();
    let external_before = tree(&outside.0);
    let root_before = tree(&g.0);
    assert!(matches!(FinderIndex::capture(g.0.join("linked-root"), || false), Err(FinderError::RootUnavailable)));
    assert!(matches!(FinderIndex::capture(g.0.join("stack/../stack"), || false), Err(FinderError::RootUnavailable)));
    let index = g.capture();
    assert_eq!(index.rows().len(), 2);
    assert!(index.coverage().incomplete());
    assert!(index.query("Outside", None, FinderSort::Title).unwrap().is_empty());
    let original = index.select(index.query("Original", None, FinderSort::GalleryOrder).unwrap()[0]).unwrap();
    let child = index.select(index.query("Child", None, FinderSort::GalleryOrder).unwrap()[0]).unwrap();
    assert!(index.validate(&original).is_ok());
    assert!(index.validate(&child).is_ok());
    let foreign = g.capture();
    assert_eq!(foreign.validate(&original).err(), Some(FinderError::ForeignSelection));
    assert_eq!(tree(&g.0), root_before);
    assert_eq!(tree(&outside.0), external_before);

    // A same-length edit with the original exact mtime must not remain
    // selectable. The receipt uses both filesystem stamps and byte digest;
    // this fixture must not be represented as a digest-only isolation test.
    let path = g.0.join("real/artwork.json");
    let old = fs::read(&path).unwrap();
    let old_metadata = fs::metadata(&path).unwrap();
    let before = old_metadata.modified().unwrap();
    let mut changed = old.clone();
    let pos = changed.windows(8).position(|w| w == b"Original").unwrap();
    changed[pos] = b'o';
    fs::write(&path, &changed).unwrap();
    mtime(&path, before);
    assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), before);
    assert_eq!(fs::metadata(&path).unwrap().len(), old_metadata.len());
    assert_ne!(Sha256::digest(&old), Sha256::digest(&changed));
    assert_eq!(index.validate(&original).err(), Some(FinderError::StaleSelection));
    assert!(index.validate(&child).is_ok(), "an unrelated change must not invalidate targeted ancestry");

    let refreshed = g.capture();
    let fresh_orig = refreshed.select(refreshed.query("original", None, FinderSort::GalleryOrder).unwrap()[0]).unwrap();
    let fresh_child = refreshed.select(refreshed.query("child", None, FinderSort::GalleryOrder).unwrap()[0]).unwrap();
    g.write("stack/child/import.run", b"new import in progress");
    assert_eq!(refreshed.validate(&fresh_child).err(), Some(FinderError::StaleSelection));
    fs::remove_file(g.0.join("stack/child/import.run")).unwrap();

    // Directory and manifest substitutions following the lookup must refuse;
    // an unchanged child in the same snapshot still remains independent.
    fs::rename(g.0.join("stack"), g.0.join("previous")).unwrap();
    g.write("stack/stack.json", br#"{"name":"Stack A"}"#);
    g.artwork("stack/child", "Child", 24);
    assert_eq!(refreshed.validate(&fresh_child).err(), Some(FinderError::StaleSelection));
    fs::remove_file(&path).unwrap();
    symlink(outside.0.join("real/artwork.json"), &path).unwrap();
    assert_eq!(refreshed.validate(&fresh_orig).err(), Some(FinderError::StaleSelection));

    let newer = g.capture();
    let selection = newer.select(newer.query("Child", None, FinderSort::Title).unwrap()[0]).unwrap();
    let holder = Gallery::new();
    fs::rename(&g.0, holder.0.join("previous-root")).unwrap();
    fs::create_dir(&g.0).unwrap();
    g.write("stack/stack.json", br#"{"name":"Stack A"}"#);
    g.artwork("stack/child", "Child", 24);
    assert_eq!(newer.validate(&selection).err(), Some(FinderError::StaleSelection));
    assert_eq!(tree(&outside.0), external_before, "no external target changes");
    println!("FINDER_PUBLIC_STALE_AND_REFUSAL_EXECUTED");
}

fn wait(worker: &FinderWorker) -> FinderCompletion {
    let until = Instant::now() + Duration::from_secs(15);
    loop {
        if let Some(done) = worker.poll() {
            return done;
        }
        assert!(Instant::now() < until, "Finder worker did not publish completion");
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn finder_public_limits_cancel_and_latest_generation() {
    let g = Gallery::new();
    let newer = Gallery::new();
    newer.artwork("fresh", "New current", 1);
    // Moderate real on-disk gallery: it exercises actual discovery and stale
    // generation behavior without generating hundreds of megabytes of
    // directory/manifest fixtures in a constrained runner.
    for n in 0..256 {
        g.artwork(&format!("art-{n:03}"), &format!("Artwork {n:03}"), n + 2);
    }
    g.artwork("target", "Precise target", 1000);
    g.write("oversize/artwork.json", b"");
    let oversize = g.0.join("oversize/artwork.json");
    fs::OpenOptions::new().write(true).open(&oversize).unwrap().set_len((16 * 1024 * 1024 + 1) as u64).unwrap();
    let before_size = fs::metadata(&oversize).unwrap().len();
    let index = g.capture();
    assert_eq!(index.rows().len(), 257);
    assert!(index.coverage().incomplete());
    assert!(index.coverage().budget_limited);
    assert!(index.coverage().bytes_read < 16 * 1024 * 1024);
    let target = index.select(index.query("Precise target", Some((1000, 32)), FinderSort::Title).unwrap()[0]).unwrap();
    assert_eq!(index.validate(&target).unwrap().bytes(), fs::read(g.0.join("target/artwork.json")).unwrap().as_slice());
    assert_eq!(fs::metadata(&oversize).unwrap().len(), before_size);

    // Cancel during actual work, not just before it starts.
    let calls = AtomicUsize::new(0);
    assert!(matches!(
        FinderIndex::capture(g.0.clone(), || calls.fetch_add(1, Ordering::Relaxed) >= 20),
        Err(FinderError::Cancelled)
    ));
    assert!(calls.load(Ordering::Relaxed) >= 21);

    let worker = FinderWorker::new().unwrap();
    let first_id = worker.request(newer.0.clone()).unwrap();
    let first = wait(&worker);
    assert_eq!(first.generation, first_id);
    let first = first.result.unwrap();
    let held = first.select(0).unwrap();
    assert!(first.is_current());

    // Repeated expensive roots followed by a final unavailable root: only
    // the latest error may be published, not a previous successful index.
    let mut previous = first_id;
    for n in 0..128 {
        let requested = worker.request(if n % 2 == 0 { g.0.clone() } else { newer.0.clone() }).unwrap();
        assert!(requested > previous);
        previous = requested;
    }
    let last = worker.request(g.0.join("missing-root")).unwrap();
    assert!(last > previous);
    assert!(!first.is_current());
    assert_eq!(first.validate(&held).err(), Some(FinderError::StaleSelection));
    assert_eq!(first.query("", None, FinderSort::Title), Err(FinderError::StaleSelection));
    assert!(first.select(0).is_none());
    let result = wait(&worker);
    assert_eq!(result.generation, last);
    assert!(matches!(result.result, Err(FinderError::RootUnavailable)));
    assert!(worker.poll().is_none());

    // The same long-lived owner remains usable after refusal; a fresh request
    // must not revive the original Arc, and cancellation revokes this one.
    let recovery_id = worker.request(newer.0.clone()).unwrap();
    let done = wait(&worker);
    assert_eq!(done.generation, recovery_id);
    let fresh = done.result.unwrap();
    assert_eq!(fresh.rows().len(), 1);
    assert_eq!(fresh.rows()[0].title, "New current");
    let now = fresh.select(0).unwrap();
    assert!(fresh.validate(&now).is_ok());
    worker.cancel();
    assert!(!fresh.is_current());
    assert!(worker.poll().is_none());
    assert_eq!(fresh.validate(&now).err(), Some(FinderError::StaleSelection));
    assert!(!first.is_current());
    println!("FINDER_PUBLIC_LIMITS_AND_GENERATIONS_EXECUTED");
}
