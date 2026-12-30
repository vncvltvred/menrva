//! Shared native document I/O contract, independent of the desktop host.
//! The fixture's original image, names and all filesystem paths are test-owned.
//! No window, GPU, user preferences, user artwork or plugin is involved.
#![cfg(feature = "core-adapter")]

use menrva_core::{
    CanvasSession, LayerInfo, LayerType, Leaving, MobileError, TextAlignment, TextInfo, ThumbnailImage, read_upright,
};
use std::{
    collections::BTreeMap,
    error::Error,
    fs::{self, DirBuilder},
    io::ErrorKind,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};

type ContractResult<T = ()> = Result<T, Box<dyn Error>>;
const WIDTH: u32 = 3;
const HEIGHT: u32 = 2;

// Full nonzero bounds with a transparent pixel, partial alpha and unique
// pixels across both axes. Import's API takes straight RGBA, despite the
// reusable ThumbnailImage record also being used for premultiplied images.
const STRAIGHT: [u8; 24] =
    [255, 128, 0, 128, 17, 34, 51, 0, 40, 80, 160, 255, 200, 100, 50, 64, 5, 250, 10, 255, 13, 99, 255, 192];
// Independently hand-derived byte oracle: (component * alpha + 127) / 255.
// Full painted extent means no padding/crop inference is needed.
const PREMULTIPLIED: [u8; 24] =
    [128, 64, 0, 128, 0, 0, 0, 0, 40, 80, 160, 255, 50, 25, 13, 64, 5, 250, 10, 255, 10, 75, 192, 192];
const INITIAL_NAME: &str = "GPUI contract picture";
const INITIAL_AUTHOR: &str = "Synthetic fixture";
const INITIAL_LAYER: &str = "Asymmetric pixels";
const BACKGROUND: [f32; 3] = [0.25, 0.5, 0.75];

/// Own only a newly created private, uniquely named synthetic fixture root.
/// Never adopt, overwrite or remove a pre-existing directory.
struct Scratch(PathBuf);
impl Scratch {
    fn new() -> ContractResult<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let time = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
        for _ in 0..32 {
            let serial = NEXT.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir()
                .join(format!("menrva-gpui-document-contract-{}-{time}-{serial}", std::process::id()));
            let mut builder = DirBuilder::new();
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt;
                builder.mode(0o700);
            }
            match builder.create(&path) {
                Ok(()) => return Ok(Self(path)),
                Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e.into()),
            }
        }
        Err("could not create an exclusive test fixture directory".into())
    }
    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        if let Err(error) = fs::remove_dir_all(&self.0) {
            eprintln!("fixture cleanup failed for {}: {error}", self.0.display());
        }
    }
}

fn path_text(path: &Path) -> ContractResult<String> {
    path.to_str().map(str::to_owned).ok_or_else(|| "test fixture path is not UTF-8".into())
}

fn current(session: &CanvasSession) -> ContractResult<LayerInfo> {
    let layers = session.layers();
    assert_eq!(layers.len(), 1, "expected fixture's sole layer");
    let layer = layers.into_iter().find(|l| l.current).ok_or("fixture has no current layer")?;
    assert_ne!(layer.id, 0);
    assert_eq!(layer.kind, LayerType::Paint);
    Ok(layer)
}

fn fixture() -> ContractResult<(Arc<CanvasSession>, u64)> {
    let session = CanvasSession::from_image(
        ThumbnailImage { width: WIDTH, height: HEIGHT, rgba: STRAIGHT.to_vec() },
        INITIAL_NAME.into(),
    );
    session.set_shown(false);
    assert_eq!(session.edits_saved(), None);
    let id = current(&session)?.id;
    assert!(session.rename_layer(id, INITIAL_LAYER.into()));
    session.set_author(INITIAL_AUTHOR.into());
    let [r, g, b] = BACKGROUND;
    assert!(session.set_background_color(r, g, b, true));
    assert!(session.set_background_visible(false));
    Ok((session, id))
}

#[derive(Debug, PartialEq)]
struct Metadata {
    name: String,
    author: String,
    size: (u32, u32),
    dpi: u32,
    background: [u32; 3],
    background_visible: bool,
    layers: Vec<LayerInfo>,
}
fn metadata(session: &CanvasSession) -> Metadata {
    let info = session.info();
    let background = session.background();
    Metadata {
        name: session.name(),
        author: session.artwork_info().author,
        size: (info.width, info.height),
        dpi: info.dpi.to_bits(),
        background: [background.r, background.g, background.b].map(f32::to_bits),
        background_visible: background.visible,
        layers: session.layers(),
    }
}
fn assert_initial_metadata(session: &CanvasSession, id: u64) -> ContractResult {
    let info = metadata(session);
    assert_eq!(info.name, INITIAL_NAME);
    assert_eq!(info.author, INITIAL_AUTHOR);
    assert_eq!(info.size, (WIDTH, HEIGHT));
    assert_eq!(info.background, BACKGROUND.map(f32::to_bits));
    assert!(!info.background_visible);
    let layer = current(session)?;
    assert_eq!(layer.id, id);
    assert_eq!(layer.name, INITIAL_LAYER);
    assert_eq!(layer.opacity.to_bits(), 1.0_f32.to_bits());
    assert!(layer.visible);
    Ok(())
}

fn layer_path(dir: &Path, id: u64) -> PathBuf {
    // Existing native artwork format, not a new consumer format or path.
    dir.join("layers").join(format!("{id}.png"))
}
fn assert_layer_bytes(dir: &Path, id: u64) -> ContractResult {
    let bytes = fs::read(layer_path(dir, id))?;
    assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
    // Public desktop image reader, using the actual image decoder rather
    // than the layered-save encoder/own readback hash. No dependency on
    // an external PNG command or a GPU.
    let rgba = read_upright(&bytes)?.to_rgba8();
    assert_eq!((rgba.width(), rgba.height()), (WIDTH, HEIGHT));
    assert_eq!(rgba.into_raw(), PREMULTIPLIED);
    Ok(())
}
fn assert_reopened_thumbnail(session: &CanvasSession, id: u64) -> ContractResult {
    // The core uses the real saved premultiplied layer thumbnail while
    // unshown. The painted bounds of this fixture span all W×H pixels.
    let actual = session.layer_thumbnail(id, 16).ok_or("saved layer thumbnail missing")?;
    assert_eq!((actual.width, actual.height), (WIDTH, HEIGHT));
    assert_eq!(actual.rgba, PREMULTIPLIED);
    Ok(())
}

/// Exact file contents of the tiny published fixture, including the header,
/// pixel members, thumbnails and any auxiliary members the core wrote.
/// Never follow links. Cap the fixture's inspected bytes and file count.
fn published(dir: &Path) -> ContractResult<BTreeMap<PathBuf, Vec<u8>>> {
    fn walk(
        root: &Path,
        dir: &Path,
        out: &mut BTreeMap<PathBuf, Vec<u8>>,
        total: &mut u64,
        depth: usize,
    ) -> ContractResult {
        if depth > 8 {
            return Err("unexpected fixture directory depth".into());
        }
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let file_type = entry.file_type()?;
            let path = entry.path();
            if file_type.is_dir() {
                walk(root, &path, out, total, depth + 1)?;
            } else if file_type.is_file() {
                let len = entry.metadata()?.len();
                *total = total.checked_add(len).ok_or("fixture bytes overflow")?;
                if *total > 4 * 1024 * 1024 || out.len() >= 128 {
                    return Err("unexpected fixture size; refusing to read more".into());
                }
                let bytes = fs::read(&path)?;
                assert_eq!(u64::try_from(bytes.len())?, len);
                out.insert(path.strip_prefix(root)?.to_path_buf(), bytes);
            } else {
                return Err("unexpected non-regular fixture member".into());
            }
        }
        Ok(())
    }
    let mut out = BTreeMap::new();
    walk(dir, dir, &mut out, &mut 0, 0)?;
    assert!(out.contains_key(Path::new("artwork.json")));
    Ok(out)
}

#[test]
fn exact_public_native_document_types_and_save_reopen_round_trip() -> ContractResult {
    let _: fn(ThumbnailImage, String) -> Arc<CanvasSession> = CanvasSession::from_image;
    let _: fn(String) -> Result<Arc<CanvasSession>, MobileError> = CanvasSession::open;
    let _: fn(String) -> Result<Arc<CanvasSession>, MobileError> = CanvasSession::open_to_read;
    let _: fn(&CanvasSession, String) -> Result<(), MobileError> = CanvasSession::save;
    let _: fn(&CanvasSession, String) -> Result<bool, MobileError> = CanvasSession::save_if_idle;
    let _: fn(&CanvasSession) -> u64 = CanvasSession::edits;
    let _: fn(&CanvasSession) -> Option<u64> = CanvasSession::edits_saved;
    let _: fn(Arc<CanvasSession>, String) -> Leaving = CanvasSession::save_to_leave;
    let _: fn(&CanvasSession, Option<u64>, TextInfo) -> Option<u64> = CanvasSession::text_begin;
    let _: fn(&CanvasSession, bool) = CanvasSession::text_end;
    let _: fn(&CanvasSession) -> Option<u64> = CanvasSession::editing_text;

    let root = Scratch::new()?;
    let dir = root.path("artwork");
    let (session, id) = fixture()?;
    assert_initial_metadata(&session, id)?;
    let before = metadata(&session);
    session.save(path_text(&dir)?)?;
    assert_eq!(session.edits_saved(), Some(session.edits()));
    assert_layer_bytes(&dir, id)?;
    let first = published(&dir)?;
    drop(session);

    let opened = CanvasSession::open(path_text(&dir)?)?;
    assert_initial_metadata(&opened, id)?;
    assert_eq!(metadata(&opened), before);
    // Open is a baseline, not an explicit save receipt.
    assert_eq!(opened.edits_saved(), None);
    assert_reopened_thumbnail(&opened, id)?;
    assert_eq!(published(&dir)?, first);
    // Save As from an unshown reopened core must copy actual layer bytes,
    // not only metadata or cached thumbnail, into the new native folder.
    let copy = root.path("copy");
    opened.save(path_text(&copy)?)?;
    assert_eq!(opened.edits_saved(), Some(opened.edits()));
    assert_eq!(fs::read(layer_path(&copy, id))?, fs::read(layer_path(&dir, id))?);
    assert_layer_bytes(&copy, id)?;
    drop(opened);
    let copied = CanvasSession::open(path_text(&copy)?)?;
    assert_initial_metadata(&copied, id)?;
    assert_eq!(metadata(&copied), before);
    assert_eq!(published(&dir)?, first);
    Ok(())
}

#[test]
fn reopened_baseline_noops_and_dirty_metadata_only_acknowledged_after_save() -> ContractResult {
    let root = Scratch::new()?;
    let dir = root.path("artwork");
    let (session, id) = fixture()?;
    session.save(path_text(&dir)?)?;
    let previous = published(&dir)?;
    let pixel_bytes = fs::read(layer_path(&dir, id))?;
    drop(session);

    let opened = CanvasSession::open(path_text(&dir)?)?;
    opened.set_shown(false);
    let baseline = opened.edits();
    assert_eq!(opened.edits_saved(), None);
    let before = metadata(&opened);
    assert!(opened.set_name(INITIAL_NAME.into()));
    opened.set_author(INITIAL_AUTHOR.into());
    assert!(!opened.set_name("  ".into()));
    assert!(!opened.rename_layer(u64::MAX, "not a real row".into()));
    assert!(!opened.set_layer_opacity(id, f32::NAN, true));
    assert!(!opened.set_background_color(0.5, f32::INFINITY, 0.5, true));
    assert_eq!(opened.edits(), baseline);
    assert_eq!(metadata(&opened), before);
    assert_eq!(published(&dir)?, previous);

    assert!(opened.set_name("  Saved title two  ".into()));
    opened.set_author("  Synthetic author two  ".into());
    assert!(opened.rename_layer(id, "Renamed synthetic layer".into()));
    let dirty = opened.edits();
    assert_ne!(dirty, baseline);
    assert_eq!(opened.edits_saved(), None);
    assert_eq!(published(&dir)?, previous);
    assert!(opened.save_if_idle(path_text(&dir)?)?);
    assert_eq!(opened.edits_saved(), Some(dirty));
    assert_eq!(opened.edits(), dirty);
    assert_eq!(fs::read(layer_path(&dir, id))?, pixel_bytes);
    assert_layer_bytes(&dir, id)?;
    let expected = metadata(&opened);
    drop(opened);
    let again = CanvasSession::open(path_text(&dir)?)?;
    assert_eq!(again.name(), "Saved title two");
    assert_eq!(again.artwork_info().author, "Synthetic author two");
    assert_eq!(current(&again)?.name, "Renamed synthetic layer");
    assert_eq!(metadata(&again), expected);
    assert_reopened_thumbnail(&again, id)?;
    Ok(())
}

fn unfinished_text_fixture() -> TextInfo {
    TextInfo {
        text: "Discarded synthetic edit".into(),
        font: "Sans Serif".into(),
        style: "Regular".into(),
        size: 1.0,
        kerning: 0.0,
        tracking: 0.0,
        leading: 0.0,
        baseline: 0.0,
        opacity: 1.0,
        align: TextAlignment::Left,
        underline: false,
        outline: false,
        vertical: false,
        all_caps: false,
        r: 0.1,
        g: 0.2,
        b: 0.3,
        x: 0.0,
        y: 0.0,
        width: 0.0,
        runs: Vec::new(),
    }
}

#[test]
fn busy_idle_save_refuses_and_cancel_restores_layers_without_losing_prior_dirty_edit() -> ContractResult {
    let root = Scratch::new()?;
    let dir = root.path("artwork");
    let (session, id) = fixture()?;
    session.save(path_text(&dir)?)?;
    let saved = session.edits();
    assert_eq!(session.edits_saved(), Some(saved));
    let initial_disk = published(&dir)?;
    let original_layer_bytes = fs::read(layer_path(&dir, id))?;
    assert!(session.set_name("Keep this unsaved title".into()));
    let kept_metadata = metadata(&session);
    let text_id = session.text_begin(None, unfinished_text_fixture()).ok_or("text edit not admitted")?;
    assert_ne!(text_id, id);
    assert_eq!(session.editing_text(), Some(text_id));
    assert_eq!(session.layers().len(), 2);
    // The real core's idle snapshot wait is bounded. Do not race a separate
    // thread to end the text; that would invalidate the refusal witness.
    assert!(!session.save_if_idle(path_text(&dir)?)?);
    assert_eq!(session.editing_text(), Some(text_id));
    assert_eq!(session.edits_saved(), Some(saved));
    assert_eq!(published(&dir)?, initial_disk);

    session.text_end(false);
    assert_eq!(session.editing_text(), None);
    assert_eq!(metadata(&session), kept_metadata);
    // Even a cancelled text edit may advance the document revision. Do not
    // equate an unchanged layer list to a new durability acknowledgment.
    assert_ne!(session.edits(), saved);
    assert_eq!(session.edits_saved(), Some(saved));
    assert_eq!(published(&dir)?, initial_disk);
    assert!(session.save_if_idle(path_text(&dir)?)?);
    assert_eq!(session.edits_saved(), Some(session.edits()));
    assert_eq!(fs::read(layer_path(&dir, id))?, original_layer_bytes);
    assert_layer_bytes(&dir, id)?;
    drop(session);
    let reopened = CanvasSession::open(path_text(&dir)?)?;
    assert_eq!(metadata(&reopened), kept_metadata);
    assert_eq!(reopened.name(), "Keep this unsaved title");
    assert_eq!(current(&reopened)?.id, id);
    assert_reopened_thumbnail(&reopened, id)?;
    Ok(())
}

#[test]
fn read_only_open_refuses_publication_and_keeps_all_durable_members() -> ContractResult {
    let root = Scratch::new()?;
    let dir = root.path("artwork");
    let (session, id) = fixture()?;
    session.save(path_text(&dir)?)?;
    let prior = published(&dir)?;
    drop(session);

    let view = CanvasSession::open_to_read(path_text(&dir)?)?;
    assert_initial_metadata(&view, id)?;
    assert_reopened_thumbnail(&view, id)?;
    let baseline = view.edits();
    assert_eq!(view.edits_saved(), None);
    // A caller could edit metadata in memory even on a read-only core.
    // Persistence, not UI hiding, must enforce the no-publication guard.
    assert!(view.set_name("Attempted read-only write".into()));
    assert_ne!(view.edits(), baseline);
    assert!(view.save(path_text(&dir)?).is_err());
    let forbidden = root.path("read-only-copy");
    assert!(view.save(path_text(&forbidden)?).is_err());
    assert!(!forbidden.join("artwork.json").exists());
    assert_eq!(view.edits_saved(), None);
    assert_eq!(published(&dir)?, prior);
    drop(view);
    let editable = CanvasSession::open(path_text(&dir)?)?;
    assert_initial_metadata(&editable, id)?;
    assert_layer_bytes(&dir, id)?;
    Ok(())
}

#[test]
fn invalid_open_and_real_path_refusal_preserve_old_generation_then_successful_leave() -> ContractResult {
    let root = Scratch::new()?;
    let dir = root.path("artwork");
    let (session, id) = fixture()?;
    session.save(path_text(&dir)?)?;
    let saved = session.edits();
    let prior = published(&dir)?;
    let pixels = fs::read(layer_path(&dir, id))?;
    assert!(session.set_name("Still the active dirty artwork".into()));
    let dirty = session.edits();
    let active = metadata(&session);
    assert_ne!(dirty, saved);

    let corrupt = root.path("corrupt");
    fs::create_dir(&corrupt)?;
    let corrupt_doc = corrupt.join("artwork.json");
    let invalid = b"{ \"format\": \"broken\" this is not valid JSON";
    fs::write(&corrupt_doc, invalid)?;
    assert!(CanvasSession::open(path_text(&corrupt)?).is_err());
    assert!(CanvasSession::open(path_text(&root.path("absent"))?).is_err());
    assert_eq!(fs::read(corrupt_doc)?, invalid);
    assert_eq!(metadata(&session), active);
    assert_eq!(session.edits(), dirty);
    assert_eq!(published(&dir)?, prior);

    // Real deterministic OS failure: a file cannot be traversed as a
    // destination directory, irrespective of user permissions/root access.
    let blocker = root.path("occupied");
    let sentinel = b"fixture-owned regular file; must not be removed";
    fs::write(&blocker, sentinel)?;
    let blocked = blocker.join("cannot-save-here");
    assert!(session.save(path_text(&blocked)?).is_err());
    assert_eq!(session.edits_saved(), Some(saved));
    assert_eq!(fs::read(&blocker)?, sentinel);
    assert_eq!(published(&dir)?, prior);
    let outcome = Arc::clone(&session).save_to_leave(path_text(&blocked)?);
    // Refusal resumes the core's autosave policy; this isolated session is
    // hidden and we stop the restarted worker before inspecting/removing it.
    session.stop_autosave();
    assert!(matches!(outcome, Leaving::Stays { .. }), "{outcome:?}");
    assert_eq!(session.edits_saved(), Some(saved));
    assert_eq!(session.edits(), dirty);
    assert_eq!(metadata(&session), active);
    assert_eq!(fs::read(&blocker)?, sentinel);
    assert_eq!(published(&dir)?, prior);

    // A later explicit save to the valid original target, not the refused
    // one, must qualify leave and preserve the exact pixel member.
    assert_eq!(Arc::clone(&session).save_to_leave(path_text(&dir)?), Leaving::Left);
    assert_eq!(session.edits_saved(), Some(session.edits()));
    assert_eq!(fs::read(layer_path(&dir, id))?, pixels);
    assert_layer_bytes(&dir, id)?;
    drop(session);
    let reopened = CanvasSession::open(path_text(&dir)?)?;
    assert_eq!(metadata(&reopened), active);
    assert_eq!(reopened.name(), "Still the active dirty artwork");
    assert_reopened_thumbnail(&reopened, id)?;
    Ok(())
}
