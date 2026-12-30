//! Saving and opening artworks. An artwork is a folder:
//!
//! - `artwork.json`: the format, the title and the document (layers and their settings).
//! - `layers/<id>.png`: each layer's pixels, premultiplied RGBA8 stored losslessly in a PNG (an
//!   internal store, not for other apps).
//! - `layers/<id>.store`: what a brush keeps with the layer between strokes, if it keeps anything
//!   (see `layer_store.rs`).
//! - `layers/<id>.thumb.png`: the layer at up to [`LAYER_THUMBNAIL_SIDE`] pixels, premultiplied,
//!   for the Layers panel as the artwork opens (written with the layer; none is no harm).
//! - `thumbnail.png`: the picture at up to [`THUMBNAIL_SIDE`] pixels, for the gallery.
//! - `history/`: the undo history, kept on this device only (see `history_file.rs`).
//!
//! Files are written beside their final name and renamed into place, so an interrupted save
//! leaves the previous version whole.

use std::fs;
use std::io::{BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use menrva_engine::document::{BlendMode, Document, LayerId, LayerKind};
use menrva_engine::formats::{self, PsdKind, PsdLayer};

use crate::{CanvasSession, MobileError};

#[cfg(target_os = "linux")]
pub(crate) mod finder_prepare;
pub(crate) mod history_file;
pub(crate) mod native_backup;
pub mod openraster;
use history_file::{Captured, HistoryAhead, HistoryFiles};

/// The gallery thumbnail's longest side, pixels.
pub const THUMBNAIL_SIDE: u32 = 512;
/// A layer's thumbnail's longest side as kept with the artwork, pixels: the Layers panel shows it
/// (scaled down to what it asks for) until the canvas is made.
pub(crate) const LAYER_THUMBNAIL_SIDE: u32 = 256;
/// [`CanvasSession::edits_saved`] before any save.
pub(crate) const NOT_SAVED: u64 = u64::MAX;
/// How many saves leaving an artwork makes at most while it is painted on as it saves.
const LEAVE_SAVES: usize = 3;

/// What leaving an artwork came to (see [`CanvasSession::save_to_leave`]).
#[derive(uniffi::Enum, Clone, Debug, PartialEq, Eq)]
pub enum Leaving {
    /// Saved whole: the canvas may go.
    Left,
    /// It couldn't be saved: it stays open, with what to ask (a title and what it says): stay (the
    /// default), or leave without saving, which loses what wasn't saved.
    Stays { title: String, message: String },
    /// Its GPU device was lost, and what it held with it: nothing more can be saved, so it is left
    /// as its folder has it (as last saved, never written over), and the canvas may go. What it
    /// says tells that plainly, once, as it is left.
    Lost { message: String },
}
/// How long after a change an open artwork kept saved looks for what to save (it waits for a
/// change first: nothing changing, it never looks).
const AUTOSAVE_EVERY: std::time::Duration = std::time::Duration::from_millis(if cfg!(test) { 50 } else { 3000 });
/// How soon it looks again when something under way kept it from saving: fast painting leaves
/// only short gaps between strokes, and what isn't saved is gone if the GPU's device goes.
const AUTOSAVE_AGAIN: std::time::Duration = std::time::Duration::from_millis(if cfg!(test) { 5 } else { 250 });
/// After a save, the autosave waits this many times as long as it was in the painting's way (the
/// canvas held, the changed layers read back from the GPU) before it looks again, or its usual time
/// if that is longer, so a slow GPU gives the saves a fifth of its time at most. Never longer than
/// [`AUTOSAVE_PAUSE_MOST`], and not for the time its files took: a slow disk would push the next
/// save far off with nobody the better for it.
const AUTOSAVE_SPACING: u32 = 4;
const AUTOSAVE_PAUSE_MOST: std::time::Duration = std::time::Duration::from_secs(5);
/// The longest it waits after a save that failed (the storage full: reading and encoding as much as
/// one that works, for nothing), spaced by all the time it took; and between looks that find a tool
/// left open.
const AUTOSAVE_LONGEST: std::time::Duration = std::time::Duration::from_secs(30);
/// Retry a real failed publication even if nobody draws again. Tests exercise the same
/// timeout route without a thirty-second wait; the production backoff is unchanged.
const AUTOSAVE_FAILED_RETRY: std::time::Duration =
    if cfg!(test) { std::time::Duration::from_millis(500) } else { AUTOSAVE_LONGEST };

/// Changes the autosave has found no moment to save for this long (strokes drawn one after another
/// on a GPU that trails them, its work never done between two): its next save has the next touch
/// wait for it (see [`crate::touch::mail::Moment`]). As a save must come while one draws on, the
/// system ending the app losing all since the last.
const AUTOSAVE_OVERDUE: std::time::Duration = std::time::Duration::from_secs(if cfg!(test) { 1 } else { 20 });

/// How long the autosave waits, looking `every` so long, after a save that was in the painting's way
/// for `slowed` (see [`AUTOSAVE_SPACING`]).
fn autosave_pause(every: std::time::Duration, slowed: std::time::Duration) -> std::time::Duration {
    slowed.saturating_mul(AUTOSAVE_SPACING).min(AUTOSAVE_PAUSE_MOST).max(every)
}

/// How long it waits after a save that failed, having taken `took`.
fn autosave_wait(every: std::time::Duration, took: std::time::Duration) -> std::time::Duration {
    took.saturating_mul(AUTOSAVE_SPACING).min(AUTOSAVE_LONGEST).max(every)
}
/// A package's preview's longest side, pixels.
const PACKAGE_PREVIEW_SIDE: u32 = 1024;
const FORMAT: &str = "procraft-artwork";
const VERSION: u32 = 1;

/// Whether the artwork in `dir` plays: a model, which turns, or Animation Assist or Page Assist on, from its file alone.
#[uniffi::export]
pub fn artwork_plays(dir: String) -> bool {
    #[derive(serde::Deserialize)]
    struct Settings {
        document: Document,
        model: Option<crate::scene3d::SavedModel>,
    }
    let file = fs::File::open(Path::new(&dir).join("artwork.json"));
    let settings = file.ok().and_then(|f| serde_json::from_reader::<_, Settings>(BufReader::new(f)).ok());
    settings.is_some_and(|f| f.document.animation.is_some() || f.model.is_some())
}

/// The longest side Preview's picture of an artwork is ever made at, pixels: past a screen's, it
/// would show nothing more.
pub const PREVIEW_SIDE_MOST: u32 = 4096;

/// The longest side to make Preview's picture of an artwork shown `width` × `height` (as the
/// gallery shows it, turned) at, for a `box_width` × `box_height` screen (pixels): as large as it
/// shows fitted there, so each of the screen's pixels has one of its own; never larger than the
/// artwork, nor than [`PREVIEW_SIDE_MOST`].
#[uniffi::export]
pub fn preview_side(width: u32, height: u32, box_width: u32, box_height: u32) -> u32 {
    let (w, h) = (f64::from(width.max(1)), f64::from(height.max(1)));
    let fit = (f64::from(box_width.max(1)) / w).min(f64::from(box_height.max(1)) / h);
    let side = (w.max(h) * fit).ceil().min(f64::from(u32::MAX)) as u32;
    side.clamp(1, width.max(height).clamp(1, PREVIEW_SIDE_MOST))
}

/// The artwork in `dir` as Preview shows it: the whole picture fitted to `max_side` pixels (see
/// [`preview_side`]), as its gallery thumbnail is made (its private layers left out, turned and in
/// its colours as the gallery shows it, its profile carried), as a PNG; none if it can't be opened
/// or drawn, or is wanted no more: another is asked for meanwhile, or an artwork opens to be painted
/// on. Slow: the artwork is opened and drawn whole (on the GPU), then let go at once, one at a time
/// (see `canvas_turns.rs`).
#[uniffi::export]
pub fn artwork_preview_png(dir: String, max_side: u32) -> Option<Vec<u8>> {
    let session = CanvasSession::open_to_read(dir).ok()?;
    let made = session.preview_png(max_side);
    session.release_canvas();
    made
}

impl CanvasSession {
    /// [`CanvasSession::prepare_offscreen`], for `what`.
    pub(crate) fn prepare_offscreen_for(&self, what: crate::canvas_turns::For) -> bool {
        if self.shared.lock().canvas.is_some() {
            return true;
        }
        let ready = self.offscreen_turn(what).is_some_and(|turn| self.prepare_in(turn));
        if !ready && self.shared.exports.called_off() {
            self.shared.exports.passed_over();
        }
        ready
    }

    /// The turn of a canvas of this session that isn't shown, made for `what` (see
    /// [`crate::canvas_turns::Turns::take`]); none if it is wanted no more, or not now.
    pub(crate) fn offscreen_turn(&self, what: crate::canvas_turns::For) -> Option<crate::canvas_turns::Turn> {
        let exports = &self.shared.exports;
        let began = std::time::Instant::now();
        let turn = crate::canvas_turns::turns().take(what, exports.off(), &|| exports.called_off());
        let waited = began.elapsed().as_millis();
        if turn.is_none() {
            log::info!("an artwork's canvas for {what:?} not made, {waited} ms after it was asked for: wanted no more");
        } else if waited > 0 {
            log::info!("an artwork's canvas for {what:?} waited {waited} ms for its turn");
        }
        turn
    }

    /// [`CanvasSession::prepare_offscreen`], its `turn` taken.
    pub(crate) fn prepare_in(&self, turn: crate::canvas_turns::Turn) -> bool {
        let stop = || self.shared.exports.called_off();
        let started = std::time::Instant::now();
        // (a lost one can't draw: made again, else one of its own)
        if crate::device::kept().as_ref().is_some_and(menrva_gpu::Gpu::is_lost) {
            crate::device::warm_gpu();
        }
        let app = crate::device::kept().clone().filter(|g| !g.is_lost());
        let mut st = self.shared.lock();
        if st.gpu.is_none() {
            match app.map_or_else(menrva_gpu::Gpu::headless, Ok) {
                Ok(gpu) => st.gpu = Some(gpu),
                Err(e) => {
                    log::error!("exporting offscreen: {e}");
                    return false;
                }
            }
        }
        // what the one before held given back by the GPU first
        if let Some(gpu) = &st.gpu {
            let _ = gpu.wait();
        }
        let gpu_ms = started.elapsed().as_millis();
        st.picture_only = true;
        st.turn = Some(turn);
        st.ensure_canvas_unless(&stop);
        // how long each part took, and why there is no canvas if there isn't (an export's first stages)
        let (w, h, layers) = (st.doc.width(), st.doc.height(), st.doc.layers().len());
        let ms = started.elapsed().as_millis();
        if st.canvas.is_some() {
            log::info!(
                "an artwork made ready to export offscreen in {ms} ms ({w}×{h}, {layers} layers; the GPU {gpu_ms} ms, its layers {} ms)",
                ms.saturating_sub(gpu_ms)
            );
        } else {
            let why = st.error.clone().unwrap_or_else(|| {
                let why = if st.closed {
                    "it was closed"
                } else if stop() {
                    "wanted no more" // i18n: literal
                } else {
                    "its canvas wasn't made"
                };
                why.to_owned()
            });
            log::warn!(
                "an artwork ({w}×{h}, {layers} layers) couldn't be made ready to export offscreen in {ms} ms: {why}"
            );
            st.turn = None;
        }
        let made = st.canvas.is_some();
        drop(st);
        if made {
            self.shared.lay_opened(&stop);
        }
        made
    }

    /// The picture [`artwork_preview_png`] makes, of this artwork opened for it.
    pub(crate) fn preview_png(&self, max_side: u32) -> Option<Vec<u8>> {
        // on the app's own device (made now if the app has none yet), not one of its own
        crate::device::warm_gpu();
        if !self.prepare_offscreen_for(self.shared.exports.preview()) {
            return None;
        }
        let (pending, icc, proof, turns) = {
            let mut guard = self.shared.lock();
            let st = &mut *guard;
            let private = st.doc.private_layers();
            let (Some(canvas), Some(gpu)) = (st.canvas.as_mut(), st.gpu.as_ref()) else { return None };
            // (a part at a time, left off once another is asked for)
            canvas.render(gpu, &mut st.doc, None);
            while canvas.busy() {
                if self.shared.exports.called_off() {
                    return None;
                }
                canvas.render(gpu, &mut st.doc, None);
            }
            let pending = canvas.start_composite_thumbnail_without(gpu, &mut st.doc, max_side.max(1), &private);
            (pending, st.doc.picture_icc(), proof_table(&st.doc), st.turns)
        };
        let t = pending.pixels().ok()?;
        let (w, h, mut rgba) = turned(t.width, t.height, straight_alpha(&t.rgba), turns);
        if let Some(table) = proof {
            table.apply_rgba(&mut rgba, false);
        }
        png_bytes(w, h, &rgba, &icc).ok()
    }
}

/// Exact optional companion receipt written only by the first-save
/// writer. Normal committed-artwork opening ignores this recovery field.
#[derive(serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct FirstSaveReferenceMember {
    /// The actual numeric temporary owned by that save, if it needed one.
    ordinal: Option<u64>,
    size: u64,
    sha256: [u8; 32],
}

type FirstSaveReferences = [Option<FirstSaveReferenceMember>; crate::reference_window::MOST_REFERENCE_WINDOWS];

#[derive(serde::Serialize, serde::Deserialize)]
struct ArtworkFile {
    format: String,
    version: u32,
    name: String,
    /// Local provenance only: the raw generated untitled name, not an inference from its words.
    #[serde(
        default,
        deserialize_with = "crate::artwork_title::deserialize_receipt",
        skip_serializing_if = "Option::is_none"
    )]
    generated_untitled_name: Option<String>,
    document: Document,
    /// The layers with paint kept off the canvas, and the hash its file is named by (see
    /// [`outside_path`]): none unless the setting kept some, so the file is as it was without it.
    /// Earlier versions open it as ever, without that paint.
    #[serde(default, deserialize_with = "menrva_engine::document::or_default", skip_serializing_if = "Vec::is_empty")]
    outside: Vec<(LayerId, u64)>,
    /// Read as kept, or its default if it can't be (as are the document's own settings).
    #[serde(default, deserialize_with = "menrva_engine::document::or_default")]
    info: ArtworkInfo,
    /// How the gallery shows it: turned this many quarter turns clockwise (1 to 3), as its canvas
    /// was left; none, upright. Its thumbnail is kept turned so.
    #[serde(
        default,
        deserialize_with = "menrva_engine::document::or_default",
        skip_serializing_if = "Option::is_none"
    )]
    turns: Option<u8>,
    /// The view it was left with, as versions before `turns` kept it instead: read only for the
    /// quarter turn it gives a file without `turns`, never written.
    #[serde(default, deserialize_with = "menrva_engine::document::or_default", skip_serializing)]
    view: Option<LeftView>,
    /// The plugins' layers whose pixels are as a transform turned them, their items not laid again yet
    /// (see `laid_beside.rs`): laid once it is opened. Earlier versions open it as ever, those layers a
    /// little soft.
    #[serde(default, deserialize_with = "menrva_engine::document::or_default", skip_serializing_if = "Vec::is_empty")]
    rough: Vec<LayerId>,
    /// The model painted on, if it is one (its current texture set is `document`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    model: Option<crate::scene3d::SavedModel>,
    /// The Reference window as it was left, if it was ever used (its picture beside the layers).
    #[serde(
        default,
        deserialize_with = "menrva_engine::document::or_default",
        skip_serializing_if = "Option::is_none"
    )]
    reference: Option<menrva_engine::reference_window::ReferenceWindow>,
    /// The Reference windows opened besides its own, as they were left (each picture beside the
    /// layers, `reference-2.png` and on).
    #[serde(default, deserialize_with = "menrva_engine::document::or_default", skip_serializing_if = "Vec::is_empty")]
    references: Vec<menrva_engine::reference_window::ReferenceWindow>,
    /// First-save-only recovery authority for the optional Reference
    /// files; normal committed documents do not interpret this field.
    #[serde(skip_deserializing, skip_serializing_if = "Option::is_none")]
    first_save_references: Option<FirstSaveReferences>,
    /// The kind of artwork it is, if a plugin makes it (`<id>.<key>`): the plugin's data is beside
    /// it in `plugin-data.bin`, and the layers are what it drew.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    plugin: Option<String>,
    /// The layer a plugin's artwork's picture is in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    plugin_layer: Option<u64>,
    /// The values of plugins' controls kept with the artwork (`artwork` in their manifests), by
    /// their keys (`<id>.<key>`), a switch 1 or 0.
    #[serde(
        default,
        deserialize_with = "menrva_engine::document::or_default",
        skip_serializing_if = "std::collections::BTreeMap::is_empty"
    )]
    plugin_values: std::collections::BTreeMap<String, f32>,
    /// How many saves have changed what it holds (its layers and their settings, its name),
    /// counted on from what it opened with: a save that changed nothing of it (the time spent on
    /// it, the turn it was left at) counts none. Plugins' folders tell by it whether it changed
    /// since it was last written there or brought in from there (interface 22).
    #[serde(default, deserialize_with = "menrva_engine::document::or_default")]
    pub(crate) changes: u64,
    /// The save its undo history was written with, in its folder beside it (see `history_file.rs`).
    #[serde(
        default,
        deserialize_with = "menrva_engine::document::or_default",
        skip_serializing_if = "Option::is_none"
    )]
    undo_history: Option<String>,
    /// The same, as versions up to 0.0.9 wrote both ([`history_file::OLD_FILE`]): read, never written.
    #[serde(default, deserialize_with = "menrva_engine::document::or_default", skip_serializing)]
    history: Option<String>,
}

/// The save the undo history of the artwork in `dir` was written with, as its file says.
/// Actual absence of a kept version (or its supported document explicitly
/// not naming a history) is distinct from an unavailable document.
fn history_named_in_checked(dir: &Path) -> std::io::Result<Option<String>> {
    #[derive(serde::Deserialize)]
    struct Named {
        format: String,
        version: u32,
        #[serde(rename = "document")]
        _document: serde::de::IgnoredAny,
        undo_history: Option<String>,
    }
    let meta = match fs::symlink_metadata(dir) {
        Ok(meta) if meta.file_type().is_dir() => meta,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
        Ok(_) => return Err(std::io::Error::other("unavailable kept artwork directory")), // i18n: literal — internal history diagnostic
    };
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt as _;
        if meta.file_attributes() & 0x400 != 0 {
            return Err(std::io::Error::other("unavailable kept artwork directory")); // i18n: literal — internal history diagnostic
        }
    }
    let _ = meta;
    // A missing document inside a present kept version is not proof it
    // has no dependencies. Only the missing version itself was accepted.
    let path = dir.join("artwork.json");
    #[cfg(test)]
    recovery_read_hook::reading(&path)?;
    #[cfg(unix)]
    let file = {
        use rustix::fs::{Mode, OFlags, open};
        fs::File::from(open(
            &path,
            OFlags::RDONLY | OFlags::NONBLOCK | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        )?)
    };
    #[cfg(windows)]
    let file = {
        use std::os::windows::fs::{MetadataExt as _, OpenOptionsExt as _};
        let file = fs::File::options().read(true).custom_flags(0x0020_0000).open(&path)?;
        if file.metadata()?.file_attributes() & 0x400 != 0 {
            return Err(std::io::Error::other("unavailable kept artwork document")); // i18n: literal — internal history diagnostic
        }
        file
    };
    #[cfg(not(any(unix, windows)))]
    let file = fs::File::open(&path)?;
    let owner = crate::storage::OwnedPath::from_open_file(&path, &file)?;
    owner.verify()?;
    // Stream the header fields rather than allocating another full artwork
    // document; an invalid or unsupported document cannot prove absence.
    let named = serde_json::from_reader::<_, Named>(BufReader::new(file)).map_err(std::io::Error::other)?;
    owner.verify()?;
    if named.format != FORMAT || named.version > VERSION {
        return Err(std::io::Error::other("unavailable kept artwork document")); // i18n: literal — internal history diagnostic
    }
    Ok(named.undo_history)
}

/// Lenient inspection is enough for the test inventory report, not pruning.
#[cfg(test)]
fn history_named_in(dir: &Path) -> Option<String> {
    history_named_in_checked(dir).ok().flatten()
}

/// The count of saves that changed the artwork in `dir` ([`ArtworkFile::changes`]), as its file
/// says; none without a file, or one from before it was counted.
pub(crate) fn changes_in(dir: &Path) -> Option<u64> {
    #[derive(serde::Deserialize)]
    struct Changes {
        changes: Option<u64>,
    }
    let file = std::io::BufReader::new(fs::File::open(dir.join("artwork.json")).ok()?);
    serde_json::from_reader::<_, Changes>(file).ok()?.changes
}

/// A plugin's artwork's data in its folder.
pub(crate) const PLUGIN_DATA: &str = "plugin-data.bin";

/// The view an artwork was left with, as earlier versions kept it: of it only its turn counts now
/// (`rotation`, radians clockwise on screen), less what of that was the view turning with the
/// device (`followed`); where on the canvas it was and its zoom are not kept.
#[derive(Clone, Copy, Debug, Default, serde::Deserialize)]
struct LeftView {
    #[serde(default)]
    rotation: f32,
    #[serde(default)]
    followed: f32,
}

impl ArtworkFile {
    /// The quarter turns clockwise it is kept at: as kept, or, kept by a version before that, the
    /// turn nearest the view it was left with; upright if neither.
    fn kept_turns(&self) -> u8 {
        let left = self.view.and_then(|v| {
            let followed = if v.followed.is_finite() { v.followed } else { 0.0 };
            crate::nearest_quarter_turns(v.rotation - followed)
        });
        self.turns.or(left).unwrap_or(0) % 4
    }
}

/// An artwork's time-lapse in a package: whether it records, its video's settings (quality 0 to 3,
/// resolution 0 to 2, HEVC or H.264), and its video so far as MP4 files in order, `width` ×
/// `height` at `fps` and `bitrate` bits a second.
#[derive(Clone, Debug, uniffi::Record)]
pub struct PackageTimeLapse {
    pub recording: bool,
    pub quality: u8,
    pub resolution: u8,
    pub hevc: bool,
    pub segments: Vec<String>,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub bitrate: u64,
}

/// What an artwork keeps about itself besides the picture.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize, uniffi::Record)]
pub struct ArtworkInfo {
    /// When it was made, milliseconds since 1970 (0: not known).
    #[serde(default)]
    pub created_ms: u64,
    /// Strokes made on it.
    #[serde(default)]
    pub strokes: u64,
    /// Time spent on it, milliseconds.
    #[serde(default)]
    pub tracked_ms: u64,
    /// Who made it.
    #[serde(default)]
    pub author: String,
}

pub(crate) fn file_error(context: &str, e: impl std::fmt::Display) -> MobileError {
    MobileError::File { reason: crate::trf("{0}: {1}", &[("0", &crate::tr(context)), ("1", &e)]) }
}

/// What a save writes, taken under the lock: the artwork's file, the layers not already in the
/// folder as they are (each with its hash) and the picture (if shown). What the GPU still copies
/// back is waited for after the lock is let go.
pub(crate) struct SaveSnapshot {
    /// The exact canvas and its changed layers, to count as changed again if the save fails.
    /// A model's Color canvas can be parked while the live session paints another channel.
    changed: Option<(u64, Vec<LayerId>)>,
    /// How many layers were laid again beside the canvas by then (see `laid_beside.rs`).
    laid: u64,
    file: ArtworkFile,
    layers: Vec<(LayerId, u64, Vec<u8>)>,
    /// Layers on their way back from the GPU, to be checked against the folder once here.
    reading: Vec<(LayerId, menrva_gpu::Readback)>,
    /// Layers still the PNG files they were opened from (not shown yet), written as they are.
    files: Vec<(LayerId, Vec<u8>)>,
    /// The picture for the gallery, made small on the GPU (only it comes back, not the canvas).
    composite: Option<menrva_gpu::PendingThumbnail>,
    /// Not shown yet, with no thumbnail in the folder: one made from its top picture, for the
    /// gallery until the canvas draws its own.
    unshown: Option<(u32, u32, Vec<u8>)>,
    model: Option<crate::scene3d::ModelSnapshot>,
    /// The device read from, to tell whether it was lost meanwhile.
    gpu: Option<menrva_gpu::Gpu>,
    /// The Reference window's picture, if it has one.
    reference_picture: Option<Arc<Vec<u8>>>,
    /// The pictures of the windows opened besides it, each if it has one.
    more_pictures: Vec<Option<Arc<Vec<u8>>>>,
    /// Previously saved pictures whose read refused. Not a clear operation.
    keep_reference_picture: bool,
    keep_more_pictures: Vec<bool>,
    /// The files of the pictures laid in the canvas's space, each by its name: those the document
    /// or its undo history names (see `board.rs`).
    board: Vec<(u64, crate::board::Held)>,
    /// A plugin's artwork's data, if it is one.
    plugin_data: Option<Vec<u8>>,
    /// The data of each plugin's layer (empty while it has none yet), for its file beside the
    /// layer's pixels; those whose data couldn't be read left out.
    layer_data: Vec<(LayerId, Arc<Vec<u8>>)>,
    /// The layers' stores (see `layer_store.rs`): those changed, their kind and their planes on
    /// their way back from the GPU; and those whose files there stay as they are.
    stores: Vec<(LayerId, u32, Option<menrva_engine::material_binding::MaterialBinding>, Vec<menrva_gpu::Readback>)>,
    stores_kept: Vec<LayerId>,
    /// Stores still the files they were opened from (not shown yet), written as they are.
    store_files: Vec<(LayerId, Vec<u8>)>,
    /// The undo history: what is new of it since the last save there.
    history: Captured,
}

#[cfg(test)]
impl SaveSnapshot {
    /// The layers the snapshot started back from the GPU (not taken as read ahead).
    pub(crate) fn read_again(&self) -> Vec<u64> {
        self.reading.iter().map(|(id, _)| id.0).collect()
    }
}

/// How much of a save's layers may still be on their way back from the GPU when the lock is let
/// go; past it they are read (and those unchanged let go) under it, or for the autosave read
/// ahead of its snapshot as much at a time (see [`LayersAhead`]).
const READ_AFTER_LOCK: usize = 256 << 20;

/// [`READ_AFTER_LOCK`], in tests [`TESTS_READ_AFTER_LOCK`].
fn read_after_lock() -> usize {
    if cfg!(test) { TESTS_READ_AFTER_LOCK.load(std::sync::atomic::Ordering::Relaxed) } else { READ_AFTER_LOCK }
}

/// The tests' [`READ_AFTER_LOCK`]: small, so their saves go every way (the app's for a benchmark).
pub(crate) static TESTS_READ_AFTER_LOCK: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(64 << 10);

/// How long a save asked for (the app going out of sight, the artwork closed) goes on laying plugins'
/// layers a transform turned (see `laid_beside.rs`) before it saves them as they show.
const SAVE_LAYS_MOST: std::time::Duration = std::time::Duration::from_secs(2);

/// How long an autosave, once it has read ahead what changed, waits for a moment with nothing
/// under way (between strokes) to take its snapshot in, before it gives way and looks again later.
const SNAPSHOT_WAIT: std::time::Duration = std::time::Duration::from_secs(if cfg!(test) { 2 } else { 4 });
/// How often it looks for that moment.
const SNAPSHOT_LOOK: std::time::Duration = std::time::Duration::from_millis(8);
/// How many times a save asked for reads ahead what changed before the snapshot reads what is
/// still left in its hold (only when changes keep coming as it reads).
const SAVE_READS_AHEAD: u32 = 3;

/// Layers a save read ahead of its snapshot, outside the snapshot's hold of the canvas (see
/// [`CanvasSession::read_layers_ahead`]), painting going on meanwhile: each with its pixels'
/// version as read, and their hash with the pixels, or none where they are what the folder has.
/// The snapshot takes a layer as read when its version hasn't moved since (its pixels are the
/// same: every change gives a layer a new version, in the render that makes it), and reads again
/// only those whose has, so the save is the artwork at the snapshot's moment whatever was painted
/// while it read.
#[derive(Default)]
pub(crate) struct LayersAhead {
    layers: std::collections::HashMap<LayerId, ReadLayer>,
    /// And what is new of the undo history, read so too.
    history: HistoryAhead,
    window: ReadWindow,
}

/// Only a speculative autosave has a deadline. A busy canvas then needs
/// the worker's next look, which can ask for a Moment before reading.
#[derive(Default, Clone, Copy)]
enum ReadWindow {
    #[default]
    Unbounded,
    Before(std::time::Instant),
    Yielded,
}

impl ReadWindow {
    fn expired(self, now: std::time::Instant) -> bool {
        match self {
            Self::Unbounded => false,
            Self::Before(due) => now >= due,
            Self::Yielded => true,
        }
    }

    /// Between lots only. Finish a quiet look even past its deadline so a
    /// large, unchanged canvas needn't be read twice. Once a busy look
    /// yields, neither the history nor the snapshot may start more copies.
    fn admit(
        &mut self,
        now: impl Fn() -> std::time::Instant,
        quiet: impl Fn() -> bool,
        wait: impl FnOnce(std::time::Duration),
    ) -> bool {
        let mut most = crate::FRAMES_LAY_MOST;
        match *self {
            Self::Unbounded => {}
            Self::Yielded => return false,
            Self::Before(due) => {
                let left = due.saturating_duration_since(now());
                if !left.is_zero() {
                    most = most.min(left);
                } else if !quiet() {
                    *self = Self::Yielded;
                    return false;
                }
            }
        }
        wait(most);
        if self.expired(now()) && !quiet() {
            *self = Self::Yielded;
            return false;
        }
        true
    }
}

/// A layer read ahead (see [`LayersAhead`]).
struct ReadLayer {
    /// The canvas it was read on ([`menrva_gpu::Canvas::id`]): another's layers (the canvas across
    /// a crop, put back by undo while a save reads) number their versions alike.
    canvas: u64,
    version: u64,
    hash: u64,
    /// None where the folder has these pixels already.
    rgba: Option<Vec<u8>>,
}

impl LayersAhead {
    /// For a save into `dir`, with what the saves before it `saved` there.
    fn new(dir: &Path, saved: &mut Saved) -> LayersAhead {
        saved.history_read();
        let none = HistoryFiles::default();
        let history = HistoryAhead::new(dir, if saved.dir == dir { &saved.history } else { &none });
        LayersAhead { layers: std::collections::HashMap::new(), history, window: ReadWindow::Unbounded }
    }

    fn await_lot(&mut self, shared: &crate::Shared) -> bool {
        self.window.admit(std::time::Instant::now, || shared.quiet(), |most| shared.await_gpu(most))
    }

    /// Whether layer `id` was read on `canvas` at `version`.
    fn has(&self, id: LayerId, canvas: u64, version: u64) -> bool {
        self.layers.get(&id).is_some_and(|l| l.canvas == canvas && l.version == version)
    }

    /// Layer `id` as read, if it was read on `canvas` at `version`: its hash and its pixels (none
    /// where the folder has them).
    fn take(&mut self, id: LayerId, canvas: u64, version: u64) -> Option<(u64, Option<Vec<u8>>)> {
        if !self.has(id, canvas, version) {
            return None;
        }
        self.layers.remove(&id).map(|l| (l.hash, l.rgba))
    }

    /// How many layers are held read (for tests).
    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.layers.len()
    }
}

/// What the last saves wrote: the folder, and a hash of each layer's pixels, so layers that
/// haven't changed aren't written again.
#[derive(Default)]
pub(crate) struct Saved {
    dir: PathBuf,
    layers: std::collections::HashMap<LayerId, u64>,
    sets: crate::scene3d::SavedSets,
    /// Exact immutable normal/occlusion map owners last read or successfully placed here.
    surface_maps: crate::scene3d::SavedSurfaceMaps,
    /// Which autosave may save: one started under another number has been stopped.
    autosave: u64,
    /// A hash of the Reference window's picture as the folder has it, if it has one, and of each
    /// picture of the windows opened besides it.
    reference_picture: Option<u64>,
    more_pictures: Vec<Option<u64>>,
    /// A hash of each plugin's layer's data as its file in the folder has it.
    pub(crate) layer_data: std::collections::HashMap<LayerId, u64>,
    /// What of the undo history the folder has, and whether the last save that found the storage full
    /// let it go.
    history: HistoryFiles,
    history_let_go: bool,
    /// The folder it was opened from or last saved into, the count of saves that changed it there
    /// ([`ArtworkFile::changes`]) and the session's edits as of then.
    changed: Option<(PathBuf, u64, u64)>,
    /// An actual open (before applying app setup), or the last whole saved/opened edit receipt.
    /// A partial pre-tool publication and a failed write are never a whole baseline.
    autosave_baseline: Option<AutosaveBaseline>,
    /// How many layers had been laid again beside the canvas as of then: none of those edits.
    laid: u64,
    /// The undo history opened with it, being read: the edits in [`Saved::changed`] are without
    /// its steps, which come once it is read.
    plus_opened: Option<Arc<history_file::HistoryReading>>,
    /// The same: the files it is in come into [`Saved::history`] once it is read.
    files_opened: Option<Arc<history_file::HistoryReading>>,
    /// The artwork apart from any tool open as last saved (see [`State::apart_from_tool`]).
    apart: Option<ApartFromTool>,
}

enum AutosaveBaseline {
    Opened(PathBuf),
    Kept(PathBuf, u64),
}

/// Exact metadata independent of a tool's pending document/pixels. It can change without
/// a completed stroke or document edit (e.g. Canvas Information naming or author changes).
#[derive(PartialEq)]
struct ApartFromTool {
    document: Document,
    steps: u64,
    name: String,
    generated_untitled: bool,
    author: String,
}

impl Saved {
    // A failed attempt may have retargeted the layer cache (self.dir).
    // Only a successful publication changes the owner of the pre-tool snapshot.
    fn published_at(&self, dir: &Path) -> bool {
        self.changed.as_ref().is_some_and(|(at, _, _)| at == dir)
    }

    fn kept_at(&self, dir: &Path) -> Option<u64> {
        match &self.autosave_baseline {
            Some(AutosaveBaseline::Kept(at, edits)) if at == dir => Some(*edits),
            _ => None,
        }
    }

    fn kept_whole(&mut self, dir: &Path, edits: u64) {
        self.autosave_baseline = Some(AutosaveBaseline::Kept(dir.to_path_buf(), edits));
    }

    /// The count of saves that changed it ([`ArtworkFile::changes`]) for a save into `dir` with the
    /// session's edits at `edits`: as it was if nothing changed since it was opened from there or
    /// last saved there, one more if anything did. A session saving into a folder it didn't open
    /// or save into (a new artwork, one brought in) counts on from what is there, if anything.
    fn changes_for(&self, dir: &Path, edits: u64) -> u64 {
        match &self.changed {
            Some((at, count, then)) if at == dir => {
                let then = then.wrapping_add(self.plus_opened.as_ref().map_or(0, |reading| reading.steps()));
                if then == edits { *count } else { count.saturating_add(1) }
            }
            _ => changes_in(dir).map_or(0, |n| n.saturating_add(1)),
        }
    }

    /// [`Saved::history`] with the files of the undo history opened with it, waited for while that
    /// is being read (the first save's to do).
    fn history_read(&mut self) {
        if let Some(files) = self.files_opened.take().and_then(|reading| reading.take_files()) {
            self.history = files;
        }
    }

    /// The hashes of the layers the last saves wrote to `dir`; none for another folder.
    pub(crate) fn known(&self, dir: &Path) -> std::collections::HashMap<LayerId, u64> {
        if self.dir == dir { self.layers.clone() } else { Default::default() }
    }

    /// An artwork opened from `dir`: its layer files are what the last save there wrote, their
    /// hashes known as each is read ([`Saved::read`]).
    pub(crate) fn opened(&mut self, dir: &Path) {
        self.dir = dir.to_path_buf();
        self.autosave_baseline = Some(AutosaveBaseline::Opened(dir.to_path_buf()));
        self.layers.clear();
        self.surface_maps.clear();
        self.reference_picture = None;
        self.more_pictures.clear();
        self.layer_data.clear();
        self.history = HistoryFiles::default();
        self.files_opened = None;
    }

    /// Layer `id` read from its file, its pixels' [`pixels_hash`]: a save that finds it unchanged
    /// leaves it.
    pub(crate) fn read(&mut self, id: LayerId, hash: u64) {
        self.layers.insert(id, hash);
    }

    /// The folder the artwork was opened from or last saved into; empty before either.
    pub(crate) fn folder(&self) -> &Path {
        &self.dir
    }

    /// The artwork opened again from its folder in place (see `lost.rs`): what the folder holds is
    /// as `fresh`, that open, found it; the autosave running goes on.
    pub(crate) fn reopened(&mut self, fresh: Saved) {
        let autosave = self.autosave;
        *self = fresh;
        self.autosave = autosave;
    }
}

const PIXELS_HASH_PRIME: u64 = 0x0000_0100_0000_01B3;
const PIXELS_HASH_START: u64 = 0xCBF2_9CE4_8422_2325;

/// A quick hash of pixels, to tell a changed layer from one saved already.
/// This is an existing saved/history/material identity; the word and tail
/// arithmetic and order must never change.
pub(crate) fn pixels_hash(rgba: &[u8]) -> u64 {
    let (words, rest) = rgba.as_chunks::<8>();
    let mut h = PIXELS_HASH_START;
    for w in words {
        h = (h ^ u64::from_le_bytes(*w)).wrapping_mul(PIXELS_HASH_PRIME).rotate_left(29);
    }
    for &b in rest {
        h = (h ^ u64::from(b)).wrapping_mul(PIXELS_HASH_PRIME);
    }
    h
}

/// The identical hash over a concatenation of row slices and implicit
/// transparent zeros. A row boundary is not a hash-word boundary: odd
/// widths leave four bytes for the next row. Only the final partial word
/// uses the legacy byte-by-byte tail rule (no rotation).
struct PixelsHashStream {
    h: u64,
    tail: [u8; 8],
    used: usize,
}
impl PixelsHashStream {
    fn new() -> Self {
        Self { h: PIXELS_HASH_START, tail: [0; 8], used: 0 }
    }
    #[inline]
    fn word(&mut self, w: u64) {
        self.h = (self.h ^ w).wrapping_mul(PIXELS_HASH_PRIME).rotate_left(29);
    }
    fn add(&mut self, mut bytes: &[u8]) {
        if self.used != 0 {
            let mut input = bytes.iter();
            for (slot, &byte) in self.tail.iter_mut().skip(self.used).zip(input.by_ref()) {
                *slot = byte;
                self.used += 1;
            }
            bytes = input.as_slice();
            if self.used < 8 {
                return;
            }
            self.word(u64::from_le_bytes(self.tail));
            self.used = 0;
        }
        let (words, rest) = bytes.as_chunks::<8>();
        // Same unrolled-by-compiler fast word loop as pixels_hash.
        for w in words {
            self.word(u64::from_le_bytes(*w));
        }
        for (slot, &byte) in self.tail.iter_mut().zip(rest) {
            *slot = byte;
        }
        self.used = rest.len();
    }
    fn zeros(&mut self, mut bytes: usize) {
        if self.used != 0 {
            let take = (8 - self.used).min(bytes);
            for slot in self.tail.iter_mut().skip(self.used).take(take) {
                *slot = 0;
            }
            self.used += take;
            bytes -= take;
            if self.used < 8 {
                return;
            }
            self.word(u64::from_le_bytes(self.tail));
            self.used = 0;
        }
        // Omitted transparent pixels still participate in the existing
        // checksum. No expanded padded RGBA buffer is allocated or read.
        for _ in 0..bytes / 8 {
            self.word(0);
        }
        self.used = bytes % 8;
        self.tail = [0; 8];
    }
    fn finish(self) -> u64 {
        self.tail.iter().take(self.used).fold(self.h, |h, &b| (h ^ u64::from(b)).wrapping_mul(PIXELS_HASH_PRIME))
    }
}

impl crate::State {
    /// The time counted since tracking last started goes into the artwork's (at most a day at
    /// once), and counts on from now.
    pub(crate) fn count_tracked_time(&mut self) {
        let Some(since) = self.tracking_since else { return };
        let now = std::time::Instant::now();
        let ms = u64::try_from(now.duration_since(since).as_millis()).unwrap_or(u64::MAX).min(24 * 3600 * 1000);
        self.info.tracked_ms = self.info.tracked_ms.saturating_add(ms);
        self.tracking_since = Some(now);
    }

    /// See [`CanvasSession::edits`]. A stroke counts from its lift, before the canvas lays it (and
    /// its step) at the next frame.
    pub(crate) fn edits(&self) -> u64 {
        let canvas = self.canvas.as_ref();
        let steps =
            canvas.map_or_else(|| self.opened_history_steps(), |c| c.steps_made().wrapping_add(c.strokes_ended()));
        self.revision.wrapping_add(steps)
    }

    /// Nothing long under way that saving would end or cut short (a transform, an adjustment, text
    /// being edited, a selection or a fill being made): strokes aside, which come and go.
    pub(crate) fn settled(&self) -> bool {
        self.transform.is_none()
            && !self.adjusting
            && self.text_edit.is_none()
            && self.pending_doc.is_none()
            && self.feather_base.is_none()
            && self.selection_before.is_none()
            // a ColorDrop's fill still open
            && self.pour.is_none()
    }

    /// The document as it was before the tool still open began ([`State::settled`] false), its layers'
    /// pixels as the canvas set them aside; none for a model, whose layers are several canvases'.
    pub(crate) fn before_tool(&self) -> Option<Document> {
        if self.scene.is_some() || self.stroke.is_some() {
            return None;
        }
        let edited = self.text_edit.as_ref().map(|t| &t.before);
        Some(edited.or(self.pending_doc.as_ref()).unwrap_or(&self.doc).clone())
    }

    /// What tells the artwork, apart from a tool still open, from what it was: the pre-tool
    /// document, completed steps and exact independent title/author metadata.
    fn apart_from_tool(&self) -> Option<ApartFromTool> {
        Some(ApartFromTool {
            document: self.before_tool()?,
            steps: self.edits().wrapping_sub(self.revision),
            name: self.name.clone(),
            generated_untitled: self.generated_untitled,
            author: self.info.author.clone(),
        })
    }

    /// Nothing under way that saving would end or cut short: nothing long ([`State::settled`]) and
    /// no stroke.
    pub(crate) fn idle(&self) -> bool {
        self.settled()
            && self.stroke.is_none()
            && self.wet_pending.is_none()
            && self.held_pen.is_empty()
            && self.plugin_artwork.as_ref().is_none_or(|a| !a.down)
            && self.shape.is_none()
            && self.scene.as_ref().is_none_or(|s| !s.stroking)
    }

    /// The artwork as it is now, for saving into `dir`: a layer already there as it is (its hash
    /// among the `known` and its file there) is let go as soon as it is read, so a save holds only
    /// the layers that changed. Up to [`READ_AFTER_LOCK`] of the layers, and the picture, are
    /// only started back from the GPU here, to be waited for once the lock is let go; the rest
    /// are read here. Layers read `ahead` as they are now are taken as read. `bounded`: none is
    /// waited for here, the rest only started back; but if those come to more than
    /// [`READ_AFTER_LOCK`], nothing is taken and there is no snapshot (none: they are read ahead
    /// first). With `before` (the document [`State::before_tool`] gave), the artwork as it was before
    /// the tool still open: the layers it changes as it set them aside, and no picture for the
    /// gallery, which keeps its last; no snapshot while the tool's work is still being laid.
    pub(crate) fn save_snapshot(
        &mut self,
        dir: &Path,
        known: &std::collections::HashMap<LayerId, u64>,
        mut ahead: Option<&mut LayersAhead>,
        bounded: bool,
        before: Option<Document>,
    ) -> Result<Option<SaveSnapshot>, MobileError> {
        let changed = |id: LayerId, rgba: Vec<u8>| {
            let hash = pixels_hash(&rgba);
            let there = known.get(&id) == Some(&hash) && layer_path(dir, id).exists();
            (!there).then_some((id, hash, rgba))
        };
        // one opened only to be read never read its undo history: saved, it would be left out
        if self.opened_to_read {
            return Err(file_error(crate::message!("saving"), crate::tr("the artwork was opened only to be read")));
        }
        // An unavailable picture can remain at its original saved slot.
        // It cannot follow a pane to another ordinal or a Save As destination
        // until it can actually be read, explicitly replaced, or cleared.
        let unavailable_primary = self
            .reference_picture_unavailable
            .as_ref()
            .is_some_and(|old| old != &dir.join(crate::reference_window::REFERENCE_PICTURE));
        let unavailable_extra = self.more_references.iter().enumerate().any(|(i, pane)| {
            pane.picture_unavailable
                .as_ref()
                .is_some_and(|old| old != &dir.join(crate::reference_window::more_picture(i)))
        });
        if unavailable_primary || unavailable_extra {
            return Err(file_error(
                crate::message!("writing the reference picture"),
                crate::tr("This file could not be read."),
            ));
        }
        // a device lost read back nothing true, and a canvas that went with one held the pixels:
        // nothing is saved, and the folder keeps the last save as it is
        if self.lost_device() {
            return Err(file_error(crate::message!("reading the layers"), crate::tr("the graphics device was lost")));
        }
        // Refuse held material projections independently of 'before': an
        // explicit save otherwise has an empty aside set and can read the
        // transformed visible bytes ahead, but keep the untransformed store.
        // Do not flatten, release, consume changed IDs or write anything.
        let held_material_error = || {
            file_error(crate::message!("saving a layer's store"), "Finish the held material-layer edit before saving.")
        };
        if self.canvas.as_ref().is_some_and(|canvas| canvas.has_held_material_projection()) {
            return Err(held_material_error());
        }
        // the layers a tool still open changes: read as it set them aside, and still changed after
        let aside = match (&before, self.canvas.as_deref()) {
            (None, _) => Vec::new(),
            (Some(_), Some(canvas)) if self.gpu.is_some() => match canvas.layers_set_aside() {
                Some(layers) => layers,
                None => return Ok(None),
            },
            (Some(_), _) => return Ok(None),
        };
        // the time on it up to now saved with it
        self.count_tracked_time();
        let model = self.model_snapshot()?;
        // the gallery's turn, as the canvas is left
        self.turns = self.shown_turns();
        let mut file = ArtworkFile {
            format: FORMAT.to_owned(),
            version: VERSION,
            name: self.name.clone(),
            generated_untitled_name: crate::artwork_title::receipt(&self.name, self.generated_untitled),
            document: self.doc.clone(),
            outside: Vec::new(),
            rough: self.laid_beside.rough_layers(),
            info: self.info.clone(),
            turns: Some(self.turns).filter(|&t| t != 0),
            view: None,
            model: model.as_ref().map(|m| m.saved.clone()),
            reference: Some(self.reference_window.clone()).filter(|w| !w.is_unused()),
            references: self.more_references.iter().map(|m| m.window.clone()).collect(),
            first_save_references: None,
            // (opened with its plugin off, it stays the plugin's: its kind and data kept as they were)
            plugin: self
                .plugin_artwork
                .as_ref()
                .map(|a| a.kind.clone())
                .or_else(|| self.plugin_opened.as_ref().map(|o| o.kind.clone())),
            plugin_layer: self
                .plugin_artwork
                .as_ref()
                .map(|a| a.layer.0)
                .or_else(|| self.plugin_opened.as_ref().and_then(|o| o.layer)),
            plugin_values: self.plugin_values.clone(),
            // (counted as it is written: see `write_or_keep_changed`)
            changes: 0,
            // (named once it is written)
            undo_history: None,
            history: None,
        };
        let mut layers = Vec::new();
        let mut reading = Vec::new();
        let mut files = Vec::new();
        let mut composite = None;
        let mut unshown = None;
        let mut changed_canvas = None;
        let (mut stores, mut stores_kept, mut store_files) = (Vec::new(), Vec::new(), Vec::new());
        // shown but its canvas not made yet: made now, so the save has its picture for the gallery.
        // Not while another thread makes it (as the artwork opens): it would be made twice over,
        // and what was opened is still what there is, saved as it is below
        if self.gpu.is_some() && self.canvas.is_none() {
            self.ensure_canvas();
        }
        if before.is_none()
            && let (Some(canvas), Some(gpu)) = (self.canvas.as_mut(), self.gpu.as_ref())
        {
            canvas.render(gpu, &mut self.doc, None);
        }
        // Rendering can resolve queued owner changes (e.g. history restore
        // followed by a transform). Recheck the actual current holder before
        // any disk custody or taking the changed layers, not merely the earlier
        // planned owner state.
        if self.canvas.as_ref().is_some_and(|canvas| canvas.has_held_material_projection()) {
            return Err(held_material_error());
        }
        // one whose file couldn't be read, deleted: its file kept aside before the save tidies it
        // away (and before the canvas's changed layers are taken: stopped here after, they were
        // forgotten, and the next save that got through left their files as they were)
        let gone: Vec<LayerId> = self.unreadable.iter().copied().filter(|id| self.doc.layer(*id).is_none()).collect();
        for id in gone {
            keep_unreadable_aside(dir, id)?;
            self.unreadable.remove(&id);
        }
        // bounded: what is left to read of the undo history must come back after the hold too
        if bounded
            && let Some(ahead) = ahead.as_deref()
            && self.history_unread(&ahead.history) > read_after_lock() as u64
        {
            return Ok(None);
        }
        if let (Some(canvas), Some(gpu)) = (self.canvas.as_mut(), self.gpu.as_ref()) {
            let (w, h) = (self.doc.width(), self.doc.height());
            // bounded: what is left to read must come back after the hold, a lot of it at most
            if bounded {
                let changed = canvas.changed();
                let read = |id: LayerId| {
                    !aside.contains(&id)
                        && ahead.as_deref().is_some_and(|a| a.has(id, canvas.id(), canvas.layer_version(id)))
                };
                let unread = before
                    .as_ref()
                    .unwrap_or(&self.doc)
                    .pixel_layer_ids()
                    .filter(|&id| {
                        let wanted = changed.contains(&id) || !known.contains_key(&id) || !layer_path(dir, id).exists();
                        let left_as_it_is = self.unreadable.contains(&id) && !changed.contains(&id);
                        wanted && !left_as_it_is && !read(id)
                    })
                    .count();
                if unread > 1 && unread.saturating_mul(layer_read_bytes(w, h)) > read_after_lock() {
                    return Ok(None);
                }
            }
            let changed_now = canvas.take_changed();
            let changed_ids: Vec<_> = changed_now.iter().copied().collect();
            let mut read_all = || -> Result<(), MobileError> {
                // the layers with pixels (a group has none of its own)
                for id in before.as_ref().unwrap_or(&self.doc).pixel_layer_ids() {
                    // unchanged since it was read or saved, its file there: left as it is, unread
                    if !changed_now.contains(&id) && known.contains_key(&id) && layer_path(dir, id).exists() {
                        continue;
                    }
                    // its file couldn't be read (the layer shows empty): never written over until
                    // the layer is painted on, and then kept aside first
                    if self.unreadable.contains(&id) {
                        if !changed_now.contains(&id) {
                            continue;
                        }
                        keep_unreadable_aside(dir, id)?;
                        self.unreadable.remove(&id);
                    }
                    // read ahead as it is now: taken as read (its pixels' version hasn't moved)
                    if !aside.contains(&id)
                        && let Some((hash, rgba)) =
                            ahead.as_deref_mut().and_then(|a| a.take(id, canvas.id(), canvas.layer_version(id)))
                    {
                        layers.extend(rgba.map(|rgba| (id, hash, rgba)));
                        continue;
                    }
                    let after: usize = reading.iter().map(|(_, r): &(LayerId, menrva_gpu::Readback)| r.bytes()).sum();
                    let read = canvas
                        .start_reading_layer_set_aside(gpu, id)
                        .map_err(|e| file_error(crate::message!("reading a layer"), e))?;
                    // (bounded, what is left was found to be little: all of it comes back after)
                    if after + read.bytes() <= read_after_lock() || bounded {
                        reading.push((id, read));
                    } else {
                        let rgba = read.pixels().map_err(|e| file_error(crate::message!("reading a layer"), e))?;
                        layers.extend(changed(id, rgba));
                    }
                }
                Ok(())
            };
            // a layer that can't be read: those changed count as changed again, for the next save
            if let Err(e) = read_all() {
                canvas.mark_changed(changed_ids);
                return Err(e);
            }
            // the layers' stores: one whose layer is unchanged since a save into this folder stays
            // as its file is; a store that can't be read isn't saved (its paint dries as it shows)
            for (id, store) in canvas.stores() {
                // (one the tool open changes is read once it ends)
                if self.doc.layer(id).is_none() || (aside.contains(&id) && changed_now.contains(&id)) {
                    continue;
                }
                let path = crate::layer_store::store_path(dir, id);
                if !changed_now.contains(&id) && known.contains_key(&id) && path.exists() {
                    stores_kept.push(id);
                    continue;
                }
                let reads: Result<Vec<_>, _> =
                    store.planes.iter().map(|p| canvas.start_reading_layer(gpu, *p)).collect();
                match reads {
                    Ok(reads) => stores.push((id, store.kind, store.material.clone(), reads)),
                    Err(e) if menrva_gpu::is_material_kind(store.kind) => {
                        canvas.mark_changed(changed_ids);
                        return Err(file_error(crate::message!("reading a layer's store"), e));
                    }
                    Err(e) => log::error!("layer {id:?}'s store: {e}"),
                }
            }
            // for the gallery's thumbnail: private layers left out, the picture made small on the
            // GPU, so only that comes back (the whole canvas, read each save, was most of an
            // autosave's memory traffic on a large canvas)
            if before.is_none() {
                let private = self.doc.private_layers();
                canvas.render_finished(gpu, &mut self.doc);
                composite =
                    Some(canvas.start_composite_thumbnail_without(gpu, &mut self.doc, THUMBNAIL_SIDE, &private));
            }
            canvas.mark_changed(aside);
            changed_canvas = Some((canvas.id(), changed_ids));
        } else {
            // not shown yet: what was opened is still what there is. A layer still its file isn't
            // decoded: it is written as it is, or not at all if that file is there
            for (id, layer) in &self.pending_pixels {
                match layer {
                    Opened::File(from) => {
                        let to = layer_path(dir, *id);
                        if *from != to {
                            let bytes =
                                fs::read(from).map_err(|e| file_error(crate::message!("reading a layer"), e))?;
                            if fs::read(&to).ok().as_ref() != Some(&bytes) {
                                files.push((*id, bytes));
                            }
                        }
                    }
                    Opened::Png(bytes) => {
                        if fs::read(layer_path(dir, *id)).ok().as_ref() != Some(bytes) {
                            files.push((*id, bytes.clone()));
                        }
                    }
                    Opened::Pixels(rgba) => layers.extend(changed(*id, rgba.clone())),
                    Opened::ModelPixels(rgba) => layers.extend(changed(*id, rgba.as_ref().clone())),
                }
            }
            // a layer the document has that wasn't opened (one added before the canvas was made,
            // empty; a mask, white) and has no file there: written so, so that the document names
            // no layer file the folder lacks
            let each = self.doc.width() as usize * self.doc.height() as usize * 4;
            for id in self.doc.pixel_layer_ids() {
                if self.pending_pixels.iter().any(|(at, _)| *at == id) || layer_path(dir, id).exists() {
                    continue;
                }
                let mask = self.doc.layer(id).is_some_and(|l| l.kind == LayerKind::Mask);
                layers.extend(changed(id, vec![if mask { 255 } else { 0 }; each]));
            }
            for (id, bytes) in &self.pending_stores {
                if fs::read(crate::layer_store::store_path(dir, *id)).ok().as_ref() != Some(bytes) {
                    store_files.push((*id, bytes.clone()));
                } else {
                    stores_kept.push(*id);
                }
            }
            // a picture made into an artwork and saved before it is shown (the app may be closed
            // before it is): the gallery shows the picture
            if !dir.join("thumbnail.png").exists() {
                let (w, h) = (self.doc.width(), self.doc.height());
                unshown = self.pending_pixels.iter().rev().find_map(|(_, layer)| match layer {
                    Opened::Pixels(rgba) => Some(thumbnail(rgba, w, h, THUMBNAIL_SIDE)),
                    Opened::ModelPixels(rgba) => Some(thumbnail(rgba, w, h, THUMBNAIL_SIDE)),
                    Opened::File(_) | Opened::Png(_) => None,
                });
            }
        }
        let gpu = self.gpu.clone();
        let reference_picture = self.reference_picture.clone();
        let more_pictures = self.more_references.iter().map(|m| m.picture.clone()).collect();
        let keep_reference_picture = self.reference_picture_unavailable.is_some();
        let keep_more_pictures = self.more_references.iter().map(|m| m.picture_unavailable.is_some()).collect();
        let board = self.board_files();
        let board = self.board.for_save(&board);
        let plugin_data = self
            .plugin_artwork
            .as_ref()
            .map(|a| a.kept.clone())
            .or_else(|| self.plugin_opened.as_ref().and_then(|o| o.data.clone()));
        let doc = before.as_ref().unwrap_or(&self.doc);
        let layer_data = doc
            .layers()
            .iter()
            .filter(|l| !self.layer_data_unread.contains(&l.id))
            .filter_map(|l| Some((l.id, l.plugin.as_ref()?.data.clone().unwrap_or_default())))
            .collect();
        file.document = doc.clone();
        // (the artwork is saved even when its undo history can't be)
        #[cfg(test)]
        let began = std::time::Instant::now();
        let history = ahead.map_or(Ok(Captured::Nothing), |ahead| self.capture_history(&mut ahead.history));
        let history = history.unwrap_or_else(|e| {
            log::warn!("saving without undo history: {e}");
            Captured::Nothing
        });
        #[cfg(test)]
        tests_took::note_history(began.elapsed());
        Ok(Some(SaveSnapshot {
            changed: changed_canvas,
            laid: self.laid_beside.made,
            file,
            layers,
            reading,
            files,
            composite,
            unshown,
            model,
            gpu,
            reference_picture,
            more_pictures,
            keep_reference_picture,
            keep_more_pictures,
            board,
            plugin_data,
            layer_data,
            stores,
            stores_kept,
            store_files,
            history,
        }))
    }
}

/// The scope of the snapshot actually published; a pre-tool save is not a full edit receipt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SaveScope {
    BeforeTool,
    Complete,
}

/// One immutable publication notice captured alongside the exact snapshot. The v2 wire event
/// remains the app document id and raw name; provenance and storage revision identify the
/// captured generation internally, never reread later from the mutable path.
#[derive(Debug)]
struct DocumentSaveReceipt {
    document: String,
    name: String,
    generated_untitled_name: Option<String>,
    changes: u64,
    edits: u64,
    scope: SaveScope,
}

impl DocumentSaveReceipt {
    fn captured(dir: &Path, file: &ArtworkFile, edits: u64, scope: SaveScope) -> Self {
        Self {
            document: crate::folders::folder_name(dir),
            name: file.name.clone(),
            generated_untitled_name: file.generated_untitled_name.clone(),
            changes: file.changes,
            edits,
            scope,
        }
    }

    fn fields(&self) -> serde_json::Value {
        // The documented document.save v2 fields are exactly document/name. No display
        // localization, change to plugin contract, or later filesystem metadata read.
        serde_json::json!({ "document": &self.document, "name": &self.name })
    }
}

/// Writes a save of the session at its edits `edits`; if it fails, the layers it had as changed
/// count as changed again.
fn write_or_keep_changed(
    session: &CanvasSession,
    saved: &mut Saved,
    dir: &Path,
    mut snapshot: SaveSnapshot,
    edits: u64,
    scope: SaveScope,
) -> Result<(), MobileError> {
    let changed = snapshot.changed.clone();
    let mut pictures = Vec::new();
    // a layer a transform turned laid again since is saved, but changes nothing the artwork holds: where
    // nothing else did, the gallery goes on showing when it was last edited
    let laid = snapshot.laid;
    let edits = edits.wrapping_sub(laid);
    let count = saved.changes_for(dir, edits);
    snapshot.file.changes = count;
    let notice = DocumentSaveReceipt::captured(dir, &snapshot.file, edits, scope);
    let only_laid = laid != saved.laid && saved.changed.as_ref().is_some_and(|(at, was, _)| at == dir && *was == count);
    let document = dir.join("artwork.json");
    let edited = only_laid.then(|| fs::metadata(&document).and_then(|m| m.modified()).ok()).flatten();
    // A finished transform may still be waiting for its off-canvas
    // tiles. Refusal is not an empty tile set: the snapshot cannot replace
    // the saved layer or prune its previous paint in that state. Admit the
    // actual captured document outside the canvas hold, before consuming
    // the previous-version request or starting any artwork writes.
    // Paint caches a successful hash; the writer's hash check reuses it.
    let outside = snapshot.file.document.layers().iter().filter_map(|l| l.outside.as_ref()).try_for_each(|paint| {
        paint.hash(pixels_hash).map(|_| ()).map_err(|e| file_error(crate::message!("writing off-canvas paint"), e))
    });
    let outside_admitted = outside.is_ok();
    let result = outside.and_then(|()| {
        // the version the folder holds kept first, once a run and before a canvas-wide change, so a
        // save that writes something wrong can be undone from the gallery (see `previous.rs`); one
        // that can't be kept never holds up the save
        let due = session.shared.previous_due.swap(crate::previous::NOT_DUE, std::sync::atomic::Ordering::Relaxed);
        if let Some(why) = crate::previous::due_why(due) {
            if let Err(e) = crate::previous::keep(dir, why) {
                log::warn!("keeping the artwork's previous version: {e}");
            }
            saved.history.previous_changed();
        }
        write_artwork(saved, dir, snapshot, &mut pictures)
    });
    // A producer's failed read is not disk exhaustion, even if its error
    // happens to contain similar words. Keep prior versions and history.
    // the storage too full for the save: the kept version goes (it holds files the save lets go
    // of), and the undo history, so the next save has the room this one would have had without them
    if outside_admitted && result.as_ref().is_err_and(|e| crate::storage::says_full(&e.to_string())) {
        if crate::previous::forget(dir) {
            log::warn!("the storage is full: the artwork's previous version let go");
            saved.history.previous_changed();
        }
        saved.history_let_go = history_file::let_go(dir, &mut saved.history);
        saved.history.found_full();
    }
    if result.is_ok() {
        saved.changed = Some((dir.to_path_buf(), count, edits));
        saved.laid = laid;
        if let (Some(edited), Ok(file)) = (edited, fs::File::options().write(true).open(&document)) {
            let _ = file.set_modified(edited);
        }
        if !pictures.is_empty() {
            session.shared.lock().board.saved(dir, &pictures);
        }
        saved.plus_opened = None;
    }
    if result.is_err()
        && let Some((owner, changed)) = changed
    {
        session.shared.lock().restore_save_changed(owner, changed);
    }
    if outside_admitted {
        session.note_room(&result);
    }
    if result.is_ok() {
        session.folder_saved(dir, notice);
    }
    result
}

/// Test fixtures which explicitly simulate a save notification of a pre-existing on-disk
/// artwork rather than running a CanvasSession save. Production dispatch uses its receipt.
#[cfg(test)]
pub(crate) fn document_saved(dir: &Path) -> serde_json::Value {
    serde_json::json!({ "document": crate::folders::folder_name(dir), "name": crate::folders::artwork_name(dir) })
}

impl CanvasSession {
    /// The artwork was saved into `dir`: a plugin keeping artworks in a folder writes it there
    /// before long (interface 22). Nothing with none on that hook.
    fn folder_saved(&self, dir: &Path, notice: DocumentSaveReceipt) {
        let folders = self.shared.folders.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if let Some(folders) = folders {
            folders.note_saved(dir);
            folders.artwork_saved(self.me.clone(), dir);
        }
        log::trace!(
            "document.save committed storage revision {} / edit receipt {} ({:?}, generated title: {})",
            notice.changes,
            notice.edits,
            notice.scope,
            crate::artwork_title::generated(&notice.name, notice.generated_untitled_name.as_deref()),
        );
        #[cfg(test)]
        committed_notice_tests::before_notification(dir, &notice);
        self.post_plugin_event(crate::plugin_host::PluginEvent::DocumentSave, || notice.fields());
    }

    /// The artwork in `dir` was left, saved: what a plugin's folder waits for goes before long.
    fn folder_left(&self, dir: &Path) {
        let folders = self.shared.folders.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if let Some(folders) = folders {
            folders.artwork_left(dir);
        }
        let document = crate::folders::folder_name(dir);
        self.post_plugin_event(
            crate::plugin_host::PluginEvent::DocumentClose,
            || serde_json::json!({ "document": document }),
        );
    }

    /// Whether its canvas is there to read: made, on a GPU, and not let go.
    pub(crate) fn shows_canvas(&self) -> bool {
        let st = self.shared.lock();
        st.canvas.is_some() && st.gpu.is_some() && !st.closed
    }

    /// Whether its canvas was let go ([`CanvasSession::release_canvas`]).
    pub(crate) fn closed(&self) -> bool {
        self.shared.lock().closed
    }
}

impl CanvasSession {
    /// What a save of the artwork came to, for the storage (see `storage.rs`): failed for want of
    /// room, the storage is full; worked after a save or its time-lapse found it full, there is room
    /// again, and the next time it fills is told again.
    pub(crate) fn note_room(&self, result: &Result<(), MobileError>) {
        use std::sync::atomic::Ordering::Relaxed;
        match result {
            Err(e) if crate::storage::says_full(&e.to_string()) => {
                crate::storage::found_full();
                self.shared.found_full.store(true, Relaxed);
            }
            Ok(()) if self.shared.found_full.swap(false, Relaxed) => crate::storage::room_again(),
            _ => {}
        }
    }
}

impl CanvasSession {
    /// [`CanvasSession::start_autosave`], looking `every` so long, and `again` after that when
    /// something was under way.
    #[cfg(test)]
    pub(crate) fn keep_saved(self: Arc<Self>, dir: String, every: std::time::Duration, again: std::time::Duration) {
        let kept = self.edits();
        self.keep_saved_since(dir, every, again, kept);
    }

    /// [`CanvasSession::keep_saved`], with what is in `dir` as of the artwork's edits `kept`: an
    /// artwork whose last save failed is saved at its next look even before it changes again.
    pub(crate) fn keep_saved_since(
        self: Arc<Self>,
        dir: String,
        every: std::time::Duration,
        again: std::time::Duration,
        kept: u64,
    ) {
        self.keep_saved_since_initial(dir, every, again, kept, false);
    }

    fn keep_saved_since_initial(
        self: Arc<Self>,
        dir: String,
        every: std::time::Duration,
        again: std::time::Duration,
        mut kept: u64,
        first: bool,
    ) {
        let mine = {
            let mut saved = self.shared.saving.lock().unwrap_or_else(|e| e.into_inner());
            saved.autosave = saved.autosave.wrapping_add(1);
            self.shared.nudge.saver_generation(saved.autosave);
            // Never seed a pre-tool durable receipt from an artwork that has no publication.
            // The pre-tool copy, if made while the first complete save waits, remains separate.
            if !saved.published_at(Path::new(&dir)) {
                saved.apart = None;
            } else if saved.apart.is_none() && self.edits() == kept {
                saved.apart = self.shared.lock().apart_from_tool();
            }
            saved.autosave
        };
        let session = Arc::downgrade(&self);
        // open there: nothing from a plugin's folder comes in over it
        crate::folders::opened(Path::new(&dir), Arc::downgrade(&self));
        // (its own handle on the changes: waiting on them keeps nothing else of the session alive)
        let nudge = Arc::clone(&self.shared.nudge);
        let mut seen = nudge.seen();
        // A real edit between the caller's kept receipt and this observed nudge count must not
        // sleep forever; any later change moves the count the worker waits past.
        let initially_dirty = first || self.edits() != kept;
        let started = std::thread::Builder::new().name("autosave".into()).spawn(move || {
            let mut wait = every;
            // The first publication starts at the next idle opportunity, not after a stroke
            // or the ordinary coalescing delay. Subsequent failures use the existing backoff.
            let mut immediately = first;
            // how long it waits for a change before it looks again anyway, while something it
            // couldn't save yet waits (a tool left open): longer each time, none once all is saved
            let mut unsaved = initially_dirty.then_some(std::time::Duration::ZERO);
            // since when there are changes no save has (see `AUTOSAVE_OVERDUE`)
            let mut due: Option<std::time::Instant> = None;
            // the last save had to make its moment, the strokes leaving none
            let mut pressed = false;
            loop {
                // nothing is looked for until something changes (or, the app away, it shows again)
                let Some(now) = nudge.wait_past(mine, seen, unsaved) else { return };
                let woken = now != seen;
                seen = now;
                {
                    let Some(session) = session.upgrade() else { return };
                    if session.shared.saving.lock().unwrap_or_else(|e| e.into_inner()).autosave != mine {
                        return;
                    }
                    if session.shared.lock().hidden {
                        unsaved = None;
                        due = None;
                        continue;
                    }
                }
                // changes come in runs (a stroke after another): saved a little after one, once
                // (a look again after a wait for nothing is made at once); the changes made
                // meanwhile are this look's, not a reason for another after it
                if woken && !immediately {
                    let Some(now) = nudge.saver_delay(mine, wait) else { return };
                    seen = now;
                }
                immediately = false;
                wait = every;
                let Some(session) = session.upgrade() else { return };
                let overdue = |since: std::time::Instant| since.elapsed() >= AUTOSAVE_OVERDUE;
                // drawn on since a save that had to make its moment: a look for one would read the
                // layers ahead for nothing, so none is made until the drawing stops or the next is
                // overdue, which makes its own
                if pressed && due.is_some_and(|since| !overdue(since)) && !session.shared.quiet() {
                    #[cfg(test)]
                    session.shared.counts.saver_at("the drawing to stop, or the next save to be overdue");
                    wait = again;
                    unsaved = Some(again);
                    continue;
                }
                // (in the gap after a stroke: once the frames have laid its end, which reading the
                // layers would otherwise lay at once, touches and frames waiting on it; one long
                // overdue makes its moment, so it doesn't wait for one here)
                if !due.is_some_and(overdue) {
                    #[cfg(test)]
                    session.shared.counts.saver_at("the frames to lay what strokes left");
                    let _ = session.shared.await_frames_laid();
                }
                let mut saved = session.shared.saving.lock().unwrap_or_else(|e| e.into_inner());
                if saved.autosave != mine {
                    return;
                }
                crate::activity::Counts::add(&session.shared.counts.autosave_looks);
                let now = session.edits();
                // A concurrent explicit/background save may already have published these exact
                // edits into this destination. A partial publication is never that receipt.
                if saved.kept_at(Path::new(&dir)) == Some(now) {
                    kept = now;
                    unsaved = None;
                    due = None;
                    continue;
                }
                if now == kept {
                    unsaved = None;
                    due = None;
                    continue;
                }
                // a device lost holds nothing to save: the last save stands, and the autosave waits for
                // the next change, which comes once the artwork is opened again on a new device
                // (see `lost.rs`)
                let lost = || session.shared.lock().lost_device();
                if lost() {
                    unsaved = None;
                    continue;
                }
                // (strokes, which come and go, the save waits for itself, reading ahead meanwhile)
                // a tool open: the artwork as it was before it, once, the tool left open
                if !session.shared.lock().settled() {
                    match session.save_before_tool(&mut saved, &dir) {
                        Ok(true) => {
                            due = None;
                            session.autosave_worked();
                        }
                        Err(e) if !lost() => session.autosave_failed(", a tool open", &e),
                        _ => {}
                    }
                    wait = again;
                    unsaved = Some(unsaved.map_or(again, |w| (w * 2).min(AUTOSAVE_LONGEST)));
                    continue;
                }
                let started = std::time::Instant::now();
                let since = *due.get_or_insert(started);
                let overdue = overdue(since);
                let result = session.save_if_idle_with(&mut saved, &dir, Some(since + AUTOSAVE_OVERDUE));
                #[cfg(test)]
                session.shared.counts.saver_at("the time to pass that it leaves after a look");
                // Only a whole save in this folder can acknowledge edits. A missing
                // receipt follows the same notice and retry path as a failed write.
                let result = result.and_then(|timing| {
                    let Some(took) = timing else { return Ok(None) };
                    let edits = saved
                        .kept_at(Path::new(&dir))
                        .ok_or_else(|| file_error(crate::message!("saving"), std::io::ErrorKind::InvalidData))?;
                    Ok(Some((took, edits)))
                });
                match &result {
                    // (what was painted since its snapshot is unsaved from then)
                    Ok(Some((took, _))) => {
                        pressed = overdue;
                        let snapshot = std::time::Instant::now().checked_sub(took.writing).unwrap_or(started);
                        due = (session.edits_saved() != Some(session.edits())).then_some(snapshot);
                    }
                    // (a touch waited for it in vain, or it failed: none waits again for as long; with
                    // one long stroke all through, none waited, and it is tried again as that ends)
                    Ok(None) if !(overdue && session.shared.moment.kept_a_touch()) => {}
                    _ if overdue => due = Some(std::time::Instant::now()),
                    _ => {}
                }
                // lost during the save: that is what failed it, and it tells of itself
                if result.is_err() && lost() {
                    unsaved = None;
                    continue;
                }
                match result {
                    Ok(Some((took, edits))) => {
                        // Use the revision captured by the successful snapshot, never the
                        // pre-read look. An edit during writing stays scheduled without a frame.
                        kept = edits;
                        session.autosave_worked();
                        unsaved = (session.edits() != kept).then_some(again);
                        // one that slowed the painting, a longer wait before the next
                        wait = autosave_pause(every, took.reading + took.held);
                    }
                    Ok(None) => {
                        wait = again;
                        unsaved = Some(unsaved.map_or(again, |w| (w * 2).min(AUTOSAVE_LONGEST)));
                    }
                    Err(e) => {
                        session.autosave_failed("", &e);
                        // tried again with the next change, or before long; a failing save (the
                        // storage full) reads and encodes as much as one that works, so it is
                        // spaced as one is
                        unsaved = Some(if first && saved.kept_at(Path::new(&dir)).is_none() {
                            AUTOSAVE_FAILED_RETRY
                        } else {
                            AUTOSAVE_LONGEST
                        });
                        wait = autosave_wait(every, started.elapsed());
                    }
                }
            }
        });
        if let Err(e) = started {
            self.autosave_failed(", starting the worker", &file_error(crate::message!("saving"), e));
        }
    }

    // A durable save has worked, including one of the content before a still-open tool.
    // An idle deferral is not recovery; keep a previous undelivered notice for the app to take.
    fn autosave_worked(&self) {
        self.shared.save_failure.lock().unwrap_or_else(|e| e.into_inner()).1 = false;
    }

    // Both save paths report the same failure episode. Only actual successful publication
    // re-arms the notice; a lost device is already reported by its own path.
    fn autosave_failed(&self, context: &str, e: &MobileError) {
        let full = if crate::storage::full() { " (the storage was found full)" } else { "" };
        log::error!("keeping the artwork saved{context}: {e}{full}");
        let mut failure = self.shared.save_failure.lock().unwrap_or_else(|e| e.into_inner());
        if !failure.1 {
            *failure = (Some(e.to_string()), true);
            drop(failure);
            // The desktop's notice is drawn at a frame. Request it only for the newly
            // undelivered episode, without nudging the saver or needing a drawing event.
            self.shared.lock().needs_frame = true;
            self.shared.wake.notify_all();
        }
    }

    /// Saves the artwork into `dir` as it was before the tool still open began (a transform, an
    /// adjustment, text being edited...), which stays open: what was painted before it would go with
    /// the app otherwise, however long the tool is worked in. False if that is what is saved already
    /// (or a save made with the tool open has it, as the app went out of sight), or it can't be now:
    /// the tool's work still being laid, a stroke down, or more changed than may be read at once
    /// (looked at again later).
    fn save_before_tool(&self, saved: &mut Saved, dir: &str) -> Result<bool, MobileError> {
        let dir = Path::new(dir);
        let now = self.shared.lock().apart_from_tool();
        let Some(now) = now else { return Ok(false) };
        if saved.published_at(dir) && saved.apart.as_ref() == Some(&now) {
            return Ok(false);
        }
        let known = saved.known(dir);
        let mut ahead = LayersAhead::new(dir, saved);
        self.read_layers_ahead(&mut ahead, dir, &known)?;
        let (snapshot, edits) = {
            let mut st = self.shared.lock();
            // (ended meanwhile, or changed: the next look's)
            if st.settled() || st.apart_from_tool().as_ref() != Some(&now) {
                return Ok(false);
            }
            let before = Some(now.document.clone());
            (st.save_snapshot(dir, &known, Some(&mut ahead), true, before)?, st.edits())
        };
        let Some(snapshot) = snapshot else { return Ok(false) };
        write_or_keep_changed(self, saved, dir, snapshot, edits, SaveScope::BeforeTool)?;
        saved.apart = Some(now);
        log::info!("autosave: the artwork as it was before the tool open");
        Ok(true)
    }

    /// [`CanvasSession::save_if_idle`] with what the last saves wrote (its lock held). The saving
    /// goes on beside the painting, the canvas held only a moment at a time: the layers that
    /// changed are read ahead (see [`LayersAhead`]) a lot at a time, each lot's copies started in
    /// a short hold and waited for once it is let go, strokes going on meanwhile; then, at a
    /// moment with nothing under way, the snapshot takes the document and those read as they
    /// still are, and starts back the few that changed since. Nothing is waited for under a hold,
    /// however many layers changed. Where its time went; None if no such moment came within
    /// [`SNAPSHOT_WAIT`] (looked for again later), or before `due`, when the save is overdue. Past
    /// it one is made, the next touch waiting until the strokes before it are laid and the snapshot
    /// taken (see [`crate::touch::mail::Moment`]).
    fn save_if_idle_with(
        &self,
        saved: &mut Saved,
        dir: &str,
        due: Option<std::time::Instant>,
    ) -> Result<Option<SaveTook>, MobileError> {
        let overdue = due.is_some_and(|due| due <= std::time::Instant::now());
        let dir = Path::new(dir);
        let known = saved.known(dir);
        let mut ahead = LayersAhead::new(dir, saved);
        if let Some(due) = due.filter(|_| !overdue) {
            ahead.window = ReadWindow::Before(due);
        }
        // with no frame drawn to lay what strokes have left (the studio or the gallery over the
        // canvas), that is laid first, a share at a time: read before it, the layers would be read
        // again after
        if !self.shared.lock().frames_drawn() {
            self.shared.finish_caches();
        }
        // read ahead first, and again only when the snapshot finds more left than it may start
        let mut read = true;
        let mut until = std::time::Instant::now();
        // how long it read ahead, all told (a slow save says where its time went)
        let began = std::time::Instant::now();
        let mut reading = std::time::Duration::ZERO;
        // long overdue: the next touch kept from now (see `crate::touch::mail::Moment`), and once the
        // stroke under way ends, what is left of it laid, so the layers are read with nothing
        // changing them (read beside strokes that never stop, they were read again and again)
        let moment = overdue.then(|| (self.shared.moment.want(), self.shared.beside_makes_way()));
        if moment.is_some() {
            #[cfg(test)]
            self.shared.counts.saver_at("the stroke under way to end");
            let until = std::time::Instant::now() + SNAPSHOT_WAIT;
            while !self.shared.lock().idle() {
                if std::time::Instant::now() >= until {
                    return Ok(None);
                }
                std::thread::sleep(SNAPSHOT_LOOK);
            }
            #[cfg(test)]
            self.shared.counts.saver_at("what the strokes left to be laid");
            self.shared.finish_caches();
        }
        loop {
            // a model's layers are its colour's only while the snapshot is taken: read in its hold
            let flat = self.shared.lock().scene.is_none();
            if read {
                // The pause between attempts may itself have crossed the deadline.
                if ahead.window.expired(std::time::Instant::now()) {
                    break;
                }
                if flat {
                    #[cfg(test)]
                    self.shared.counts.saver_at("the layers that changed to be read");
                    let t = std::time::Instant::now();
                    self.read_layers_ahead(&mut ahead, dir, &known)?;
                    self.read_history_ahead(&mut ahead);
                    if matches!(ahead.window, ReadWindow::Yielded) {
                        break;
                    }
                    reading += t.elapsed();
                }
                read = false;
                #[cfg(test)]
                self.shared.counts.saver_at("the canvas, to see what is under way");
                until = std::time::Instant::now() + SNAPSHOT_WAIT;
            }
            // a moment with nothing under way, and nothing the frames lay a share at a time (which
            // the snapshot's render would lay at once, the frames and touches waiting on it)
            // (a moment made: between two strokes, what is left of the last laid here, beside the frames)
            if self.shared.quiet() || (moment.is_some() && self.shared.lock().idle()) {
                let mut guard = self.shared.lock_laid();
                let st = &mut *guard;
                if st.idle() {
                    // a model saves its colour as the artwork's document
                    let ahead = (flat && st.scene.is_none()).then_some(&mut ahead);
                    let bounded = ahead.is_some();
                    let read_ahead = ahead.as_ref().map_or(0, |a| a.layers.len());
                    let layer_mb = (layer_read_bytes(st.doc.width(), st.doc.height()) >> 20) as u64;
                    let snapped = std::time::Instant::now();
                    match st.with_colour(|st| st.save_snapshot(dir, &known, ahead, bounded, None))? {
                        Some(snapshot) => {
                            let edits = st.edits();
                            let apart = st.apart_from_tool();
                            let held = snapped.elapsed();
                            drop(guard);
                            drop(moment);
                            #[cfg(test)]
                            self.shared.counts.saver_at(WRITING);
                            let t = std::time::Instant::now();
                            write_or_keep_changed(self, saved, dir, snapshot, edits, SaveScope::Complete)?;
                            saved.apart = apart;
                            saved.kept_whole(dir, edits);
                            self.shared.edits_saved.store(edits, std::sync::atomic::Ordering::Relaxed);
                            let took = SaveTook { all: began.elapsed(), reading, held, writing: t.elapsed() };
                            #[cfg(test)]
                            tests_took::note(took);
                            took.tell(read_ahead, read_ahead as u64 * layer_mb);
                            return Ok(Some(took));
                        }
                        // more changed since the look ahead than may come back after the hold
                        None => read = true,
                    }
                }
            }
            #[cfg(test)]
            self.shared.counts.saver_at("a moment between two strokes");
            // A bounded snapshot that needs another pass must also give
            // the worker its overdue turn. Only the idle wait starts afresh.
            let now = std::time::Instant::now();
            if ahead.window.expired(now) || (!read && now >= until) {
                break;
            }
            std::thread::sleep(SNAPSHOT_LOOK);
            #[cfg(test)]
            self.shared.counts.saver_at("the canvas, to see what is under way");
        }
        #[cfg(test)]
        self.shared.counts.saver_at(GAVE_UP);
        Ok(None)
    }

    /// Reads ahead, outside the snapshot's hold (see [`LayersAhead`]), what a save into `dir` would
    /// read: the layers changed, or not in the folder as they are (`known` its layers' hashes),
    /// that weren't read already as they are now; as much at a time as may be on its way back
    /// from the GPU at once, the buffers made first, each lot's copies started in a short hold
    /// and waited for once it is let go. Painting may go on meanwhile: a layer it changes after
    /// it was read is read again by the snapshot (or by the next look ahead).
    pub(crate) fn read_layers_ahead(
        &self,
        ahead: &mut LayersAhead,
        dir: &Path,
        known: &std::collections::HashMap<LayerId, u64>,
    ) -> Result<(), MobileError> {
        // which layer files there are, looked at once outside the holds
        #[cfg(test)]
        self.shared.counts.saver_at(LISTING);
        let there: std::collections::HashSet<LayerId> =
            known.keys().copied().filter(|&id| layer_path(dir, id).exists()).collect();
        #[cfg(test)]
        self.shared.counts.saver_at("the layers that changed to be read");
        // what to read, as the canvas is now
        let (gpu, bytes, ids) = {
            let st = self.shared.lock();
            let (Some(canvas), Some(gpu)) = (st.canvas.as_ref(), st.gpu.as_ref()) else { return Ok(()) };
            let changed = canvas.changed();
            // A live preview is not a physical raw-material receipt. Drop any
            // cached owner read and skip current visible readback for it; the
            // snapshot's independent admission guard also refuses that owner.
            ahead.layers.retain(|&id, _| !canvas.material_projection_held(id));
            let ids: Vec<LayerId> = st
                .doc
                .pixel_layer_ids()
                .filter(|&id| changed.contains(&id) || !there.contains(&id))
                .filter(|&id| !canvas.material_projection_held(id))
                // (one whose file couldn't be read is the snapshot's to see to)
                .filter(|id| !st.unreadable.contains(id))
                .filter(|&id| !ahead.has(id, canvas.id(), canvas.layer_version(id)))
                .collect();
            (gpu.clone(), layer_read_bytes(st.doc.width(), st.doc.height()), ids)
        };
        let per_lot = (read_after_lock() / bytes.max(1)).max(1);
        for lot in ids.chunks(per_lot) {
            // the buffers the lot is copied into made before its hold, and the GPU's work for the
            // frames got through first, the canvas let go (the lot's copies would wait behind it)
            gpu.keep_readbacks(bytes as u64, lot.len());
            if !ahead.await_lot(&self.shared) {
                return Ok(());
            }
            #[cfg(test)]
            let trace;
            let reads = {
                let st = self.shared.lock();
                let Some(canvas) = st.canvas.as_ref() else { return Ok(()) };
                // The lock records its holder before draining queued input. Include that
                // time separately, then restrict the flight counters to this lot.
                #[cfg(test)]
                let probe = menrva_gpu::Queue::read_lot_probe().and_then(|report| {
                    self.shared.holder.taken_ago().map(|prior| (report, prior, std::time::Instant::now()))
                });
                let mut reads = Vec::new();
                for &id in lot {
                    // The material edit may have begun since the first look.
                    if canvas.material_projection_held(id) {
                        ahead.layers.remove(&id);
                        continue;
                    }
                    let (on, version) = (canvas.id(), canvas.layer_version(id));
                    if st.doc.layer(id).is_none() || ahead.has(id, on, version) {
                        continue;
                    }
                    // (one the canvas hasn't made yet, added since its last render, is the snapshot's
                    // to read, after its render)
                    let Ok(read) = canvas.start_reading_layer(&gpu, id) else { continue };
                    reads.push((id, on, version, read));
                }
                #[cfg(test)]
                {
                    trace = probe.map(|(report, prior, began)| (report, prior, began.elapsed()));
                }
                reads
            };
            #[cfg(test)]
            if let Some((report, prior, body)) = trace {
                report(prior, body, lot.len(), reads.len());
            }
            for (id, canvas, version, read) in reads {
                let rgba = read.pixels().map_err(|e| file_error(crate::message!("reading a layer"), e))?;
                let hash = pixels_hash(&rgba);
                let as_there = known.get(&id) == Some(&hash) && there.contains(&id);
                ahead.layers.insert(id, ReadLayer { canvas, version, hash, rgba: (!as_there).then_some(rgba) });
            }
            #[cfg(test)]
            std::thread::sleep(std::time::Duration::from_millis(TESTS_READ_AHEAD_PAUSE.get()));
        }
        // a buffer for the snapshot's read of the layer painted on meanwhile, likewise
        gpu.keep_readbacks(bytes as u64, 1);
        Ok(())
    }

    /// Reads ahead too what is new of the undo history since the last save, the steps nearest to now
    /// first, a lot at a time as the layers are. One that can't be read is the snapshot's to see to.
    fn read_history_ahead(&self, ahead: &mut LayersAhead) {
        // (more than a history's steps and layers come to, should each lot find something new)
        const LOTS_MOST: usize = 256;
        for _ in 0..LOTS_MOST {
            if !ahead.await_lot(&self.shared) {
                return;
            }
            let started =
                self.shared.lock().start_history_ahead(&ahead.history, HISTORY_LOT.min(read_after_lock() as u64));
            let read = started.and_then(|lot| {
                let more = !lot.is_empty();
                ahead.history.take(lot).map(|()| more)
            });
            match read {
                Ok(true) => {}
                Ok(false) => return,
                Err(e) => {
                    log::warn!("reading the undo history ahead: {e}");
                    return;
                }
            }
        }
    }
}

/// How much of the undo history is on its way back from the GPU at once as it is read ahead.
const HISTORY_LOT: u64 = 64 << 20;

#[cfg(test)]
std::thread_local! {
    /// The tests' pause after each lot read ahead on this thread (ms), so painting goes on
    /// between lots.
    pub(crate) static TESTS_READ_AHEAD_PAUSE: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// A save this long is told in the log, with where its time went; at most once each
/// [`SLOW_SAVE_TOLD_EVERY`].
const SLOW_SAVE: std::time::Duration = std::time::Duration::from_secs(2);
const SLOW_SAVE_TOLD_EVERY: std::time::Duration = std::time::Duration::from_secs(60);

/// Where a save's time went: all told, reading the layers ahead (the canvas held only a moment at a
/// time), the snapshot (the canvas held all through), and writing the files.
#[derive(Clone, Copy, Debug)]
pub(crate) struct SaveTook {
    pub(crate) all: std::time::Duration,
    pub(crate) reading: std::time::Duration,
    pub(crate) held: std::time::Duration,
    pub(crate) writing: std::time::Duration,
}

impl SaveTook {
    /// The line telling a slow save, `layers` of `mb` MB read ahead; none for one not slow.
    pub(crate) fn line(&self, layers: usize, mb: u64) -> Option<String> {
        let ms = |d: std::time::Duration| d.as_millis();
        (self.all >= SLOW_SAVE).then(|| {
            format!(
                "a save took {} ms: {layers} layers read ahead ({mb} MB) in {} ms, the canvas held {} ms for the \
                 snapshot, the files written in {} ms, the rest waiting for a moment with nothing under way",
                ms(self.all),
                ms(self.reading),
                ms(self.held),
                ms(self.writing)
            )
        })
    }

    /// Logs a slow save (see [`SLOW_SAVE`]), at most once each [`SLOW_SAVE_TOLD_EVERY`].
    fn tell(&self, layers: usize, mb: u64) {
        static TOLD: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
        let Some(line) = self.line(layers, mb) else { return };
        let mut told = TOLD.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if told.is_some_and(|t| t.elapsed() < SLOW_SAVE_TOLD_EVERY) {
            return;
        }
        *told = Some(std::time::Instant::now());
        log::info!("{line}");
    }
}

/// What the autosave is at while it writes a save, looks which files are there, and gives a look up
/// (see [`crate::activity::Counts::saver_at`]).
#[cfg(test)]
pub(crate) const WRITING: &str = "its files to be written";
#[cfg(test)]
pub(crate) const LISTING: &str = "its folder to be looked at";
#[cfg(test)]
pub(crate) const GAVE_UP: &str = "the look given up";

/// Where this thread's last autosave's time went, and how much of its hold of the canvas was the
/// undo history's, for the tests that measure it.
#[cfg(test)]
pub(crate) mod tests_took {
    use std::cell::Cell;
    use std::time::Duration;

    use super::SaveTook;

    thread_local! {
        static TOOK: Cell<Option<SaveTook>> = const { Cell::new(None) };
        static HISTORY: Cell<Duration> = const { Cell::new(Duration::ZERO) };
        static HISTORY_STARTED: Cell<usize> = const { Cell::new(0) };
    }

    pub(crate) fn start() {
        TOOK.set(None);
        HISTORY.set(Duration::ZERO);
        HISTORY_STARTED.set(0);
    }

    pub(super) fn note(took: SaveTook) {
        TOOK.set(Some(took));
    }

    pub(super) fn note_history(held: Duration) {
        HISTORY.set(HISTORY.get() + held);
    }

    /// So many of the history's pieces started back in the hold.
    pub(super) fn note_history_started(pieces: usize) {
        HISTORY_STARTED.set(HISTORY_STARTED.get() + pieces);
    }

    pub(crate) fn history_started() -> usize {
        HISTORY_STARTED.get()
    }

    pub(crate) fn took() -> (Option<SaveTook>, Duration) {
        (TOOK.get(), HISTORY.get())
    }
}

/// The bytes a layer of a `width` x `height` canvas takes on its way back from the GPU (its rows
/// padded as a copy to a buffer has them).
fn layer_read_bytes(width: u32, height: u32) -> usize {
    (width as usize * 4).div_ceil(256) * 256 * height as usize
}

/// Writes the undo history `captured` with a save into `dir`, named by `save`: `layers` and `planes`
/// are the pixels the save writes of the document's layers and of the planes of their stores.
fn keep_history(
    captured: history_file::Capture,
    dir: &Path,
    save: &str,
    document: &Document,
    saved: &Saved,
    layers: &[(LayerId, u64, Vec<u8>)],
    planes: &std::collections::HashMap<LayerId, Vec<Vec<u8>>>,
) -> Result<history_file::Written, history_file::WriteFailure> {
    use std::borrow::Cow;
    let here = |id: LayerId| layers.iter().find(|(layer, ..)| *layer == id);
    let opened = captured.hashes();
    let hash = |id: LayerId| {
        let before = || saved.layers.get(&id).or_else(|| opened.get(&id)).copied();
        here(id).map(|(_, hash, _)| *hash).or_else(before)
    };
    let hashes = document.pixel_layer_ids().filter_map(|id| Some((id, hash(id)?))).collect();
    let stores = captured.planes();
    let (w, h) = (document.width(), document.height());
    let pixels = |id: LayerId| -> Option<Cow<'_, [u8]>> {
        if let Some((.., rgba)) = here(id) {
            return Some(Cow::Borrowed(rgba.as_slice()));
        }
        if let Some((layer, at)) = stores.get(&id) {
            return planes.get(layer)?.get(*at).map(|p| Cow::Borrowed(p.as_slice()));
        }
        // not changed since a save before: as its file there has it
        let hash = hash(id)?;
        let file = fs::read(layer_path(dir, id)).ok()?;
        layer_png(&file, w, h).ok().filter(|rgba| pixels_hash(rgba) == hash).map(Cow::Owned)
    };
    captured.write(dir, save, &history_file::Beside { doc: document, hashes, layer: &pixels })
}

/// The cached identity potentially invalidated by placing a staged file. The layer's
/// material store is admitted using its layer pixel receipt too, so a published store
/// requires the same invalidation if publication subsequently fails.
#[derive(Clone, Copy)]
enum StagedHashOwner {
    Layer(LayerId),
    LayerData(LayerId),
    Reference,
    MoreReference(usize),
    /// Content-addressed Board companion, never replace a foreign file.
    Board(u64),
}

impl StagedHashOwner {
    fn invalidate(self, saved: &mut Saved) {
        match self {
            Self::Layer(id) => {
                saved.layers.remove(&id);
            }
            Self::LayerData(id) => {
                saved.layer_data.remove(&id);
            }
            Self::Reference => saved.reference_picture = None,
            Self::MoreReference(i) => {
                if let Some(hash) = saved.more_pictures.get_mut(i) {
                    *hash = None;
                }
            }
            Self::Board(_) => {} // the live Board owner is not released on failed save
        }
    }
}

/// One staged publication, with the exact hash/cache owner (if any).
struct StagedFile {
    tmp: StagedTemp,
    to: PathBuf,
    owner: Option<StagedHashOwner>,
}

fn invalidate_published_hashes(saved: &mut Saved, published: impl IntoIterator<Item = Option<StagedHashOwner>>) {
    for owner in published.into_iter().flatten() {
        owner.invalidate(saved);
    }
}

#[cfg(test)]
mod staged_hash_tests {
    use super::*;

    #[test]
    fn only_exact_published_cache_owners_are_invalidated() {
        let a = LayerId(7);
        let b = LayerId(9);
        let mut saved = Saved {
            layers: [(a, 10), (b, 11)].into(),
            layer_data: [(a, 12), (b, 13)].into(),
            reference_picture: Some(14),
            more_pictures: vec![Some(15), Some(16), Some(17)],
            sets: [((0, 0, a), 18), ((0, 1, a), 19)].into(),
            ..Saved::default()
        };
        let sets = saved.sets.clone();
        let staged = [
            Some(StagedHashOwner::Layer(a)),
            Some(StagedHashOwner::MoreReference(72)), // no cached slot
            None,                                     // e.g. a thumbnail
            Some(StagedHashOwner::LayerData(a)),
            Some(StagedHashOwner::Reference),
            Some(StagedHashOwner::MoreReference(1)),
            Some(StagedHashOwner::Layer(b)), // a later, unpublished owner
        ];
        invalidate_published_hashes(&mut saved, staged[..0].iter().copied());
        assert_eq!(saved.layers.len(), 2);
        invalidate_published_hashes(&mut saved, staged[..3].iter().copied());
        assert_eq!(saved.layers, std::collections::HashMap::from([(b, 11)]));
        assert_eq!(saved.layer_data, std::collections::HashMap::from([(a, 12), (b, 13)]));
        assert_eq!(saved.reference_picture, Some(14));
        assert_eq!(saved.more_pictures, [Some(15), Some(16), Some(17)]);
        assert_eq!(saved.sets, sets);
        invalidate_published_hashes(&mut saved, staged[..6].iter().copied());
        assert_eq!(saved.layers, std::collections::HashMap::from([(b, 11)]));
        assert_eq!(saved.layer_data, std::collections::HashMap::from([(b, 13)]));
        assert_eq!(saved.reference_picture, None);
        assert_eq!(saved.more_pictures, [Some(15), None, Some(17)]);
        assert_eq!(saved.sets, sets);
    }
}

/// Writes a save into `dir` (made if missing): the layers that changed since the last save there,
/// the thumbnail and the document.
fn write_artwork(
    saved: &mut Saved,
    dir: &Path,
    snapshot: SaveSnapshot,
    pictures: &mut Vec<(u64, crate::board::Held, crate::storage::OwnedPath)>,
) -> Result<(), MobileError> {
    let SaveSnapshot {
        mut file,
        mut layers,
        reading,
        files,
        composite,
        unshown,
        model,
        gpu,
        reference_picture,
        more_pictures,
        keep_reference_picture,
        keep_more_pictures,
        board,
        plugin_data,
        layer_data,
        stores,
        stores_kept,
        store_files,
        history,
        ..
    } = snapshot;
    // what was still on its way back: those unchanged since the last save there are let go
    for (id, read) in reading {
        let rgba = read.pixels().map_err(|e| file_error(crate::message!("reading a layer"), e))?;
        let hash = pixels_hash(&rgba);
        let there = saved.dir == dir && saved.layers.get(&id) == Some(&hash) && layer_path(dir, id).exists();
        if !there {
            layers.push((id, hash, rgba));
        }
    }
    let composite = composite
        .map(menrva_gpu::PendingThumbnail::pixels)
        .transpose()
        .map_err(|e| file_error(crate::message!("reading the picture"), e))?;
    // a device lost meanwhile read back nothing true: the last save is kept as it is
    if gpu.as_ref().is_some_and(menrva_gpu::Gpu::is_lost) {
        return Err(file_error(crate::message!("reading the layers"), crate::tr("the graphics device was lost")));
    }
    if saved.dir != dir {
        saved.dir = dir.to_path_buf();
        saved.layers.clear();
        saved.sets.clear();
        saved.surface_maps.clear();
        saved.reference_picture = None;
        saved.more_pictures.clear();
        saved.layer_data.clear();
        saved.history = HistoryFiles::default();
        saved.files_opened = None;
    }
    let (w, h) = (file.document.width(), file.document.height());
    // (what it writes beside isn't taken for a save cut short meanwhile)
    let _saving = SavingInto::begin(dir);
    fs::create_dir_all(dir.join("layers")).map_err(|e| file_error(crate::message!("making the folder"), e))?;
    let first_save = new_save_ordinal(dir).map_err(|e| file_error(crate::message!("saving"), e))?;
    let first_ordinal = first_save.unwrap_or(0);
    // An unavailable reference from an existing original is not an
    // explicit absent slot in a new first-save generation either.
    if first_save.is_some() && (keep_reference_picture || keep_more_pictures.iter().any(|keep| *keep)) {
        return Err(file_error(
            crate::message!("writing the reference picture"),
            crate::tr("This file could not be read."),
        ));
    }
    // Everything new is written beside its place first and only then put in place, the document
    // last: a save cut short while writing (the slow part) leaves the last one as it was. Written
    // in place one by one, a save after a crop cut short left layers of the new size beside a
    // document of the old, which the next open would drop. A first save cut short once its
    // document is written is put in place when the gallery next looks (see `finish_first_save`).
    let mut staged: Vec<StagedFile> = Vec::new();
    let mut new_board: std::collections::HashMap<u64, (crate::board::Held, Arc<Vec<u8>>)> =
        std::collections::HashMap::new();
    let mut retained_board = Vec::new();
    let board_error = |e| file_error(crate::message!("writing a reference picture"), e);
    let stage = |result: Result<StagedTemp, MobileError>, to: PathBuf, owner, staged: &mut Vec<StagedFile>| {
        let staged = result.map(|tmp| staged.push(StagedFile { tmp, to, owner }));
        cut_short::step();
        staged
    };
    let layer_owner = |id| Some(StagedHashOwner::Layer(id));
    let busy = matches!(history, Captured::Busy);
    let mut kept = None;
    // the planes of the stores read for this save, for the undo history's to be told apart from
    let mut planes_read: std::collections::HashMap<LayerId, Vec<Vec<u8>>> = std::collections::HashMap::new();
    // the layers whose stores are in the folder once this save is in place
    let mut stored = stores_kept;
    let written = (|| {
        // only those not already there as they are, encoded and written side by side, each
        // layer's PNG made in memory before it is written, and each read back and checked
        // against its pixels' hash before the save puts any in place. The readback hashes
        // rows directly (no canvas-sized expanded RGBA allocation). Retain the previous
        // conservative parallel budget: packed input and encoder buffers may still be large.
        let each = w as usize * h as usize * 4 * 2;
        let results = menrva_engine::par::side_by_side_within(&layers, each, |(id, hash, rgba)| {
            stage_beside(&layer_path(dir, *id), first_ordinal, |p, out| {
                let bytes = layer_file_bytes(w, h, rgba)?;
                out.write_all(&bytes).map_err(|e| file_error(crate::message!("writing a layer"), e))?;
                check_layer_after_write(p, w, h, *hash)
            })
        });
        // every one written kept track of, so a failure among them leaves none of them beside
        let mut failed = None;
        for ((id, _, _), result) in layers.iter().zip(results) {
            let result =
                result.unwrap_or_else(|| Err(file_error(crate::message!("writing a layer"), crate::tr("it stopped"))));
            if let Err(e) = stage(result, layer_path(dir, *id), layer_owner(*id), &mut staged) {
                failed.get_or_insert(e);
            }
        }
        if let Some(e) = failed {
            return Err(e);
        }
        // and each one's thumbnail beside it, for the Layers panel as it next opens: one that
        // can't be made is no reason to lose the save, but no older one stays to show instead
        let masks: Vec<LayerId> =
            file.document.layers().iter().filter(|l| l.kind == LayerKind::Mask).map(|l| l.id).collect();
        let thumbnails = menrva_engine::par::side_by_side_within(&layers, each / 8, |(id, _, rgba)| {
            let (tw, th, small) = layer_thumbnail_of(rgba, w, h, masks.contains(id), LAYER_THUMBNAIL_SIDE);
            stage_beside(&layer_thumbnail_path(dir, *id), first_ordinal, |_, out| {
                write_staged_png(out, tw, th, &small, &[])
            })
        });
        for ((id, _, _), result) in layers.iter().zip(thumbnails) {
            let to = layer_thumbnail_path(dir, *id);
            match result {
                Some(Ok(tmp)) => staged.push(StagedFile { tmp, to, owner: None }),
                _ => {
                    log::warn!("layer {id:?}'s thumbnail wasn't kept");
                    let _ = fs::remove_file(to);
                }
            }
        }
        for (id, bytes) in &files {
            let to = layer_path(dir, *id);
            stage(
                stage_beside(&to, first_ordinal, |_, out| {
                    out.write_all(bytes).map_err(|e| file_error(crate::message!("writing a layer"), e))
                }),
                to,
                layer_owner(*id),
                &mut staged,
            )?;
        }
        if let Some(model) = model.as_ref() {
            crate::scene3d::write_model(&mut saved.sets, &mut saved.surface_maps, dir, model)?;
        }
        // a model's thumbnail is the model as last shown
        let thumb = dir.join("thumbnail.png");
        if let Some((pw, ph, rgba)) = model.and_then(|m| m.picture) {
            let (tw, th, small) = thumbnail(&rgba, pw, ph, THUMBNAIL_SIDE);
            stage(
                stage_beside(&thumb, first_ordinal, |_, out| write_staged_png(out, tw, th, &small, &[])),
                thumb,
                None,
                &mut staged,
            )?;
        } else if let Some((tw, th, small)) =
            composite.map(|t| (t.width, t.height, straight_alpha(&t.rgba))).or(unshown)
        {
            // turned as the gallery shows it
            let (tw, th, mut small) = turned(tw, th, small, file.turns.unwrap_or(0));
            // the gallery shows it in the artwork's colours (a CMYK canvas's: as its press prints them)
            if let Some(table) = proof_table(&file.document) {
                table.apply_rgba(&mut small, false);
            }
            let icc = file.document.picture_icc();
            stage(
                stage_beside(&thumb, first_ordinal, |_, out| write_staged_png(out, tw, th, &small, &icc)),
                thumb,
                None,
                &mut staged,
            )?;
        }
        // the Reference window's picture, unless the folder has it already
        let picture_path = dir.join(crate::reference_window::REFERENCE_PICTURE);
        if let Some(png) = reference_picture.as_deref()
            && (saved.reference_picture != Some(pixels_hash(png)) || !picture_path.exists())
        {
            let written = stage_beside(&picture_path, first_ordinal, |_, out| {
                out.write_all(png).map_err(|e| file_error(crate::message!("writing the reference picture"), e))
            });
            stage(written, picture_path, Some(StagedHashOwner::Reference), &mut staged)?;
        }
        // those of the windows opened besides it likewise
        for (i, png) in more_pictures.iter().enumerate() {
            let path = dir.join(crate::reference_window::more_picture(i));
            let Some(png) = png.as_deref() else { continue };
            if saved.more_pictures.get(i).copied().flatten() == Some(pixels_hash(png)) && path.exists() {
                continue;
            }
            let written = stage_beside(&path, first_ordinal, |_, out| {
                out.write_all(png).map_err(|e| file_error(crate::message!("writing a reference picture"), e))
            });
            stage(written, path, Some(StagedHashOwner::MoreReference(i)), &mut staged)?;
        }
        // Board names identify encoded content, not authority to discard
        // a newly imported source. Keep existing same-folder legacy File
        // salvage unchanged; memory and Save As have a separate source.
        for (file, held) in &board {
            let path = crate::board::picture_path(dir, *file);
            let bytes = match held {
                crate::board::Held::Bytes(bytes) => Arc::clone(bytes),
                crate::board::Held::File(from) if from == &path => continue,
                crate::board::Held::File(from) => {
                    let before = fs::symlink_metadata(from).map_err(board_error)?;
                    Arc::new(
                        native_backup::read_exact_file(from, before.len())
                            .map_err(std::io::Error::other)
                            .map_err(board_error)?,
                    )
                }
            };
            if pixels_hash(bytes.as_slice()) != *file {
                return Err(board_error(std::io::Error::other("board picture source does not match its saved name"))); // i18n: literal — internal custody diagnostic
            }
            match fs::symlink_metadata(&path) {
                Ok(_) => {
                    let owner = native_backup::verify_named_board_bytes(&path, bytes.as_slice())
                        .map_err(std::io::Error::other)
                        .map_err(board_error)?;
                    pictures.push((*file, held.clone(), owner));
                    continue;
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(board_error(e)),
            }
            let written =
                stage_beside(&path, first_ordinal, |_, out| out.write_all(bytes.as_slice()).map_err(board_error));
            stage(written, path, Some(StagedHashOwner::Board(*file)), &mut staged)?;
            new_board.insert(*file, (held.clone(), bytes));
        }
        // plugins' layers' data, each whole, unless its file there has it already
        for (id, data) in &layer_data {
            let path = layer_data_path(dir, *id);
            if saved.layer_data.get(id) == Some(&pixels_hash(data)) && path.exists() {
                continue;
            }
            let written = stage_beside(&path, first_ordinal, |_, out| {
                out.write_all(data.as_slice())
                    .map_err(|e| file_error(crate::message!("writing a layer's plugin data"), e))
            });
            stage(written, path, Some(StagedHashOwner::LayerData(*id)), &mut staged)?;
        }
        // the layers' stores, each whole with the hash of its layer's pixels as saved now (one whose
        // layer's isn't known can't be told from a stale one when opened, so it isn't saved)
        for (id, kind, binding, reads) in stores {
            let layer_hash =
                layers.iter().find(|(l, ..)| *l == id).map(|(_, h, _)| *h).or(saved.layers.get(&id).copied());
            let Some(layer_hash) = layer_hash else {
                if menrva_gpu::is_material_kind(kind) {
                    return Err(file_error(
                        crate::message!("saving a layer's store"),
                        "missing material owner pixel receipt",
                    ));
                }
                continue;
            };
            let planes = reads
                .into_iter()
                .map(|r| r.pixels().map_err(|e| file_error(crate::message!("reading a layer's store"), e)))
                .collect::<Result<Vec<_>, _>>()?;
            let bytes = if let Some(binding) = binding.as_ref() {
                if kind != menrva_gpu::STORE_OIL_BOUND {
                    return Err(file_error(crate::message!("saving a layer's store"), "unexpected material binding"));
                }
                crate::layer_store::encode_bound(id, (w, h), layer_hash, &planes, binding)?
            } else {
                crate::layer_store::encode(kind, (w, h), layer_hash, &planes)?
            };
            if matches!(history, Captured::Kept(_)) {
                planes_read.insert(id, planes);
            }
            let path = crate::layer_store::store_path(dir, id);
            let written = stage_beside(&path, first_ordinal, |_, out| {
                out.write_all(&bytes).map_err(|e| file_error(crate::message!("writing a layer's store"), e))
            });
            stage(written, path, layer_owner(id), &mut staged)?;
            stored.push(id);
        }
        for (id, bytes) in &store_files {
            let path = crate::layer_store::store_path(dir, *id);
            let written = stage_beside(&path, first_ordinal, |_, out| {
                out.write_all(bytes).map_err(|e| file_error(crate::message!("writing a layer's store"), e))
            });
            stage(written, path, layer_owner(*id), &mut staged)?;
            stored.push(*id);
        }
        // a plugin's artwork's own data, whole, before the document that names its kind
        if let Some(data) = plugin_data.as_deref() {
            let path = dir.join(PLUGIN_DATA);
            let written = stage_beside(&path, first_ordinal, |_, out| {
                out.write_all(data).map_err(|e| file_error(crate::message!("writing the plugin's artwork"), e))
            });
            stage(written, path, None, &mut staged)?;
        }
        // Each layer's admitted off-canvas paint. A confirmed empty
        // tile set is distinct from any failed hash or encoded read.
        for layer in file.document.layers() {
            if let Some(paint) = &layer.outside {
                let Some(hash) =
                    paint.hash(pixels_hash).map_err(|e| file_error(crate::message!("writing off-canvas paint"), e))?
                else {
                    continue;
                };
                let path = outside_path(dir, layer.id, hash);
                if !path.is_file() {
                    let bytes =
                        paint.encode().map_err(|e| file_error(crate::message!("writing off-canvas paint"), e))?;
                    let written = stage_beside(&path, first_ordinal, |_, out| {
                        out.write_all(&bytes).map_err(|e| file_error(crate::message!("writing off-canvas paint"), e))
                    });
                    stage(written, path, None, &mut staged)?;
                }
                file.outside.push((layer.id, hash));
            }
        }
        if let Some(first) = first_save {
            file.first_save_references = Some(
                first_save_reference_inventory(dir, first, &reference_picture, &more_pictures, &staged)
                    .map_err(|e| file_error(crate::message!("writing the reference picture"), e))?,
            );
        }
        let doc = dir.join("artwork.json");
        let write_document = |file: &ArtworkFile| {
            stage_beside(&doc, first_ordinal, |_, file_out| {
                let mut out = std::io::BufWriter::new(file_out);
                serde_json::to_writer(&mut out, file)
                    .map_err(|e| file_error(crate::message!("writing the artwork"), e))?;
                out.flush().map_err(|e| file_error(crate::message!("writing the artwork"), e))
            })
        };
        // the undo history after the art, with the room that leaves, and before the artwork's file,
        // which names it: one that can't be written leaves the artwork saved without it
        if let Captured::Kept(history) = history {
            let save = crate::gallery::fresh_name();
            match keep_history(*history, dir, &save, &file.document, saved, &layers, &planes_read) {
                Ok(written) => {
                    kept = Some(written);
                    file.undo_history = Some(save);
                }
                Err(history_file::WriteFailure::Custody(e)) => return Err(e),
                Err(history_file::WriteFailure::Optional(e)) => {
                    log::warn!("saving without undo history: {e}");
                    if crate::storage::says_full(&e.to_string()) {
                        saved.history.found_full();
                    }
                }
            }
        }
        let mut document = write_document(&file);
        // (the history took the last of the room: without it)
        if document.is_err()
            && let Some(written) = kept.take()
        {
            written.take_back()?;
            saved.history.found_full();
            file.undo_history = None;
            document = write_document(&file);
        }
        stage(document, doc, None, &mut staged)
    })();
    // on the disk before any takes its place: the machine stopping just after (the battery, a power
    // cut) could otherwise leave the new names on files never written, the last save gone with them
    let written = written.and_then(|()| {
        #[cfg(test)]
        artwork_stage_tests::before_flush(&staged);
        staged.iter().try_for_each(|file| file.tmp.flush())?;
        // The document cannot publish names whose new files were substituted
        // after the history was written. Fail before ANY artwork renames.
        if let Some(history) = &kept {
            history.verify()?;
        }
        // A replacement observed while other members were flushing, or
        // while history was being checked, is not an admitted staged file.
        staged.iter().try_for_each(|file| file.tmp.verify())?;
        for (_, _, owner) in pictures.iter() {
            owner.verify().map_err(board_error)?;
        }
        // Refuse a destination that appeared during encoding/flush before
        // ANY artwork member takes its place. The actual publication below
        // is also no-clobber, for a still-later arrival.
        for staged in &staged {
            if let Some(StagedHashOwner::Board(id)) = staged.owner {
                match fs::symlink_metadata(&staged.to) {
                    Ok(_) => {
                        let (_, bytes) = new_board
                            .get(&id)
                            .ok_or_else(|| board_error(std::io::Error::other("staged board source missing")))?; // i18n: literal — internal custody diagnostic
                        native_backup::verify_named_board_bytes(&staged.to, bytes.as_slice())
                            .map_err(std::io::Error::other)
                            .map_err(board_error)?;
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                    Err(e) => return Err(board_error(e)),
                }
            }
        }
        Ok(())
    });
    // In place, in the order written (the document last). An OS rename failure can
    // leave a successfully published prefix even though the whole save has failed.
    let mut published = 0;
    let placed = written.and_then(|()| {
        staged.iter().try_for_each(|file| {
            file.tmp.verify()?;
            if let Some(StagedHashOwner::Board(id)) = file.owner {
                // An immutable name may be adopted only if the actual
                // bytes match; otherwise no replacement is permitted.
                if let Some(retained) =
                    crate::gallery::publish_first_save_member(&file.tmp.path, &file.to, false).map_err(board_error)?
                {
                    retained_board.push(retained);
                }
                published += 1;
                let (source, bytes) = new_board
                    .remove(&id)
                    .ok_or_else(|| board_error(std::io::Error::other("staged board source missing")))?; // i18n: literal — internal custody diagnostic
                let owner = native_backup::verify_named_board_bytes(&file.to, bytes.as_slice())
                    .map_err(std::io::Error::other)
                    .map_err(board_error)?;
                pictures.push((id, source, owner));
            } else {
                if file.to.file_name() == Some(std::ffi::OsStr::new("artwork.json")) && file.to.parent() == Some(dir) {
                    for (_, _, owner) in pictures.iter() {
                        owner.verify().map_err(board_error)?;
                    }
                    for retained in &retained_board {
                        retained.verify().map_err(board_error)?;
                    }
                }
                fs::rename(&file.tmp.path, &file.to).map_err(|e| file_error(crate::message!("saving"), e))?;
                published += 1;
            }
            cut_short::step();
            Ok(())
        })
    });
    if let Err(e) = placed {
        // A stale hash would let a retry skip a layer undone to its old bytes even
        // though its disk file now holds the failed snapshot's new bytes. Forget
        // only owners whose exact destination the OS reported successfully renamed.
        invalidate_published_hashes(saved, staged.iter().take(published).map(|file| file.owner));
        for file in staged.into_iter().skip(published) {
            file.tmp.release();
        }
        if let Some(written) = kept
            && let Err(cleanup) = written.take_back()
        {
            log::warn!("leaving changed history path alone: {cleanup}");
        }
        return Err(e);
    }
    for retained in retained_board {
        retained.release_after_publication();
    }
    // an artwork's folder now, no longer a new canvas's (see `gallery::UNSAVED`)
    crate::gallery::artwork_made(dir);
    for (id, hash, _) in &layers {
        saved.layers.insert(*id, *hash);
    }
    for (id, data) in &layer_data {
        saved.layer_data.insert(*id, pixels_hash(data));
    }
    // the undo history's files no longer part of it go once the document that names it is in place
    let placed = match kept {
        Some(written) => history_file::Placed::Written(Box::new(written)),
        None if busy => history_file::Placed::Busy,
        None => history_file::Placed::None,
    };
    history_file::settle(dir, &mut saved.history, placed);
    // a picture taken away goes once the document without it is in place
    saved.reference_picture = reference_picture.as_deref().map(|png| pixels_hash(png));
    if reference_picture.is_none() && !keep_reference_picture {
        let _ = fs::remove_file(dir.join(crate::reference_window::REFERENCE_PICTURE));
    }
    saved.more_pictures = more_pictures.iter().map(|png| png.as_deref().map(|png| pixels_hash(png))).collect();
    // The total includes the primary; only seven additional files belong to this artwork schema.
    for i in 0..crate::reference_window::MOST_REFERENCE_WINDOWS - 1 {
        if more_pictures.get(i).is_none_or(Option::is_none) && !keep_more_pictures.get(i).copied().unwrap_or(false) {
            let _ = fs::remove_file(dir.join(crate::reference_window::more_picture(i)));
        }
    }
    for (id, _) in &files {
        // its pixels' hash isn't known: the next save writes it again
        saved.layers.remove(id);
    }
    // layer files the document no longer has, now that the document saying so is in place.
    // A numeric temporary left by another attempt is not ours to remove from its name alone.
    saved.layers.retain(|id, _| file.document.layer(*id).is_some());
    saved.layer_data.retain(|id, _| file.document.layer(*id).is_some());
    if let Ok(entries) = fs::read_dir(dir.join("layers")) {
        // A plugin's original data remains even when its read refused.
        // A metadata refusal is not proof its current spelling is absent;
        // in that case keep both candidate names. Only an admitted layer
        // and a successful presence check authorize obsolete-name pruning.
        let admitted: std::collections::HashSet<_> = layer_data.iter().map(|(id, _)| *id).collect();
        let plugins = file.document.layers().iter().filter(|l| l.plugin.is_some()).flat_map(|l| {
            let current = layer_data_path(dir, l.id);
            let legacy = old_layer_data_path(dir, l.id);
            let keep = match current_layer_data_present(&current) {
                Ok(true) if admitted.contains(&l.id) => [Some(current), None],
                Ok(false) if admitted.contains(&l.id) => [Some(legacy), None],
                _ => [Some(current), Some(legacy)],
            };
            keep.into_iter().flatten()
        });
        // (and a layer's store while it has one)
        let stores = stored.iter().map(|id| crate::layer_store::store_path(dir, *id));
        // (and its thumbnail)
        let thumbnails = file.document.layer_ids().map(|id| layer_thumbnail_path(dir, id));
        let keep: Vec<PathBuf> = file
            .document
            .layer_ids()
            .map(|id| layer_path(dir, id))
            .chain(plugins)
            .chain(stores)
            .chain(thumbnails)
            .chain(file.outside.iter().map(|&(id, hash)| outside_path(dir, id, hash)))
            .chain(board.iter().map(|(file, _)| crate::board::picture_path(dir, *file)))
            .collect();
        for entry in entries.flatten() {
            let path = entry.path();
            if path.file_name().and_then(|name| name.to_str()).and_then(staged_for).is_some() {
                continue;
            }
            if !keep.contains(&path) {
                let _ = fs::remove_file(path);
            }
        }
    }
    Ok(())
}

#[uniffi::export]
impl CanvasSession {
    /// A new artwork `width` × `height` at `dpi`, its background colour (sRGB 0..1, three values)
    /// and whether it shows, and its name: a custom canvas.
    #[uniffi::constructor]
    pub fn new_custom(
        width: u32,
        height: u32,
        dpi: f32,
        background: Vec<f32>,
        background_visible: bool,
        name: String,
    ) -> Arc<CanvasSession> {
        let (name, generated) = crate::artwork_title::normalized(&name, crate::DEFAULT_NAME);
        custom_canvas_with_title(width, height, dpi, background, background_visible, name, generated)
    }

    /// New unnamed artwork from a preset. Keep the creation-language raw name for exports but
    /// display the generated title in the current language thereafter.
    #[uniffi::constructor]
    pub fn new_custom_untitled(
        width: u32,
        height: u32,
        dpi: f32,
        background: Vec<f32>,
        background_visible: bool,
    ) -> Arc<CanvasSession> {
        custom_canvas_with_title(
            width,
            height,
            dpi,
            background,
            background_visible,
            crate::tr(crate::DEFAULT_NAME).to_owned(),
            true,
        )
    }

    /// A new artwork the size of `image` (straight RGBA8), the picture as its one layer; scaled
    /// down to fit if it is larger than a canvas may be here.
    #[uniffi::constructor]
    pub fn from_image(image: crate::layers::ThumbnailImage, name: String) -> Arc<CanvasSession> {
        let (name, generated) = crate::artwork_title::normalized(&name, crate::DEFAULT_NAME);
        picture_with_title(image, name, generated)
    }

    /// A genuinely unnamed picture (for instance, from the clipboard). No filename is inferred.
    #[uniffi::constructor]
    pub fn from_image_untitled(image: crate::layers::ThumbnailImage) -> Arc<CanvasSession> {
        picture_with_title(image, crate::tr(crate::DEFAULT_NAME).to_owned(), true)
    }

    /// Opens an artwork saved with [`CanvasSession::save`].
    #[uniffi::constructor]
    pub fn open(dir: String) -> Result<Arc<CanvasSession>, MobileError> {
        CanvasSession::open_for(dir, true)
    }

    /// Opens an artwork saved with [`CanvasSession::save`] only to read it: to export or share it,
    /// or draw its frames or its picture for a preview. As [`CanvasSession::open`], but its undo
    /// history is never read (a long session's is many megabytes, read and put on the canvas for
    /// nothing), and it can't be saved, which would leave that history out: a save fails, the
    /// folder as it was.
    #[uniffi::constructor]
    pub fn open_to_read(dir: String) -> Result<Arc<CanvasSession>, MobileError> {
        CanvasSession::open_for(dir, false)
    }
}

fn custom_canvas_with_title(
    width: u32,
    height: u32,
    dpi: f32,
    background: Vec<f32>,
    background_visible: bool,
    name: String,
    generated: bool,
) -> Arc<CanvasSession> {
    let most = menrva_engine::document::canvas_edge_most();
    let mut doc = Document::new(width.clamp(1, most), height.clamp(1, most));
    doc.dpi = dpi;
    if let [r, g, b] = background[..] {
        doc.background = [r, g, b];
    }
    doc.background_visible = background_visible;
    CanvasSession::with_document_title(doc.repaired(), name, generated, Vec::new())
}

fn picture_with_title(image: crate::layers::ThumbnailImage, name: String, generated: bool) -> Arc<CanvasSession> {
    let (sw, sh) = (image.width.max(1), image.height.max(1));
    let mut pixels = image.rgba;
    pixels.resize(sw as usize * sh as usize * 4, 0);
    for px in pixels.as_chunks_mut::<4>().0 {
        let a = u16::from(px[3]);
        for c in px.iter_mut().take(3) {
            *c = ((u16::from(*c) * a + 127) / 255) as u8;
        }
    }
    let most = menrva_engine::document::canvas_edge_most();
    let (w, h) = if sw.max(sh) > most {
        let k = most as f32 / sw.max(sh) as f32;
        let side = |v: u32| ((v as f32 * k).round() as u32).clamp(1, most);
        let (w, h) = (side(sw), side(sh));
        let to_old = menrva_engine::geom::Affine {
            a: sw as f32 / w as f32,
            d: sh as f32 / h as f32,
            ..menrva_engine::geom::Affine::IDENTITY
        };
        pixels =
            menrva_engine::crop::resample(&pixels, sw, sh, &menrva_engine::crop::Crop { width: w, height: h, to_old });
        (w, h)
    } else {
        (sw, sh)
    };
    let doc = Document::new(w, h);
    let layer = doc.current();
    CanvasSession::with_document_title(doc, name, generated, vec![(layer, pixels)])
}

/// A missing reference picture is normal; refusal after a source was
/// observed is not evidence that it was removed. Keep the original slot
/// so unrelated saves do not clear it. Read regular files with the
/// existing exact bounded reader (at most their admitted encoded length).
fn read_saved_reference_picture(path: PathBuf) -> (Option<Arc<Vec<u8>>>, Option<PathBuf>) {
    let before = match fs::symlink_metadata(&path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return (None, None),
        Err(e) => {
            log::warn!("keeping unavailable reference picture {}: {e}", path.display());
            return (None, Some(path));
        }
    };
    fn read(path: &Path, length: u64) -> std::io::Result<Vec<u8>> {
        #[cfg(test)]
        recovery_read_hook::reading(path)?;
        native_backup::read_exact_file(path, length).map_err(std::io::Error::other)
    }
    match read(&path, before.len()) {
        Ok(bytes) => (Some(Arc::new(bytes)), None),
        Err(e) => {
            log::warn!("keeping unavailable reference picture {}: {e}", path.display());
            (None, Some(path))
        }
    }
}

impl CanvasSession {
    /// [`CanvasSession::open`], its undo history read only `with_history` (else
    /// [`CanvasSession::open_to_read`]).
    fn open_for(dir: String, with_history: bool) -> Result<Arc<CanvasSession>, MobileError> {
        Self::open_for_reviewed(
            dir,
            with_history,
            |dir| {
                fs::read_to_string(dir.join("artwork.json"))
                    .map_err(|e| file_error(crate::message!("reading the artwork"), e))
            },
            || true,
        )
    }

    /// As the ordinary opening, with the actual admitted document source
    /// supplied by the owner and checked around native preparation. Keep
    /// the existing in-use registration before opening any document bytes.
    pub(crate) fn open_for_reviewed(
        dir: String,
        with_history: bool,
        read_document: impl FnOnce(&Path) -> Result<String, MobileError>,
        reviewed: impl Fn() -> bool,
    ) -> Result<Arc<CanvasSession>, MobileError> {
        let asked = crate::canvas_turns::asked_now();
        let dir = PathBuf::from(dir);
        let changed = || MobileError::File { reason: crate::tr("This artwork can't be opened.").to_owned() };
        // A refused receipt must not mark a different current artwork as
        // opening. Register first to cooperate with existing replacement
        // exclusions, then verify before issuing the real open mark.
        let opening = with_history.then(|| crate::folders::Opening::begin(&dir));
        if !reviewed() {
            return Err(changed());
        }
        let open_mark = crate::open_marks::Mark::new(&dir, with_history);
        let text = read_document(&dir)?;
        #[cfg(test)]
        crate::gallery::mobile_open_hook::after_header(&dir);
        if !reviewed() {
            return Err(changed());
        }
        let file: ArtworkFile =
            serde_json::from_str(&text).map_err(|e| file_error(crate::message!("reading the artwork"), e))?;
        if file.format != FORMAT || file.version > VERSION {
            return Err(MobileError::File {
                reason: format!("not an artwork this version can open ({} {})", file.format, file.version),
            });
        }
        // its undo history read beside the rest, and beside its canvas being made, and the files it
        // is in there (see `HistoryReading`); none opened only to be read
        let history = match (&file.undo_history, &file.history) {
            _ if !with_history => None,
            (Some(save), _) => Some(history_file::HistoryReading::begin(&dir, save.clone(), false)),
            (None, Some(save)) => Some(history_file::HistoryReading::begin(&dir, save.clone(), true)),
            (None, None) => None,
        };
        // the quarter turn it is kept at (before its parts are taken)
        let turns = file.kept_turns();
        let mut doc = file.document.repaired();
        let bounds = menrva_engine::geom::IRect::from_size(doc.width(), doc.height());
        // Missing or demonstrably damaged paint keeps the existing partial
        // recovery behavior. An unavailable declared member is different:
        // editing without its actual pixels could make transforms and a
        // later save discard that paint. Refuse the editable opening.
        for (id, hash) in file.outside {
            if doc.layer(id).is_none() {
                continue;
            }
            match read_outside(&dir, id, hash, bounds) {
                Ok(Some(paint)) => doc.set_outside(id, Some(Arc::new(paint))),
                Ok(None) => {}
                Err(e) if with_history => return Err(file_error(crate::message!("reading the layers"), e)),
                // The read-only session may show the existing visible pixels,
                // and cannot save or prune this declared off-canvas paint.
                Err(e) => log::warn!("layer {}'s paint off the canvas unavailable: {e}", id.0),
            }
        }
        // plugins' layers' data, as it is (an empty file: none yet). One whose file is gone or can't
        // be read takes no strokes, which would draw it again without what its pixels show, and
        // its file is left as it is
        let mut data_hashes = Vec::new();
        let mut data_unread = Vec::new();
        let plugin_layers: Vec<LayerId> = doc.layers().iter().filter(|l| l.plugin.is_some()).map(|l| l.id).collect();
        for id in plugin_layers {
            let current = layer_data_path(&dir, id);
            let path = match current_layer_data_present(&current) {
                Ok(true) => current,
                Ok(false) => old_layer_data_path(&dir, id),
                Err(e) => {
                    // A stale legacy item list is not the current layer
                    // merely because its real metadata could not be read.
                    // Keep the existing visible pixels and block edits.
                    log::error!("layer {id:?}'s current plugin data is unavailable: {e}");
                    data_unread.push(id);
                    continue;
                }
            };
            match fs::read(&path).or_else(|_| fs::read(&path)) {
                Ok(bytes) => {
                    data_hashes.push((id, pixels_hash(&bytes)));
                    doc.set_plugin_data(id, Some(Arc::new(bytes)).filter(|b| !b.is_empty()));
                }
                Err(e) => {
                    log::error!("layer {id:?}'s plugin data: {e}");
                    data_unread.push(id);
                }
            }
        }
        // of its history, only the steps that give back all they changed, now that the document has
        // what its files leave out of theirs: held back as it is read, before anything has it
        let history = history.map(|begun| begun.whole_for(&doc));
        // each layer's file, read and decoded only as it goes to the GPU (an artwork of many
        // layers isn't all in memory as it opens), and its store's, if it has one
        let mut pngs = Vec::new();
        let mut stores = Vec::new();
        let mut thumbnails = std::collections::HashMap::new();
        for layer in doc.layers() {
            let store_path = crate::layer_store::store_path(&dir, layer.id);
            match read_saved_layer_store(&store_path) {
                Ok(Some(bytes)) => stores.push((layer.id, bytes)),
                Ok(None) => {}
                // An unavailable store may contain the exact wet-material
                // stocks or metadata. It cannot be admitted as an editable
                // layer with no store, because a later save would remove it.
                Err(e) if with_history => return Err(file_error(crate::message!("reading a layer's store"), e)),
                // The read-only owner may still show the existing visible PNG.
                // Its existing save guard cannot publish or prune material.
                Err(e) => log::warn!("layer {:?}'s saved store is unavailable: {e}", layer.id),
            }
            // its thumbnail, read only if the Layers panel asks before the canvas is made
            let thumbnail = layer_thumbnail_path(&dir, layer.id);
            if thumbnail.exists() {
                thumbnails.insert(layer.id, thumbnail);
            }
            let path = layer_path(&dir, layer.id);
            // a layer with no file is empty
            if path.exists() {
                pngs.push((layer.id, Opened::File(path)));
            }
        }
        let scene = file.model.as_ref().map(|m| crate::scene3d::open_saved_model(&dir, m)).transpose()?;
        let changes = file.changes;
        let generated = crate::artwork_title::generated(&file.name, file.generated_untitled_name.as_deref());
        let session = CanvasSession::with_document_title(doc, file.name, generated, Vec::new());
        session.shared.exports.asked_at(asked);
        // its files are as the last save left them: one unchanged since isn't written again
        let (reference_picture, reference_picture_unavailable) =
            read_saved_reference_picture(dir.join(crate::reference_window::REFERENCE_PICTURE));
        let more_references: Vec<crate::reference_window::MoreReference> = file
            .references
            .iter()
            .take(crate::reference_window::MOST_REFERENCE_WINDOWS - 1)
            .enumerate()
            .map(|(i, window)| {
                let (picture, picture_unavailable) =
                    read_saved_reference_picture(dir.join(crate::reference_window::more_picture(i)));
                crate::reference_window::MoreReference { window: window.clone(), picture, picture_unavailable }
            })
            .collect();
        let reference_unread_notice =
            reference_picture_unavailable.is_some() || more_references.iter().any(|m| m.picture_unavailable.is_some());
        {
            // (its history's steps added once it is read)
            let edits = session.shared.lock().edits();
            let mut saving = session.shared.saving.lock().unwrap_or_else(|e| e.into_inner());
            saving.opened(&dir);
            if let Some(scene) = scene.as_ref() {
                saving.surface_maps = scene.opened_surface_map_receipts();
            }
            saving.changed = Some((dir.clone(), changes, edits));
            saving.plus_opened.clone_from(&history);
            saving.reference_picture = reference_picture.as_deref().map(|png| pixels_hash(png));
            saving.more_pictures =
                more_references.iter().map(|m| m.picture.as_deref().map(|png| pixels_hash(png))).collect();
            saving.layer_data.extend(data_hashes);
            saving.files_opened.clone_from(&history);
        }
        {
            let mut st = session.shared.lock();
            st.open_mark = open_mark;
            st.pending_pixels = pngs;
            st.pending_stores = stores;
            // (the board's files as the artwork names them, its undo history not waited for: those
            // only that names are held once a save wants them, see `Board::for_save`)
            let pictures = st.board_files();
            st.board.opened(&dir, pictures);
            st.history_reading = history;
            st.opened_to_read = !with_history;
            st.opened_thumbnails = thumbnails;
            st.layer_data_unread.extend(data_unread);
            for layer in file.rough {
                st.laid_beside.set_rough(layer, true);
            }
            st.info = file.info;
            st.turns = turns;
            st.scene = scene.map(Box::new);
            st.reference_window = file.reference.unwrap_or_default();
            st.reference_picture = reference_picture;
            st.reference_picture_unavailable = reference_picture_unavailable;
            st.reference_unread_notice = reference_unread_notice;
            st.more_references = more_references;
            st.plugin_values = file.plugin_values.into_iter().filter(|(_, v)| v.is_finite()).collect();
            // a plugin's artwork: its kind and data, for the app to open it with its plugin
            st.plugin_opened = file.plugin.map(|kind| crate::plugin_artwork::PluginOpened {
                kind,
                data: fs::read(dir.join(PLUGIN_DATA)).ok(),
                layer: file.plugin_layer,
            });
        }
        if !reviewed() {
            return Err(changed());
        }
        if let Some(opening) = opening {
            opening.done(&session);
        }
        Ok(session)
    }
}

#[uniffi::export]
impl CanvasSession {
    /// Saves the artwork into `dir` (made if missing): its document, every layer and a thumbnail.
    /// Saves started together run one after the other. An adjustment or transform still open (the
    /// app going into the background) stays open: its layers are saved as they show, and again
    /// once it ends. A save that fails says why in the log.
    pub fn save(&self, dir: String) -> Result<(), MobileError> {
        let saved = self.save_into(Path::new(&dir));
        if let Err(e) = &saved {
            log::error!("saving the artwork: {e}");
        }
        saved
    }

    /// Saves as [`CanvasSession::save`] does, but only when nothing is under way that saving
    /// would end (a stroke, a transform, an adjustment, text being edited...); false if it didn't.
    pub fn save_if_idle(&self, dir: String) -> Result<bool, MobileError> {
        let mut saved = self.shared.saving.lock().unwrap_or_else(|e| e.into_inner());
        Ok(self.save_if_idle_with(&mut saved, &dir, None)?.is_some())
    }

    /// A number that changes whenever the artwork does (new steps, undo and redo, layer
    /// settings): unchanged, there is nothing new to save.
    pub fn edits(&self) -> u64 {
        // (the undo history opened with it waited for while it is being read, not under the hold)
        let reading = self.shared.lock().history_reading.clone();
        if let Some(reading) = reading {
            reading.steps();
        }
        self.shared.lock().edits()
    }

    /// [`CanvasSession::edits`] as the last save that worked found them; none before one.
    pub fn edits_saved(&self) -> Option<u64> {
        Some(self.shared.edits_saved.load(std::sync::atomic::Ordering::Relaxed)).filter(|&e| e != NOT_SAVED)
    }

    /// Keeps the artwork saved into `dir` while it is open, from a thread of its own: a few
    /// seconds after it changes, as soon as nothing is under way that saving would cut short
    /// (only the layers that changed are written). A new artwork is first kept at the next idle
    /// opportunity; failure retries even without another edit. Once kept, the thread waits for a
    /// change. While the app is away ([`CanvasSession::set_shown`]) it rests. Ends with [`CanvasSession::stop_autosave`],
    /// with another start, when the session is let go, or with the GPU's device: what that held
    /// can't be read, the last save stands, and [`CanvasSession::take_failure`] tells it.
    pub fn start_autosave(self: Arc<Self>, dir: String) {
        // what the app does to an artwork as it opens it, before it is shown (its settings, its
        // plugins), is no change of what it holds: counted from here, unless it was saved since
        let path = Path::new(&dir);
        let kept = {
            let mut saved = self.shared.saving.lock().unwrap_or_else(|e| e.into_inner());
            if matches!(&saved.autosave_baseline, Some(AutosaveBaseline::Opened(at)) if at == path) {
                let edits = self.edits();
                // The opened document really exists. App setup is part of its accepted initial
                // baseline, unless a device recovery already supplied a whole edit receipt.
                let opened = self.edits_saved().unwrap_or(edits);
                if self.edits_saved().is_none()
                    && let Some((at, _, then)) = saved.changed.as_mut()
                    && at.as_path() == path
                {
                    *then = edits;
                    saved.plus_opened = None;
                }
                saved.kept_whole(path, opened);
            }
            // A new session, a failed first save, a partial save alone, or an unkept
            // destination is not clean simply because its revision has never changed.
            saved.kept_at(path)
        };
        self.keep_saved_since_initial(dir, AUTOSAVE_EVERY, AUTOSAVE_AGAIN, kept.unwrap_or(NOT_SAVED), kept.is_none());
    }

    /// Saves the artwork into `dir` to leave it: [`Leaving::Left`] once all of it is saved (what is
    /// painted while it saves saved too), and the canvas may go. An artwork is never left with work
    /// that is only in memory: one that can't be saved (the storage full, say) [`Leaving::Stays`]
    /// open, painting from memory and kept saved again (what wasn't saved goes at the autosave's next
    /// look, once there is room), with what to ask: stay, or leave without saving, which loses it.
    /// The apps all leave so; only the system ending the app can lose it. One whose GPU device was
    /// lost (and what was painted since its last save with it) is [`Leaving::Lost`] at once, as
    /// its folder has it: staying could never save it (see `lost.rs`).
    pub fn save_to_leave(self: Arc<Self>, dir: String) -> Leaving {
        self.stop_autosave();
        // the device lost: nothing more can be saved, and staying would save nothing either; left
        // as last saved (told, unless nothing changed since)
        if let Some(left) = self.leave_lost(Path::new(&dir)) {
            return left;
        }
        self.await_pour();
        self.text_end(true);
        {
            let mut st = self.shared.lock();
            st.finish_stroke();
            st.settle_but_beside();
        }
        let mut failed = None;
        for _ in 0..LEAVE_SAVES {
            match self.save(dir.clone()) {
                Ok(()) if self.edits_saved() == Some(self.edits()) => {
                    self.folder_left(Path::new(&dir));
                    return Leaving::Left;
                }
                Ok(()) => {
                    // The snapshot was written, but work changed since it
                    // was captured. Try again within the bounded leave budget.
                }
                Err(e) => {
                    failed = Some(e.to_string());
                    break;
                }
            }
        }
        // Every successful attempt may have written a stale snapshot. Until
        // the revision receipt matches, leaving would lose newer work. The
        // exhaustion path is a refusal too, not a successful document close.
        let saved =
            self.shared.saving.lock().unwrap_or_else(|e| e.into_inner()).kept_at(Path::new(&dir)).unwrap_or(NOT_SAVED);
        let ever_saved = Path::new(&dir).join("artwork.json").is_file();
        let (title, message) = if let Some(reason) = failed {
            crate::storage::leave_unsaved_said(&reason, ever_saved)
        } else {
            log::warn!("artwork changed through all {LEAVE_SAVES} save-to-leave attempts; keeping it open");
            let (_, message) = crate::storage::leave_unsaved_said("", ever_saved);
            (crate::tr("The artwork changed while saving.").to_owned(), message)
        };
        Arc::clone(&self).keep_saved_since(dir, AUTOSAVE_EVERY, AUTOSAVE_AGAIN, saved);
        self.shared.nudge.nudge();
        Leaving::Stays { title, message }
    }

    /// Ends the autosave started last: a save it is making is finished first, and none follows.
    /// Why the autosave failed, once until a save works and another fails (for the app to tell,
    /// as [`save_failure_said`] puts it); none if it hasn't. Never waits on a save.
    pub fn take_save_failure(&self) -> Option<String> {
        self.shared.save_failure.lock().unwrap_or_else(|e| e.into_inner()).0.take()
    }

    pub fn stop_autosave(&self) {
        let mut saved = self.shared.saving.lock().unwrap_or_else(|e| e.into_inner());
        saved.autosave = saved.autosave.wrapping_add(1);
        // Its thread, waiting for a change or gathering changes during a delay, sees it is to end.
        self.shared.nudge.saver_generation(saved.autosave);
    }

    /// Gives an artwork opened only to be exported (never shown) a GPU device, so its exports
    /// work: the app's own where it has made one (the backend chosen for this machine, not
    /// whichever comes first, as a driver that takes the app down on another may), else one of its
    /// own; false if there is none. Its canvas is made once no other that isn't shown is on the GPU
    /// and no artwork is opening (see `canvas_turns.rs`), and goes as the session does, or by
    /// [`CanvasSession::release_canvas`]: let go of one before making the next ready. A Cancel ends the
    /// wait, and the making; false then too.
    pub fn prepare_offscreen(&self) -> bool {
        self.prepare_offscreen_for(crate::canvas_turns::For::Export)
    }

    /// Stops the export under way, and one the app has made ready to begin
    /// ([`CanvasSession::reset_export_progress`]) but that hasn't begun yet: it fails at its next
    /// layer or frame, or as soon as it has the canvas, its file left unwritten. The next export
    /// goes on as asked.
    pub fn cancel_export(&self) {
        self.shared.exports.cancel();
    }

    /// The stage the export under way is at ("reading layers (3 of 12)"; empty with none), for the
    /// app's log when it is cancelled or seems stuck.
    pub fn export_stage(&self) -> String {
        self.shared.exports.stage()
    }

    /// How far the export under way has come, 0 to 1 (read while it runs, without waiting on it):
    /// the layers read back take it to 0.7, the file made to 0.95, written to 1.
    pub fn export_progress(&self) -> f32 {
        f32::from_bits(self.shared.export_progress.load(std::sync::atomic::Ordering::Relaxed))
    }

    /// Starts the count again before an export (those that don't tell their progress stay at 0),
    /// and makes it ready to begin: a [`CanvasSession::cancel_export`] from now stops it.
    pub fn reset_export_progress(&self) {
        self.exported(0.0);
        self.shared.exports.arm();
    }

    pub(crate) fn exported(&self, done: f32) {
        self.shared.export_progress.store(done.clamp(0.0, 1.0).to_bits(), std::sync::atomic::Ordering::Relaxed);
    }

    /// Writes the flattened picture, full size and with straight alpha, to `path` as a PNG.
    pub fn export_png(&self, path: String) -> Result<(), MobileError> {
        let run = self.begin_export("PNG");
        let made = (|| {
            let (w, h, straight, icc) = self.finished_picture(&run)?;
            self.exported(0.7);
            run.stage("encoding and writing", "")?;
            write_atomically(Path::new(&path), |p| write_png(p, w, h, &straight, &icc))?;
            self.exported(1.0);
            Ok(())
        })();
        run.end(made, |_| file_said(&path))
    }

    /// Writes the flattened picture, full size and onto white, to `path` as a JPEG, with the
    /// canvas's colour profile.
    pub fn export_jpeg(&self, path: String) -> Result<(), MobileError> {
        let run = self.begin_export("JPEG");
        let made = (|| {
            let (w, h, straight, icc) = self.finished_picture(&run)?;
            self.exported(0.7);
            run.stage("encoding", "")?;
            let rgb = onto_white(&straight)?;
            drop(straight);
            let bytes = menrva_engine::jpeg::encode_tagged(&rgb, w, h, JPEG_QUALITY, &icc);
            self.exported(0.95);
            run.stage("writing", "")?;
            write_atomically(Path::new(&path), |p| {
                crate::storage::write(p, &bytes).map_err(|e| file_error(crate::message!("saving"), e))
            })?;
            self.exported(1.0);
            Ok(())
        })();
        run.end(made, |_| file_said(&path))
    }

    /// Opens a layered artwork package (as the Share menu's first row writes) from `path`.
    #[uniffi::constructor]
    pub fn open_package(path: String) -> Result<Arc<CanvasSession>, MobileError> {
        let bytes = fs::read(&path).map_err(|e| file_error(crate::message!("opening the file"), e))?;
        let imported = match menrva_engine::native::read(&bytes) {
            // a 3D artwork: its file read again a piece at a time
            Err(menrva_engine::native::ReadError::Model) => {
                drop(bytes);
                return crate::scene3d::package::open(Path::new(&path));
            }
            read => read.map_err(|e| file_error(crate::message!("opening the file"), format!("{e:?}")))?,
        };
        let session = CanvasSession::with_document_title(
            imported.document,
            imported.name,
            imported.generated_untitled,
            imported.pixels,
        );
        session.keep_about(
            (imported.strokes, imported.tracked_seconds, imported.author),
            imported.reference,
            imported.reference_picture,
        );
        Ok(session)
    }

    /// The artwork as a layered package at `path`, with its time-lapse; `seed` makes its layers' ids.
    pub fn export_package(
        &self,
        path: String,
        seed: u64,
        time_lapse: Option<PackageTimeLapse>,
    ) -> Result<(), MobileError> {
        self.export_package_when(path, seed, time_lapse, false).map(|_| ())
    }
}

impl CanvasSession {
    /// Keeps what a package says of its artwork: its strokes, the seconds painted and its author,
    /// and the Reference window with its picture (and the turn that is shown at).
    pub(crate) fn keep_about(
        &self,
        (strokes, seconds, author): (u64, f64, String),
        reference: menrva_engine::reference_window::ReferenceWindow,
        picture: Option<(Vec<u8>, i64)>,
    ) {
        let mut st = self.shared.lock();
        st.info.strokes = strokes;
        st.info.tracked_ms = (seconds * 1000.0) as u64;
        st.info.author = author;
        st.reference_window = reference;
        // upright, and no bigger than a window keeps a picture
        st.reference_picture = picture.map(|(png, turn)| {
            Arc::new(crate::reference_window::kept_picture(crate::reference_window::upright(png, turn)))
        });
        st.reference_picture_unavailable = None;
    }
}

/// What an export made, for its line in the log: the file's bytes.
pub(crate) fn file_said(path: &str) -> String {
    fs::metadata(path).map_or_else(|_| "no file".to_owned(), |m| format!("{} bytes", m.len()))
}

impl CanvasSession {
    /// [`CanvasSession::save`]: once more at once where the storage was too full for it and letting
    /// the undo history go made room.
    fn save_into(&self, dir: &Path) -> Result<(), MobileError> {
        let result = self.save_into_once(dir);
        let let_go = || {
            let mut saved = self.shared.saving.lock().unwrap_or_else(|e| e.into_inner());
            std::mem::take(&mut saved.history_let_go)
        };
        if result.is_err() && let_go() { self.save_into_once(dir) } else { result }
    }

    fn save_into_once(&self, dir: &Path) -> Result<(), MobileError> {
        // a time-lapse frame asked for and not taken yet (the frames stopped), and those on their
        // way to the disk, kept first: the app may make a video of them next
        self.keep_time_lapse();
        let mut saved = self.shared.saving.lock().unwrap_or_else(|e| e.into_inner());
        let known = saved.known(dir);
        // a GPU that refuses work (the iPad's, once the app is in the background) would lose what
        // strokes have left as the save lays it, and give back nothing true: told before any of it
        let gpu = {
            let st = self.shared.lock();
            st.gpu.clone().filter(|gpu| st.canvas.is_some() && !gpu.is_lost())
        };
        if let Some(gpu) = gpu {
            gpu.takes_work().map_err(|e| file_error(crate::message!("reading the layers"), e))?;
        }
        // (strokes waiting for a plugin's step are drawn first)
        self.await_held_pen();
        // a stroke still open ends with the save: ended now, its end laid a share at a time before
        // the snapshot rather than at once in its hold
        self.shared.lock().finish_stroke();
        // plugins' layers still being laid again beside the canvas are, for a while; past that they are
        // saved as they show (the app may be ended any moment)
        let until = std::time::Instant::now() + SAVE_LAYS_MOST;
        let lock = || if std::time::Instant::now() < until { Ok(self.shared.lock()) } else { Err(()) };
        let _ = self.shared.lay_beside_with(lock);
        self.shared.finish_caches();
        // the layers that changed read ahead first, the canvas held only a moment at a time (as
        // the autosave reads them); after a few rounds, whatever is still left is read in the
        // snapshot's hold
        let mut ahead = LayersAhead::new(dir, &mut saved);
        let mut round = 0;
        let (snapshot, edits, apart) = loop {
            // (a model's layers are its colour's only while the snapshot is taken: read in its hold)
            let flat = self.shared.lock().scene.is_none();
            if flat {
                self.read_layers_ahead(&mut ahead, dir, &known)?;
                self.read_history_ahead(&mut ahead);
            }
            let mut guard = self.shared.lock_laid();
            let st = &mut *guard;
            st.finish_stroke();
            let ahead = (flat && st.scene.is_none()).then_some(&mut ahead);
            let bounded = ahead.is_some() && round < SAVE_READS_AHEAD;
            // a model saves its colour as the artwork's document
            if let Some(snapshot) = st.with_colour(|st| st.save_snapshot(dir, &known, ahead, bounded, None))? {
                break (snapshot, st.edits(), st.apart_from_tool());
            }
            round += 1;
        };
        #[cfg(test)]
        leave_save_tests::after_snapshot(self, dir, edits);
        write_or_keep_changed(self, &mut saved, dir, snapshot, edits, SaveScope::Complete)?;
        saved.apart = apart;
        saved.kept_whole(dir, edits);
        self.shared.edits_saved.store(edits, std::sync::atomic::Ordering::Relaxed);
        // saves work again: the autosave's next failure is told
        self.shared.save_failure.lock().unwrap_or_else(|e| e.into_inner()).1 = false;
        Ok(())
    }
}

impl CanvasSession {
    /// An export of `what` begun on this session (see `export_run.rs`).
    pub(crate) fn begin_export(&self, what: &str) -> crate::export_run::ExportRun<'_> {
        crate::export_run::ExportRun::begin(&self.shared.exports, what)
    }
}

impl CanvasSession {
    /// [`CanvasSession::export_package`]; with `idle_only`, only while nothing is under way that it
    /// would end (false then, nothing written), and quietly: the progress of an export someone
    /// started is left as it is (a package made for a plugin's folder).
    pub(crate) fn export_package_when(
        &self,
        path: String,
        seed: u64,
        time_lapse: Option<PackageTimeLapse>,
        idle_only: bool,
    ) -> Result<bool, MobileError> {
        // (made for a plugin's folder: no one's card waits on it, and Cancel isn't for it)
        let run = if idle_only {
            crate::export_run::ExportRun::begin_quiet(&self.shared.exports, "package for a folder")
        } else {
            self.begin_export("package")
        };
        // (the art alone: the undo history stays on this device)
        let made = self.write_package(&run, &path, seed, time_lapse, idle_only);
        run.end(made, |&written| if written { file_said(&path) } else { "nothing: the canvas was busy".to_owned() })
    }

    fn write_package(
        &self,
        run: &crate::export_run::ExportRun<'_>,
        path: &str,
        seed: u64,
        time_lapse: Option<PackageTimeLapse>,
        idle_only: bool,
    ) -> Result<bool, MobileError> {
        run.stage("reading the time-lapse", "")?;
        let time_lapse = match time_lapse {
            Some(t) => {
                let mut segments = Vec::with_capacity(t.segments.len());
                for s in &t.segments {
                    segments.push(fs::read(s).map_err(|e| file_error(crate::message!("reading the time-lapse"), e))?);
                }
                Some(menrva_engine::native::TimeLapse {
                    recording: t.recording,
                    quality: t.quality,
                    resolution: t.resolution,
                    hevc: t.hevc,
                    segments,
                    frame_size: (t.width, t.height),
                    fps: t.fps,
                    bitrate: t.bitrate,
                })
            }
            None => None,
        };
        // (made for a plugin's folder: the progress of an export someone started is left alone)
        if !idle_only {
            self.exported(0.0);
        }
        run.stage("waiting for the canvas", "")?;
        let (doc, composite, name, info, reference, reference_picture, turns, edits) = {
            let mut guard = self.shared.lock_finished_for_export(run)?;
            let st = &mut *guard;
            if idle_only && !st.idle() {
                return Ok(false);
            }
            st.finish_stroke();
            st.settle();
            run.say(&format!("{}×{}, {} layers", st.doc.width(), st.doc.height(), st.doc.layers().len()));
            let (Some(canvas), Some(gpu)) = (st.canvas.as_mut(), st.gpu.as_ref()) else {
                return Err(file_error(
                    crate::message!("reading the picture"),
                    crate::tr("the canvas is not shown yet"),
                ));
            };
            // the file's preview leaves private layers out
            let private = st.doc.private_layers();
            run.stage("reading the picture", "")?;
            let composite = canvas
                .read_composite_without(gpu, &mut st.doc, &private)
                .map_err(|e| file_error(crate::message!("reading the picture"), e))?;
            let reference = (st.reference_window.clone(), st.reference_picture.clone());
            st.count_tracked_time();
            let turns = st.shown_turns();
            let edits = st.edits();
            (st.doc.clone(), composite, st.name.clone(), st.info.clone(), reference.0, reference.1, turns, edits)
        };
        let (w, h) = (doc.width(), doc.height());
        run.stage("making the preview", "")?;
        // the preview turned as the package says the canvas shows
        let (tw, th, thumb) = {
            let mut straight = composite.clone();
            straighten(&mut straight);
            thumbnail(&straight, w, h, PACKAGE_PREVIEW_SIDE)
        };
        let (tw, th, mut thumb) = turned(tw, th, thumb, turns);
        if let Some(table) = proof_table(&doc) {
            table.apply_rgba(&mut thumb, false);
        }
        let preview = preview_png(tw, th, &thumb, &doc.picture_icc())?;
        // every layer and mask read as it is written, a layer at a time
        let count = doc.layers().iter().filter(|l| l.kind != LayerKind::Group).count();
        let mut pixels = ExportLayers::new(self, run, edits, count, (0.1, 0.9));
        pixels.tells = !idle_only;
        let export = menrva_engine::native::Export {
            document: &doc,
            pixels: &pixels,
            composite: &composite,
            thumbnail_png: &preview,
            name: &name,
            author: &info.author,
            strokes: info.strokes,
            tracked_seconds: info.tracked_ms as f64 / 1000.0,
            seed,
            time_lapse: time_lapse.as_ref(),
            reference: Some(&reference),
            reference_picture: reference_picture.as_deref().map(Vec::as_slice),
            turns: u32::from(turns),
        };
        run.stage("writing the file", "")?;
        write_file_atomically(Path::new(path), |out| menrva_engine::native::write_to(&export, out).map(|_| ()))?;
        if !idle_only {
            self.exported(1.0);
        }
        Ok(true)
    }
}

#[uniffi::export]
impl CanvasSession {
    /// The artwork as a layered PSD (groups, masks, clipping, blend modes kept) at `path`, its
    /// layers read and written one at a time.
    pub fn export_psd(&self, path: String) -> Result<(), MobileError> {
        let run = self.begin_export("PSD");
        let made = self.write_psd(&run, &path);
        run.end(made, |_| file_said(&path))
    }

    /// The flattened picture as a TIFF at `path`.
    pub fn export_tiff(&self, path: String) -> Result<(), MobileError> {
        let run = self.begin_export("TIFF");
        let made = (|| {
            let (p, _) = self.picture(&run)?;
            run.stage("encoding", "")?;
            let bytes = match file_colours(&p.doc) {
                (icc, Some(inks)) => formats::tiff_cmyk(p.width, p.height, p.doc.dpi, &icc, &p.composite, &inks),
                (icc, None) => formats::tiff(p.width, p.height, p.doc.dpi, &icc, &p.composite),
            };
            self.exported(0.95);
            run.stage("writing", "")?;
            write_atomically(Path::new(&path), |f| {
                crate::storage::write(f, &bytes).map_err(|e| file_error(crate::message!("saving"), e))
            })?;
            self.exported(1.0);
            Ok(())
        })();
        run.end(made, |_| file_said(&path))
    }

    /// The flattened picture, or each layer (`layers`), as a page of a PDF at `path`: exact at
    /// `quality` 100, JPEG below it. Each layer is read and written in turn.
    pub fn export_pdf(&self, path: String, layers: bool, quality: u8) -> Result<(), MobileError> {
        let run = self.begin_export(if layers { "PDF of the layers" } else { "PDF" });
        let made = self.write_pdf(&run, &path, layers, quality);
        run.end(made, |_| file_said(&path))
    }
}

impl CanvasSession {
    fn write_psd(&self, run: &crate::export_run::ExportRun<'_>, path: &str) -> Result<(), MobileError> {
        let (p, edits) = self.picture(run)?;
        let (w, h) = (p.width, p.height);
        let (layers, from) = psd_layers(&p.doc);
        let (icc, inks) = file_colours(&p.doc);
        let count = from.iter().map(|f| f.reads()).sum();
        let reader = ExportLayers::new(self, run, edits, count, (0.1, 0.9));
        let [r, g, b] = p.doc.background.map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8);
        let mut read = |i: usize| -> std::io::Result<formats::PsdPixels> {
            let pixels = match from.get(i) {
                Some(PsdFrom::Layer(id, mask)) => {
                    formats::PsdPixels { rgba: reader.straight(*id)?, mask: mask.map(|m| reader.grey(m)).transpose()? }
                }
                Some(PsdFrom::Background) => {
                    formats::PsdPixels { rgba: [r, g, b, 255].repeat(w as usize * h as usize), mask: None }
                }
                _ => return Err(std::io::Error::other("no such layer")),
            };
            Ok(pixels)
        };
        run.stage("writing the file", "")?;
        write_file_atomically(Path::new(path), |out| {
            formats::write_psd(out, w, h, p.doc.dpi, &icc, &layers, &mut read, &p.composite, inks.as_ref())
        })?;
        self.exported(1.0);
        Ok(())
    }

    fn write_pdf(
        &self,
        run: &crate::export_run::ExportRun<'_>,
        path: &str,
        layers: bool,
        quality: u8,
    ) -> Result<(), MobileError> {
        let (p, edits) = self.picture(run)?;
        let (icc, inks) = file_colours(&p.doc);
        let (w, h, quality) = (p.width, p.height, quality.min(100));
        if !layers {
            run.stage("encoding", "")?;
            let bytes = formats::pdf(w, h, p.doc.dpi, &icc, &[p.composite.as_slice()], quality, inks.as_ref());
            self.exported(0.95);
            run.stage("writing", "")?;
            write_atomically(Path::new(path), |f| {
                crate::storage::write(f, &bytes).map_err(|e| file_error(crate::message!("saving"), e))
            })?;
            self.exported(1.0);
            return Ok(());
        }
        drop(p.composite);
        // a page for each paint layer, bottom first
        let pages: Vec<LayerId> = p.doc.layers().iter().filter(|l| l.kind == LayerKind::Paint).map(|l| l.id).collect();
        let reader = ExportLayers::new(self, run, edits, pages.len(), (0.1, 0.95));
        run.stage("writing the file", "")?;
        write_file_atomically(Path::new(path), |out| {
            let mut pdf = formats::PdfWriter::new(out)?;
            for id in &pages {
                let rgba = reader.straight(*id)?;
                let picture = formats::PdfPicture::new(w, h, &rgba, quality, inks.as_ref());
                drop(rgba);
                pdf.page(&picture, p.doc.dpi, &icc)?;
            }
            pdf.finish().map(|_| ())
        })?;
        self.exported(1.0);
        Ok(())
    }
}

#[uniffi::export]
impl CanvasSession {
    /// Each layer as a PNG in `dir` (made if missing), bottom first, named after it; returns
    /// their paths.
    pub fn export_layer_pngs(&self, dir: String) -> Result<Vec<String>, MobileError> {
        let run = self.begin_export("layers as PNGs");
        let made = self.write_layer_pngs(&run, dir, |_, _| true);
        run.end(made, |paths| format!("{} files", paths.len()))
    }

    /// The current and picked layers (a group: the layers in it) each as a PNG in folder `dir`;
    /// returns the files' paths.
    pub fn export_chosen_pngs(&self, dir: String) -> Result<Vec<String>, MobileError> {
        let run = self.begin_export("chosen layers as PNGs");
        let made =
            self.write_layer_pngs(&run, dir, |doc, id| doc.chosen().iter().any(|c| *c == id || doc.is_inside(id, *c)));
        run.end(made, |paths| format!("{} files", paths.len()))
    }

    /// Raw storage/export name. Authored names and already chosen file names stay literal.
    pub fn name(&self) -> String {
        self.shared.lock().name.clone()
    }

    /// Title for the interface. Only explicitly generated untitled names follow the current locale.
    pub fn display_name(&self) -> String {
        let st = self.shared.lock();
        crate::artwork_title::display(&st.name, st.generated_untitled)
    }

    /// When the artwork was made, its strokes, the time spent on it (up to now) and its author.
    pub fn artwork_info(&self) -> ArtworkInfo {
        let mut st = self.shared.lock();
        st.count_tracked_time();
        st.info.clone()
    }

    /// Time on the artwork counts while `on` (it is shown and the app active: not while the
    /// device is locked, or the app is in the background or under the system's own screens, nor
    /// for being idle otherwise), from now; on again while on, it counts on from when it was
    /// turned on. Off, what was counted is added to the artwork's. Each save and
    /// [`Self::artwork_info`] takes the time counted so far. (Android counts it itself, by
    /// [`Self::add_tracked_time`].)
    pub fn set_tracking(&self, on: bool) {
        let mut st = self.shared.lock();
        st.count_tracked_time();
        if !on {
            st.tracking_since = None;
        } else if st.tracking_since.is_none() {
            st.tracking_since = Some(std::time::Instant::now());
        }
    }

    /// Canvas Info keeps only explicitly edited text. Imported metadata can exceed
    /// the current limit; Done on another page must not normalize that untouched text.
    /// Each actual edit uses the existing trim and Unicode-scalar budget of its setter.
    pub fn set_canvas_info_text_edits(&self, name: Option<String>, author: Option<String>) {
        if let Some(name) = name {
            self.set_name(name);
        }
        if let Some(author) = author {
            self.set_author(author);
        }
    }

    pub fn set_author(&self, name: String) {
        let name: String = name.trim().chars().take(256).collect();
        let mut st = self.shared.lock();
        if st.info.author == name {
            return;
        }
        st.info.author = name;
        st.revision += 1;
        drop(st);
        // Metadata is a save-worthy edit, but needs no paint frame or forced tool settlement.
        self.shared.nudge.nudge();
    }

    /// Adds time spent on the artwork (at most a day at once), milliseconds.
    pub fn add_tracked_time(&self, ms: u64) {
        let mut st = self.shared.lock();
        st.info.tracked_ms = st.info.tracked_ms.saturating_add(ms.min(24 * 3600 * 1000));
    }

    pub fn set_name(&self, name: String) -> bool {
        let name = name.trim();
        if name.is_empty() {
            return false;
        }
        let mut st = self.shared.lock();
        let name: String = name.chars().take(256).collect();
        if st.name != name || st.generated_untitled {
            st.name = name;
            st.generated_untitled = false;
            // a change of it, including explicitly taking ownership of the same generated text:
            // saved, and counted as one (see `ArtworkFile::changes`)
            st.revision += 1;
            drop(st);
            // The autosave may be asleep with no drawing frames or retries waiting.
            self.shared.nudge.nudge();
        }
        true
    }
}

/// Retain the actual PDF publication directory. A changed alias or reused
/// directory path must never redirect an in-progress book or its cleanup.
struct PdfDirectory {
    requested: PathBuf,
    path: PathBuf,
    #[cfg(unix)]
    file: fs::File,
    #[cfg(windows)]
    _file: fs::File,
    #[cfg(windows)]
    identity: same_file::Handle,
}

impl PdfDirectory {
    fn capture(path: &Path) -> std::io::Result<Self> {
        let requested = std::path::absolute(path)?;
        let path = fs::canonicalize(&requested)?;
        #[cfg(unix)]
        let file = fs::File::open(&path)?;
        #[cfg(windows)]
        let file = {
            use std::os::windows::fs::OpenOptionsExt as _;
            // FILE_LIST_DIRECTORY, share read/write but not delete.
            // BACKUP_SEMANTICS | OPEN_REPARSE_POINT.
            fs::File::options().access_mode(1).share_mode(3).custom_flags(0x0220_0000).open(&path)?
        };
        #[cfg(not(any(unix, windows)))]
        return Err(std::io::Error::other("PDF directory identity unavailable"));
        #[cfg(any(unix, windows))]
        {
            if !file.metadata()?.is_dir() {
                return Err(std::io::Error::other("PDF parent is not a directory"));
            }
            #[cfg(windows)]
            let identity = same_file::Handle::from_file(file.try_clone()?)?;
            let admitted = Self {
                requested,
                path,
                #[cfg(unix)]
                file,
                #[cfg(windows)]
                _file: file,
                #[cfg(windows)]
                identity,
            };
            admitted.verify()?;
            Ok(admitted)
        }
    }

    fn verify(&self) -> std::io::Result<()> {
        let changed = || std::io::Error::other("PDF publication directory changed");
        if fs::canonicalize(&self.requested)? != self.path {
            return Err(changed());
        }
        let real = fs::symlink_metadata(&self.path)?;
        if !real.is_dir() {
            return Err(changed());
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt as _;
            let pinned = self.file.metadata()?;
            if pinned.ino() == 0 || (real.dev(), real.ino()) != (pinned.dev(), pinned.ino()) {
                return Err(changed());
            }
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt as _;
            if real.file_attributes() & 0x400 != 0 || same_file::Handle::from_path(&self.path)? != self.identity {
                return Err(changed());
            }
        }
        Ok(())
    }

    fn reserve(&self, leaf: &std::ffi::OsStr) -> std::io::Result<crate::storage::File> {
        self.verify()?;
        #[cfg(unix)]
        {
            use rustix::fs::{Mode, OFlags, openat};
            let opened = fs::File::from(
                openat(
                    &self.file,
                    leaf,
                    OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                    Mode::from_bits_truncate(0o666),
                )
                .map_err(|e| crate::storage::noted(e.into()))?,
            );
            Ok(crate::storage::File::from_exclusive_open(opened, &self.path.join(leaf)))
        }
        #[cfg(windows)]
        {
            crate::storage::create_new(&self.path.join(leaf))
        }
        #[cfg(not(any(unix, windows)))]
        {
            Err(std::io::Error::other("exclusive PDF reservation unavailable"))
        }
    }

    fn verify_temp(&self, tmp: &Path, file: &crate::storage::File) -> std::io::Result<()> {
        self.verify()?;
        if tmp.parent() != Some(self.path.as_path()) {
            return Err(std::io::Error::other("PDF temporary lost its parent"));
        }
        file.owned_path(tmp)?.verify()?;
        self.verify()
    }

    fn cleanup(&self, tmp: &Path, file: &crate::storage::File) {
        let cleanup = (|| -> std::io::Result<()> {
            self.verify_temp(tmp, file)?;
            #[cfg(unix)]
            {
                let leaf = tmp.file_name().ok_or_else(|| std::io::Error::other("PDF temporary lost its name"))?;
                file.owned_path(tmp)?.remove_relative(&self.file, leaf)
            }
            #[cfg(windows)]
            {
                file.owned_path(tmp)?.remove()
            }
            #[cfg(not(any(unix, windows)))]
            {
                Err(std::io::Error::other("PDF cleanup identity unavailable"))
            }
        })();
        if let Err(e) = cleanup {
            log::warn!("leaving unverified PDF temporary alone: {e}");
        }
    }

    /// A complete group PDF is create-only, as its caller's unique export
    /// stage. The caller's original selected destination (if replacement was
    /// approved) has a separate publication transaction. Never replace an
    /// existing book or alias just because its filename matches this run.
    fn publish(&self, tmp: &Path, target: &Path, file: &crate::storage::File) -> std::io::Result<()> {
        self.verify_temp(tmp, file)?;
        if target.parent() != Some(self.path.as_path()) {
            return Err(std::io::Error::other("PDF destination lost its parent"));
        }
        let from = tmp.file_name().ok_or_else(|| std::io::Error::other("unnamed PDF temporary"))?;
        let to = target.file_name().ok_or_else(|| std::io::Error::other("unnamed PDF destination"))?;
        let renamed = self.rename_exclusive(from, to)?;
        if !renamed {
            // Some filesystems lack exclusive rename. An actual hard link
            // also creates only an absent leaf, with no truncation or copy.
            #[cfg(unix)]
            rustix::fs::linkat(&self.file, from, &self.file, to, rustix::fs::AtFlags::empty())?;
            #[cfg(windows)]
            fs::hard_link(tmp, target)?;
            #[cfg(not(any(unix, windows)))]
            return Err(std::io::Error::other("exclusive PDF publication unavailable"));
        }
        self.verify()?;
        file.owned_path(target)?.verify()?;
        // Linking changes the inode's ctime; establish fresh exact identity
        // from the retained handle. A failed cleanup after valid publication
        // must not delete the final book or pretend it was never published.
        if !renamed {
            self.cleanup(tmp, file);
        }
        Ok(())
    }

    #[cfg(any(target_os = "linux", target_os = "android", target_os = "macos", target_os = "ios"))]
    fn rename_exclusive(&self, from: &std::ffi::OsStr, to: &std::ffi::OsStr) -> std::io::Result<bool> {
        use rustix::{
            fs::{RenameFlags, renameat_with},
            io::Errno,
        };
        match renameat_with(&self.file, from, &self.file, to, RenameFlags::NOREPLACE) {
            Ok(()) => Ok(true),
            Err(e)
                if e == Errno::NOSYS
                    || e == Errno::NOTSUP
                    || e == Errno::OPNOTSUPP
                    || (cfg!(any(target_os = "linux", target_os = "android")) && e == Errno::INVAL) =>
            {
                Ok(false)
            }
            Err(e) => Err(e.into()),
        }
    }

    #[cfg(windows)]
    #[allow(unsafe_code)]
    fn rename_exclusive(&self, from: &std::ffi::OsStr, to: &std::ffi::OsStr) -> std::io::Result<bool> {
        use std::os::windows::ffi::OsStrExt as _;
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn MoveFileExW(existing: *const u16, new: *const u16, flags: u32) -> i32;
        }
        let wide = |leaf: &std::ffi::OsStr| -> std::io::Result<Vec<u16>> {
            let mut path: Vec<u16> = self.path.join(leaf).as_os_str().encode_wide().collect();
            if path.contains(&0) {
                return Err(std::io::Error::other("invalid PDF path"));
            }
            path.push(0);
            Ok(path)
        };
        let source = wide(from)?;
        let target = wide(to)?;
        self.verify()?;
        // SAFETY: live valid, terminated UTF16 buffers; zero flags exclude
        // replacement, cross-volume copy and delayed publication.
        if unsafe { MoveFileExW(source.as_ptr(), target.as_ptr(), 0) } != 0 {
            return Ok(true);
        }
        let e = std::io::Error::last_os_error();
        match e.raw_os_error() {
            Some(50 | 120) => Ok(false), // not supported / not implemented
            _ => Err(e),
        }
    }

    #[cfg(not(any(target_os = "linux", target_os = "android", target_os = "macos", target_os = "ios", windows)))]
    fn rename_exclusive(&self, _: &std::ffi::OsStr, _: &std::ffi::OsStr) -> std::io::Result<bool> {
        Ok(false)
    }
}

struct PdfWriting {
    tmp: PathBuf,
    reservation: crate::storage::File,
    writer: formats::PdfWriter<std::io::BufWriter<crate::storage::File>>,
    poisoned: bool,
}

/// Several artworks as one PDF (a gallery's stack, or artworks picked, shared as a PDF): a page
/// for each, in the order they are added, each its artwork's flattened picture at its own size,
/// resolution and colours. Written into an exclusively reserved sibling a page at a time and
/// published create-only by [`PdfBook::finish`]. An unfinished or failed writer releases only its
/// own verified temporary; an unrelated file at any name is never removed.
#[derive(uniffi::Object)]
pub struct PdfBook {
    path: PathBuf,
    parent: PdfDirectory,
    quality: u8,
    /// The exclusive reservation and streaming writer, until finished.
    writing: parking_lot::Mutex<Option<PdfWriting>>,
}

#[uniffi::export]
impl PdfBook {
    /// A PDF to be created at an absent `path`, its pictures kept exactly
    /// at `quality` 100, as JPEG below it. A caller replacing a user-selected
    /// file must first export into its own private stage and publish separately.
    #[uniffi::constructor]
    pub fn create(path: String, quality: u8) -> Result<Arc<PdfBook>, MobileError> {
        Self::create_with_names(Path::new(&path), quality, crate::gallery::fresh_name)
            .map_err(|e| file_error(crate::message!("saving"), e))
    }

    /// The flattened picture of the artwork open in `session` (made ready to draw offscreen) as
    /// the next page.
    pub fn add(&self, session: Arc<CanvasSession>) -> Result<(), MobileError> {
        let run = session.begin_export("a page of a PDF");
        let added = (|| {
            let (p, _) = session.picture(&run)?;
            let (icc, inks) = file_colours(&p.doc);
            run.stage("encoding", "")?;
            let picture = formats::PdfPicture::new(p.width, p.height, &p.composite, self.quality, inks.as_ref());
            let dpi = p.doc.dpi;
            drop(p);
            run.stage("writing", "")?;
            self.append_page(&picture, dpi, &icc).map_err(|e| file_error(crate::message!("saving"), e))?;
            session.exported(1.0);
            Ok(())
        })();
        run.end(added, |()| String::new())
    }

    /// How many pages it has.
    pub fn pages(&self) -> u32 {
        self.writing.lock().as_ref().map_or(0, |w| w.writer.pages() as u32)
    }

    /// Ends the PDF and puts it in its place.
    pub fn finish(&self) -> Result<(), MobileError> {
        let Some(PdfWriting { tmp, reservation, writer, poisoned }) = self.writing.lock().take() else {
            return Err(file_error(crate::message!("saving"), crate::tr("the PDF is finished")));
        };
        let ended = if poisoned {
            drop(writer);
            Err(std::io::Error::other("the PDF had an incomplete page write"))
        } else {
            writer.finish().and_then(|mut out| {
                use std::io::Write;
                out.flush()?;
                out.into_inner().map_err(std::io::IntoInnerError::into_error)?.sync_new(&tmp)
            })
        };
        if let Err(e) = ended.and_then(|()| self.parent.publish(&tmp, &self.path, &reservation)) {
            self.parent.cleanup(&tmp, &reservation);
            return Err(file_error(crate::message!("saving"), e));
        }
        Ok(())
    }
}

impl PdfBook {
    fn create_with_names(
        path: &Path,
        quality: u8,
        mut next_name: impl FnMut() -> String,
    ) -> std::io::Result<Arc<Self>> {
        let leaf = path.file_name().ok_or_else(|| std::io::Error::other("unnamed PDF destination"))?;
        let parent =
            PdfDirectory::capture(path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new(".")))?;
        let path = parent.path.join(leaf);
        match fs::symlink_metadata(&path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Ok(_) => {
                return Err(std::io::Error::new(std::io::ErrorKind::AlreadyExists, "PDF destination already exists"));
            }
            Err(e) => return Err(e),
        }
        for _ in 0..128 {
            let name = next_name();
            if !crate::gallery::is_fresh_name(&name) {
                return Err(std::io::Error::other("invalid PDF temporary name"));
            }
            // Independent of the chosen filename length (or extension).
            let tmp = parent.path.join(format!(".menrva-pdf-{name}.tmp"));
            let leaf = tmp.file_name().ok_or_else(|| std::io::Error::other("unnamed PDF temporary"))?;
            let reservation = match parent.reserve(leaf) {
                Ok(file) => file,
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            };
            let writer = parent
                .verify_temp(&tmp, &reservation)
                .and_then(|()| reservation.clone_writer())
                .and_then(|file| formats::PdfWriter::new(std::io::BufWriter::new(file)));
            match writer {
                Ok(writer) => {
                    return Ok(Arc::new(Self {
                        path,
                        parent,
                        quality: quality.min(100),
                        writing: parking_lot::Mutex::new(Some(PdfWriting {
                            tmp,
                            reservation,
                            writer,
                            poisoned: false,
                        })),
                    }));
                }
                Err(e) => {
                    parent.cleanup(&tmp, &reservation);
                    return Err(e);
                }
            }
        }
        Err(std::io::Error::new(std::io::ErrorKind::AlreadyExists, "PDF temporary namespace exhausted"))
    }

    fn append_page(&self, picture: &formats::PdfPicture, dpi: f32, icc: &[u8]) -> std::io::Result<()> {
        let mut writing = self.writing.lock();
        let Some(writing) = writing.as_mut() else {
            return Err(std::io::Error::other(crate::tr("the PDF is finished")));
        };
        if writing.poisoned {
            return Err(std::io::Error::other("the PDF had an incomplete page write"));
        }
        // Rendering errors before this function may leave a page out as before.
        // Once an IO error interrupts the stream, its offsets cannot be trusted.
        // Never publish a partially written book just because later pages succeed.
        if let Err(e) = writing.writer.page(picture, dpi, icc) {
            writing.poisoned = true;
            return Err(e);
        }
        Ok(())
    }
}

impl Drop for PdfBook {
    fn drop(&mut self) {
        if let Some(PdfWriting { tmp, reservation, writer, .. }) = self.writing.get_mut().take() {
            drop(writer);
            self.parent.cleanup(&tmp, &reservation);
        }
    }
}

#[cfg(test)]
mod pdf_book_custody_tests {
    use super::*;

    fn root() -> PathBuf {
        let root = std::env::temp_dir().join(format!("menrva-pdf-book-{}", crate::gallery::fresh_name()));
        fs::create_dir(&root).unwrap();
        root
    }

    fn page(book: &PdfBook, w: u32, h: u32) {
        let p = formats::PdfPicture::new(w, h, &[13, 92, 175, 255].repeat((w * h) as usize), 100, None);
        book.append_page(&p, 72.0, &[]).unwrap();
    }

    fn tmp(book: &PdfBook) -> PathBuf {
        book.writing.lock().as_ref().unwrap().tmp.clone()
    }

    #[test]
    fn group_pdf_exclusive_sibling_collisions_and_two_books_keep_exact_bytes_and_page_order() {
        let root = root();
        let path = root.join("Study.pdf");
        let first = crate::gallery::fresh_name();
        let second = crate::gallery::fresh_name();
        let third = crate::gallery::fresh_name();
        let regular = root.join(format!(".menrva-pdf-{first}.tmp"));
        fs::write(&regular, b"unrelated regular sentinel").unwrap();
        let link = root.join(format!(".menrva-pdf-{second}.tmp"));
        #[cfg(unix)]
        std::os::unix::fs::symlink(&regular, &link).unwrap();
        #[cfg(not(unix))]
        fs::write(&link, b"unrelated second sentinel").unwrap();
        let mut names = [first, second, third.clone()].into_iter();
        let a = PdfBook::create_with_names(&path, 100, || names.next().unwrap()).unwrap();
        assert_eq!(tmp(&a), root.join(format!(".menrva-pdf-{third}.tmp")));
        let b = PdfBook::create(path.to_string_lossy().into_owned(), 100).unwrap();
        assert_ne!(tmp(&a), tmp(&b));
        page(&a, 2, 4);
        page(&a, 5, 3);
        page(&b, 9, 2);
        assert!(!path.exists());
        a.finish().unwrap();
        let bytes = fs::read(&path).unwrap();
        let pdf = String::from_utf8_lossy(&bytes);
        assert!(pdf.contains("/Count 2"));
        assert!(pdf.find("/MediaBox [0 0 2.00 4.00]").unwrap() < pdf.find("/MediaBox [0 0 5.00 3.00]").unwrap());
        // A subsequent book may not overwrite the already published page tree.
        assert!(b.finish().is_err());
        assert_eq!(fs::read(&path).unwrap(), bytes);
        assert!(PdfBook::create(path.to_string_lossy().into_owned(), 100).is_err());
        assert_eq!(fs::read(&regular).unwrap(), b"unrelated regular sentinel");
        #[cfg(unix)]
        {
            assert!(fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
            assert_eq!(fs::read(&link).unwrap(), b"unrelated regular sentinel");
        }
        #[cfg(not(unix))]
        assert_eq!(fs::read(&link).unwrap(), b"unrelated second sentinel");
        let names = fs::read_dir(&root).unwrap().collect::<Result<Vec<_>, _>>().unwrap();
        assert_eq!(names.len(), 3, "only the two sentinels and committed PDF remain");
        drop(a);
        drop(b);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn group_pdf_replaced_temporary_refuses_finish_and_drop_without_touching_substitute() {
        let root = root();
        for finish in [false, true] {
            let path = root.join(if finish { "finish.pdf" } else { "cancel.pdf" });
            let book = PdfBook::create(path.to_string_lossy().into_owned(), 100).unwrap();
            page(&book, 3, 2);
            let proposed = tmp(&book);
            let moved = proposed.with_extension("moved");
            fs::rename(&proposed, &moved).unwrap();
            fs::write(&proposed, b"unrelated replacement").unwrap();
            if finish {
                assert!(book.finish().is_err());
            }
            drop(book);
            assert!(moved.is_file());
            assert_eq!(fs::read(&proposed).unwrap(), b"unrelated replacement");
            assert!(!path.exists());
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn group_pdf_failed_writer_and_changed_destination_preserve_previous_file() {
        let _guard = crate::storage::simulated::ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        crate::storage::simulated::fresh();
        let root = root();
        let path = root.join("full.pdf");
        let disk = crate::storage::FullDisk::at(&root, 0);
        let book = PdfBook::create(path.to_string_lossy().into_owned(), 100).unwrap();
        let owned = tmp(&book);
        // The buffered header may succeed; the actual core simulated write
        // fails on finish, never publishing a truncated PDF.
        assert!(book.finish().is_err());
        assert!(!owned.exists() && !path.exists());
        drop(book);
        drop(disk);
        let book = PdfBook::create(path.to_string_lossy().into_owned(), 100).unwrap();
        page(&book, 2, 2);
        let owned = tmp(&book);
        fs::write(&path, b"late occupant").unwrap();
        assert!(book.finish().is_err());
        assert_eq!(fs::read(&path).unwrap(), b"late occupant");
        assert!(!owned.exists());
        drop(book);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn group_pdf_partial_page_write_poison_cannot_publish_even_when_disk_recovers() {
        let _guard = crate::storage::simulated::ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        crate::storage::simulated::fresh();
        let root = root();
        let path = root.join("partial.pdf");
        let disk = crate::storage::FullDisk::at(&root, 64);
        let book = PdfBook::create(path.to_string_lossy().into_owned(), 100).unwrap();
        let owned = tmp(&book);
        let mut x = 0x1234_5678u32;
        let bytes: Vec<_> = (0..128 * 128 * 4)
            .map(|i| {
                x ^= x << 13;
                x ^= x >> 17;
                x ^= x << 5;
                if i % 4 == 3 { 255 } else { x as u8 }
            })
            .collect();
        let large = formats::PdfPicture::new(128, 128, &bytes, 100, None);
        // Actual compressed page exceeds buffer and the simulated disk's
        // write budget, proving the stream was interrupted mid-page.
        assert!(book.append_page(&large, 72.0, &[]).is_err());
        assert!(book.writing.lock().as_ref().unwrap().poisoned);
        drop(disk);
        let next = formats::PdfPicture::new(1, 1, &[1, 2, 3, 255], 100, None);
        assert!(book.append_page(&next, 72.0, &[]).is_err());
        assert!(book.finish().is_err());
        assert!(!path.exists() && !owned.exists());
        drop(book);
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn group_pdf_replaced_parent_never_redirects_publication_or_cleanup() {
        let root = root();
        let parent = root.join("share");
        fs::create_dir(&parent).unwrap();
        let path = parent.join("book.pdf");
        let book = PdfBook::create(path.to_string_lossy().into_owned(), 100).unwrap();
        page(&book, 3, 2);
        let old_tmp = tmp(&book);
        let moved = root.join("moved");
        fs::rename(&parent, &moved).unwrap();
        fs::create_dir(&parent).unwrap();
        fs::write(&old_tmp, b"foreign in new directory").unwrap();
        assert!(book.finish().is_err());
        assert!(!path.exists() && !moved.join("book.pdf").exists());
        assert!(moved.join(old_tmp.file_name().unwrap()).exists());
        assert_eq!(fs::read(old_tmp).unwrap(), b"foreign in new directory");
        drop(book);
        fs::remove_dir_all(root).unwrap();
    }
}

/// The signature kept in the artwork's folder `dir` (about/signature.json): its strokes, each the
/// x, y of its points across the signature's box (0..1); none if there is none.
#[uniffi::export]
pub fn read_signature(dir: String) -> Vec<Vec<f32>> {
    let file = Path::new(&dir).join("about").join("signature.json");
    let read: Option<Vec<Vec<f32>>> = fs::read(file).ok().and_then(|b| serde_json::from_slice(&b).ok());
    read.unwrap_or_default()
}

/// Keeps `strokes` as the signature in the artwork's folder `dir` (see [`read_signature`]).
#[uniffi::export]
pub fn write_signature(dir: String, strokes: Vec<Vec<f32>>) -> Result<(), MobileError> {
    let about = Path::new(&dir).join("about");
    fs::create_dir_all(&about).map_err(|e| file_error(crate::message!("keeping the signature"), e))?;
    let json = serde_json::to_string(&strokes).map_err(|e| file_error(crate::message!("keeping the signature"), e))?;
    write_atomically(&about.join("signature.json"), |p| {
        crate::storage::write(p, &json).map_err(|e| file_error(crate::message!("keeping the signature"), e))
    })
}

/// Keeps an explicitly edited signature. None means the user did not touch the signature, even
/// if its old file could not be read or decoded; do not create, replace or repair anything then.
/// An empty Some is the user's explicit clear. The artwork's folder must still exist.
#[uniffi::export]
pub fn write_signature_edit(dir: String, strokes: Option<Vec<Vec<f32>>>) -> Result<(), MobileError> {
    let Some(strokes) = strokes else { return Ok(()) };
    let saving = |e| file_error(crate::message!("keeping the signature"), e);
    if !fs::symlink_metadata(&dir).map_err(saving)?.file_type().is_dir() {
        return Err(saving(std::io::Error::from(std::io::ErrorKind::NotADirectory)));
    }
    write_signature(dir, strokes)
}

/// Keeps the picture `bytes` as the author's photo in the artwork's folder `dir`, in the old
/// one's place only once written whole.
#[uniffi::export]
pub fn write_photo(dir: String, bytes: Vec<u8>) -> Result<(), MobileError> {
    let about = Path::new(&dir).join("about");
    fs::create_dir_all(&about).map_err(|e| file_error(crate::message!("keeping the photo"), e))?;
    write_atomically(&about.join("photo.jpg"), |p| {
        crate::storage::write(p, &bytes).map_err(|e| file_error(crate::message!("keeping the photo"), e))
    })
}

/// The table showing a CMYK canvas's colours as its press prints them (in Display P3, as its
/// pictures carry), if it is one.
pub(crate) fn proof_table(doc: &Document) -> Option<menrva_engine::cms::Lut> {
    use menrva_engine::cms::{Lut, builtin};
    let press = doc.press()?;
    Some(Lut::build(&doc.rgb_profile(), &builtin(menrva_engine::profile::Profile::DisplayP3), Some(&press), 33))
}

/// What a layered or print file of the canvas carries: the profile, and for a CMYK canvas the
/// table to its press's inks.
fn file_colours(doc: &Document) -> (Vec<u8>, Option<menrva_engine::cms::Lut>) {
    match doc.press() {
        Some(press) => {
            let inks = menrva_engine::cms::Lut::build(&doc.rgb_profile(), &press, None, 33);
            (press.bytes.to_vec(), Some(inks))
        }
        None => (doc.picture_icc(), None),
    }
}

/// What an export reads from the canvas first: the flattened picture (straight alpha) and the
/// document. The layers are read as the file is written (see [`ExportLayers`]).
struct Pictures {
    width: u32,
    height: u32,
    doc: Document,
    composite: Vec<u8>,
}

impl CanvasSession {
    /// The layers `wanted` picks out each as a PNG in folder `dir`; returns the files' paths.
    fn write_layer_pngs(
        &self,
        run: &crate::export_run::ExportRun<'_>,
        dir: String,
        wanted: impl Fn(&Document, LayerId) -> bool,
    ) -> Result<Vec<String>, MobileError> {
        let (p, edits) = self.picture(run)?;
        drop(p.composite);
        let icc = p.doc.picture_icc();
        let proof = proof_table(&p.doc);
        let dir = PathBuf::from(dir);
        fs::create_dir_all(&dir).map_err(|e| file_error(crate::message!("making the folder"), e))?;
        let mut paths = Vec::new();
        let mut used = std::collections::HashSet::new();
        // each read and written in turn
        let chosen: Vec<&menrva_engine::document::Layer> =
            p.doc.layers().iter().filter(|l| l.kind == LayerKind::Paint && wanted(&p.doc, l.id)).collect();
        let reader = ExportLayers::new(self, run, edits, chosen.len(), (0.1, 1.0));
        for l in chosen {
            let rgba = &reader.straight(l.id)?;
            let base: String =
                l.name.chars().map(|c| if c.is_alphanumeric() || " _-".contains(c) { c } else { '_' }).collect();
            let base = if base.trim().is_empty() { "Layer".to_owned() } else { base.trim().to_owned() };
            let mut name = base.clone();
            let mut n = 2;
            while !used.insert(name.clone()) {
                name = format!("{base} {n}");
                n += 1;
            }
            let path = dir.join(format!("{name}.png"));
            let proofed = proof.as_ref().map(|table| {
                let mut px = rgba.clone();
                table.apply_rgba(&mut px, false);
                px
            });
            write_atomically(&path, |f| write_png(f, p.width, p.height, proofed.as_ref().unwrap_or(rgba), &icc))?;
            paths.push(path.to_string_lossy().into_owned());
        }
        self.exported(1.0);
        Ok(paths)
    }

    /// The flattened picture an export writes (straight alpha), with the document as it is and
    /// its edits then (see [`ExportLayers`]).
    fn picture(&self, run: &crate::export_run::ExportRun<'_>) -> Result<(Pictures, u64), MobileError> {
        self.exported(0.0);
        run.stage("waiting for the canvas", "")?;
        let mut guard = self.shared.lock_finished_for_export(run)?;
        let st = &mut *guard;
        st.finish_stroke();
        st.settle();
        let (w, h) = (st.doc.width(), st.doc.height());
        run.say(&format!("{w}×{h}, {} layers", st.doc.layers().len()));
        let (Some(canvas), Some(gpu)) = (st.canvas.as_mut(), st.gpu.as_ref()) else {
            return Err(file_error(crate::message!("reading the picture"), crate::tr("the canvas is not shown yet")));
        };
        run.stage("reading the picture", "")?;
        canvas.render_finished(gpu, &mut st.doc);
        let mut composite =
            canvas.read_composite(gpu).map_err(|e| file_error(crate::message!("reading the picture"), e))?;
        straighten(&mut composite);
        self.exported(0.1);
        Ok((Pictures { width: w, height: h, doc: st.doc.clone(), composite }, st.edits()))
    }
}

/// Where a PSD's layer's pixels are read from as it is written: a paint layer (and its mask, if
/// it has one shown), or the background colour.
enum PsdFrom {
    Layer(LayerId, Option<LayerId>),
    Background,
    /// A group's start or end: no pixels.
    Nothing,
}

impl PsdFrom {
    /// How many layers the canvas reads back for it.
    fn reads(&self) -> usize {
        match self {
            PsdFrom::Layer(_, mask) => 1 + usize::from(mask.is_some()),
            _ => 0,
        }
    }
}

/// The PSD's layers, top first: groups as a start, their layers and an end; masks with their
/// layers; the background colour, when shown, at the bottom. Their pixels are read as the file is
/// written, from where the second list says (by place).
fn psd_layers(doc: &Document) -> (Vec<PsdLayer<'_>>, Vec<PsdFrom>) {
    let end = || PsdLayer {
        name: "",
        kind: PsdKind::GroupEnd,
        opacity: 1.0,
        visible: true,
        blend: BlendMode::Normal,
        clipped: false,
    };
    let (mut out, mut from) = (Vec::new(), Vec::new());
    let mut open: Vec<LayerId> = Vec::new();
    for l in doc.layers().iter().rev() {
        if l.kind == LayerKind::Mask {
            continue;
        }
        while let Some(&g) = open.last() {
            if doc.is_inside(l.id, g) {
                break;
            }
            open.pop();
            out.push(end());
            from.push(PsdFrom::Nothing);
        }
        let kind = match l.kind {
            LayerKind::Group => {
                open.push(l.id);
                from.push(PsdFrom::Nothing);
                PsdKind::GroupStart { open: !l.collapsed }
            }
            _ => {
                let mask = doc.mask_of(l.id).filter(|m| doc.layer(*m).is_some_and(|m| m.visible));
                from.push(PsdFrom::Layer(l.id, mask));
                PsdKind::Read { masked: mask.is_some() }
            }
        };
        out.push(PsdLayer {
            name: &l.name,
            kind,
            opacity: l.opacity,
            visible: l.visible,
            blend: l.blend,
            clipped: l.clipped,
        });
    }
    for _ in open {
        out.push(end());
        from.push(PsdFrom::Nothing);
    }
    if doc.background_visible {
        out.push(PsdLayer {
            name: "Background",
            kind: PsdKind::Read { masked: false },
            opacity: 1.0,
            visible: true,
            blend: BlendMode::Normal,
            clipped: false,
        });
        from.push(PsdFrom::Background);
    }
    (out, from)
}

/// Reads an open artwork's layers for an export as its file is written, a layer at a time, the
/// session held only while each is read back: an artwork of many layers is never all in memory
/// at once, and nothing waits on the whole export. A layer read after the artwork changed fails
/// the export (its file would show the artwork partly as it was and partly as it is).
struct ExportLayers<'a> {
    session: &'a CanvasSession,
    /// The export it reads for: its stage is each layer read, and Cancel stops it before the next.
    run: &'a crate::export_run::ExportRun<'a>,
    /// The artwork's edits when the export began.
    edits: u64,
    /// How many layers it reads, how many it has, and the share of the export's progress their
    /// reading takes (from, to).
    count: usize,
    done: std::cell::Cell<usize>,
    progress: (f32, f32),
    /// Whether it tells the export's progress (not for a package made for a plugin's folder).
    tells: bool,
}

impl<'a> ExportLayers<'a> {
    fn new(
        session: &'a CanvasSession,
        run: &'a crate::export_run::ExportRun<'a>,
        edits: u64,
        count: usize,
        progress: (f32, f32),
    ) -> ExportLayers<'a> {
        ExportLayers { session, run, edits, count, done: std::cell::Cell::new(0), progress, tells: true }
    }

    /// Layer `id`'s pixels as the canvas has them (premultiplied RGBA8, the canvas's size).
    fn premultiplied(&self, id: LayerId) -> Result<Vec<u8>, MobileError> {
        self.run.stage("reading layers", format!("{} of {}", self.done.get() + 1, self.count))?;
        let pixels = {
            let mut guard = self.session.shared.lock_for_export(self.run)?;
            let st = &mut *guard;
            if st.edits() != self.edits {
                return Err(file_error(
                    crate::message!("reading a layer"),
                    crate::tr("the artwork changed while it was exported"),
                ));
            }
            let (Some(canvas), Some(gpu)) = (st.canvas.as_ref(), st.gpu.as_ref()) else {
                return Err(file_error(crate::message!("reading a layer"), crate::tr("the canvas is not shown yet")));
            };
            canvas.read_layer(gpu, id).map_err(|e| file_error(crate::message!("reading a layer"), e))?
        };
        let done = self.done.get() + 1;
        self.done.set(done);
        let (from, to) = self.progress;
        if self.tells {
            self.session.exported(from + (to - from) * done.min(self.count) as f32 / self.count.max(1) as f32);
        }
        // what comes after each layer is the file's writing, until the next layer is read
        self.run.stage("writing the file", "")?;
        Ok(pixels)
    }

    /// Layer `id`'s pixels with straight alpha.
    fn straight(&self, id: LayerId) -> Result<Vec<u8>, MobileError> {
        let mut pixels = self.premultiplied(id)?;
        straighten(&mut pixels);
        Ok(pixels)
    }

    /// Mask `id`'s grey, a byte a pixel.
    fn grey(&self, id: LayerId) -> Result<Vec<u8>, MobileError> {
        let rgba = self.premultiplied(id)?;
        Ok(rgba.as_chunks::<4>().0.iter().map(|&p| menrva_engine::document::mask_grey(p)).collect())
    }
}

impl menrva_engine::native::LayerPixels for ExportLayers<'_> {
    fn pixels(&self, id: LayerId) -> std::io::Result<Option<std::borrow::Cow<'_, [u8]>>> {
        Ok(Some(std::borrow::Cow::Owned(self.premultiplied(id)?)))
    }
}

impl From<MobileError> for std::io::Error {
    fn from(e: MobileError) -> std::io::Error {
        std::io::Error::other(e.to_string())
    }
}

/// Writes `path` with `write`, given the file (buffered) to write into, as [`write_atomically`]
/// does: a file that couldn't be written whole is never left there.
fn write_file_atomically(
    path: &Path,
    write: impl FnOnce(&mut std::io::BufWriter<crate::storage::File>) -> std::io::Result<()>,
) -> Result<(), MobileError> {
    write_atomically(path, |tmp| {
        let file = crate::storage::create(tmp).map_err(|e| file_error(crate::message!("saving"), e))?;
        let mut out = std::io::BufWriter::new(file);
        write(&mut out).map_err(|e| file_error(crate::message!("saving"), e))?;
        out.into_inner().map(drop).map_err(|e| file_error(crate::message!("saving"), e.into_error()))
    })
}

/// Where layer `id`'s thumbnail is kept, beside its pixels.
fn layer_thumbnail_path(dir: &Path, id: LayerId) -> PathBuf {
    dir.join("layers").join(format!("{}.thumb.png", id.0))
}

/// The layer's thumbnail kept with its artwork at `path`, scaled down to fit `max_side`; none if
/// it can't be read (the Layers panel then waits for the canvas, as without one).
pub(crate) fn read_layer_thumbnail(path: &Path, max_side: u32) -> Option<crate::layers::ThumbnailImage> {
    let bytes = fs::read(path).ok()?;
    let (w, h) = {
        let reader = png::Decoder::new(std::io::Cursor::new(&bytes)).read_info().ok()?;
        (reader.info().width, reader.info().height)
    };
    if w == 0 || h == 0 || w.max(h) > LAYER_THUMBNAIL_SIDE {
        return None;
    }
    let rgba = decode_png(std::io::Cursor::new(&bytes), w, h).ok()?;
    let (width, height, rgba) = premultiplied_thumbnail(&rgba, w, h, max_side.max(1));
    Some(crate::layers::ThumbnailImage { width, height, rgba })
}

/// The admitted paint kept off the canvas, with its exact saved hash and
/// canvas bounds. Only actual absence before opening or successfully read
/// damaged bytes permit the existing partial recovery; read refusal,
/// including disappearance after observation, does not establish either.
fn read_outside(
    dir: &Path,
    id: LayerId,
    hash: u64,
    bounds: menrva_engine::geom::IRect,
) -> std::io::Result<Option<menrva_engine::outside::Paint>> {
    let path = outside_path(dir, id, hash);
    let before = match fs::symlink_metadata(&path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            log::warn!("layer {}'s paint off the canvas left out: file absent", id.0);
            return Ok(None);
        }
        Err(e) => return Err(e),
    };
    #[cfg(test)]
    recovery_read_hook::reading(&path)?;
    // Keep the observed length as the existing format's read budget, and
    // check exact opened-file bytes, EOF and named owner before decoding.
    let bytes = native_backup::read_exact_file(&path, before.len()).map_err(std::io::Error::other)?;
    let paint =
        (pixels_hash(&bytes) == hash).then(|| menrva_engine::outside::Paint::decode(&bytes, bounds, hash)).flatten();
    if paint.is_none() {
        log::warn!("layer {}'s paint off the canvas left out: the file is damaged", id.0);
    }
    Ok(paint)
}

/// Where layer `id`'s paint kept off the canvas is saved, named by its hash `hash` (a new file
/// each time it changes, so an earlier save's stays whole until the document no longer names it).
fn outside_path(dir: &Path, id: LayerId, hash: u64) -> PathBuf {
    dir.join("layers").join(format!("{}-{hash:016x}.outside", id.0))
}

pub(crate) fn layer_path(dir: &Path, id: LayerId) -> PathBuf {
    dir.join("layers").join(format!("{}.png", id.0))
}

/// Actual absence of a store is normal. If its named file was observed,
/// a refused read (including disappearance during the read) must not be
/// reported as an absent material owner. Read exact regular-file bytes
/// with the existing bounded reader; retain the prior encoded length
/// rather than imposing a different store-format size limit here.
fn read_saved_layer_store(path: &Path) -> std::io::Result<Option<Vec<u8>>> {
    let before = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    #[cfg(test)]
    recovery_read_hook::reading(path)?;
    native_backup::read_exact_file(path, before.len()).map(Some).map_err(std::io::Error::other)
}

/// Where a plugin's layer's data is kept, beside its pixels.
pub(crate) fn layer_data_path(dir: &Path, id: LayerId) -> PathBuf {
    dir.join("layers").join(format!("{}.layerdata", id.0))
}

/// Prefer the actual current plugin data name, but only fall back to the
/// historical name when its absence was genuinely observed. Unavailable
/// metadata or a non-regular current member does not establish absence.
fn current_layer_data_present(path: &Path) -> std::io::Result<bool> {
    #[cfg(test)]
    recovery_read_hook::reading(path)?;
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_file() => {
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt as _;
                if meta.file_attributes() & 0x400 != 0 {
                    return Err(std::io::Error::other("current plugin layer data identity unavailable")); // i18n: literal — internal custody diagnostic
                }
            }
            Ok(true)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
        Ok(_) => Err(std::io::Error::other("current plugin layer data is not a regular file")), // i18n: literal — internal custody diagnostic
    }
}

/// Where earlier versions kept it: read when the file above isn't there, and left until a save
/// writes that.
fn old_layer_data_path(dir: &Path, id: LayerId) -> PathBuf {
    dir.join("layers").join(format!("{}.vector", id.0))
}

/// What the apps say when saving an artwork failed for `reason` (a save's error).
#[uniffi::export]
pub fn save_failure_said(reason: String) -> String {
    if crate::storage::says_full(&reason) {
        crate::tr(crate::storage::NO_ROOM).to_owned()
    } else {
        crate::tr("This artwork couldn't be saved.").to_owned()
    }
}

/// Writes `path` through its own newly reserved temporary and renames it
/// into place. A refused write or rename releases only this write's file.
pub(crate) fn write_atomically(
    path: &Path,
    write: impl FnOnce(&Path) -> Result<(), MobileError>,
) -> Result<(), MobileError> {
    let saving = |e| file_error(crate::message!("saving"), e);
    let mut reserved = None;
    for _ in 0..128 {
        // A UUID avoids even cross-run stale-name reuse; create_new is the
        // actual no-clobber ownership boundary. This is not a saved-artwork
        // recovery name (<name>.<n>.tmp).
        let tmp = path.with_extension(format!("{}.tmp", crate::gallery::fresh_name()));
        match crate::storage::create_new(&tmp) {
            Ok(file) => {
                reserved = Some((tmp, file));
                break;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(saving(e)),
        }
    }
    let (tmp, reservation) = reserved.ok_or_else(|| {
        saving(std::io::Error::new(std::io::ErrorKind::AlreadyExists, "temporary namespace exhausted"))
    })?;
    let result = write(&tmp);
    // Establish identity from the still-open reservation after the writer's
    // final metadata change, not from whatever now occupies its pathname.
    let owned = reservation.owned_path(&tmp);
    if let Err(e) = result {
        if let Ok(owned) = owned
            && let Err(cleanup) = owned.remove()
        {
            log::warn!("leaving refused write's temporary alone: {cleanup}");
        }
        return Err(e);
    }
    let owned = owned.map_err(saving)?;
    owned.verify().map_err(saving)?;
    if let Err(e) = fs::rename(&tmp, path) {
        if let Err(cleanup) = owned.remove() {
            log::warn!("leaving refused rename's temporary alone: {cleanup}");
        }
        return Err(saving(crate::storage::noted(e)));
    }
    Ok(())
}

/// The number of the next write beside a file: each its own, one after another in this run.
fn next_write() -> Option<u64> {
    use std::sync::atomic::Ordering::Relaxed;
    static WRITES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    WRITES.try_update(Relaxed, Relaxed, |n| n.checked_add(1)).ok()
}

/// First-save recovery selects numeric ordinals, not wall-clock times. A new
/// interrupted attempt after a restart must be later than all existing
/// numeric evidence, including files with other destination names.
fn new_save_ordinal(dir: &Path) -> std::io::Result<Option<u64>> {
    match fs::symlink_metadata(dir.join("artwork.json")) {
        Ok(_) => return Ok(None),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
        Err(e) => return Err(e),
    }
    let mut after = 0;
    for at in [dir.to_path_buf(), dir.join("layers")] {
        for entry in fs::read_dir(at)? {
            if let Some((_, n)) = entry?.file_name().to_str().and_then(staged_for) {
                after = after.max(n.checked_add(1).ok_or_else(|| {
                    std::io::Error::other("first-save ordinal exhausted") // i18n: literal — internal recovery diagnostic
                })?);
            }
        }
    }
    Ok(Some(after))
}

fn first_save_reference_path(dir: &Path, slot: usize) -> PathBuf {
    if slot == 0 {
        dir.join(crate::reference_window::REFERENCE_PICTURE)
    } else {
        dir.join(crate::reference_window::more_picture(slot - 1))
    }
}

fn first_save_reference_slot(dir: &Path, path: &Path) -> Option<usize> {
    use crate::reference_window::{MOST_REFERENCE_WINDOWS, REFERENCE_PICTURE, more_picture};
    if path.parent() != Some(dir) {
        return None;
    }
    let name = path.file_name()?.to_str()?;
    if name == REFERENCE_PICTURE {
        return Some(0);
    }
    let n = name.strip_prefix("reference-")?.strip_suffix(".png")?.parse::<usize>().ok()?;
    ((2..=MOST_REFERENCE_WINDOWS).contains(&n) && name == more_picture(n - 2)).then(|| n - 1)
}

fn first_save_reference_inventory(
    dir: &Path,
    first: u64,
    primary: &Option<Arc<Vec<u8>>>,
    more: &[Option<Arc<Vec<u8>>>],
    staged: &[StagedFile],
) -> std::io::Result<FirstSaveReferences> {
    use sha2::{Digest as _, Sha256};
    let invalid = || std::io::Error::other("invalid first-save Reference member"); // i18n: literal — internal recovery diagnostic
    if more.len() >= crate::reference_window::MOST_REFERENCE_WINDOWS {
        return Err(invalid());
    }
    let mut references: FirstSaveReferences = std::array::from_fn(|_| None);
    for (slot, picture) in std::iter::once(primary).chain(more).enumerate() {
        let Some(picture) = picture else { continue };
        let to = first_save_reference_path(dir, slot);
        let ordinal = staged
            .iter()
            .find(|file| file.to == to)
            .map(|file| {
                let name = file.tmp.path.file_name().and_then(|n| n.to_str()).ok_or_else(invalid)?;
                let (base, n) = staged_for(name).ok_or_else(invalid)?;
                if n < first || file.tmp.path.with_file_name(base) != to {
                    return Err(invalid());
                }
                Ok(n)
            })
            .transpose()?;
        let member = FirstSaveReferenceMember {
            ordinal,
            size: picture.len() as u64,
            sha256: Sha256::digest(picture.as_slice()).into(),
        };
        if ordinal.is_none() {
            // A previous partial publication can have supplied the final
            // name without a new temporary. It must be the admitted bytes.
            native_backup::verify_first_save_reference(&to, member.size, member.sha256)
                .map_err(std::io::Error::other)?;
        }
        *references.get_mut(slot).ok_or_else(invalid)? = Some(member);
    }
    for (slot, member) in references.iter().enumerate() {
        if member.is_none() {
            verify_absent_reference(&first_save_reference_path(dir, slot))?;
        }
    }
    Ok(references)
}

/// A completed staged member's observed identity; no cleanup-on-Drop, so an
/// interrupted save can still find the same numeric recovery evidence.
struct StagedTemp {
    path: PathBuf,
    owner: crate::storage::OwnedPath,
}

impl StagedTemp {
    fn verify(&self) -> Result<(), MobileError> {
        self.owner.verify().map_err(|e| file_error(crate::message!("saving"), e))
    }

    fn flush(&self) -> Result<(), MobileError> {
        self.verify()?;
        crate::storage::flush(&self.path).map_err(|e| file_error(crate::message!("saving"), e))?;
        self.verify()
    }

    fn release(self) {
        if let Err(e) = self.owner.remove() {
            log::warn!("leaving refused staged artwork member alone: {e}");
        }
    }
}

/// What a save of an artwork writes into `path` written beside it first (removed again if the write
/// fails), under a name that keeps the whole name of the file it goes to
/// (`<name>.<n>.tmp`, `n` larger for each written later): a save cut short once its document was
/// written can then be put in place (see [`finish_first_save`]).
fn stage_beside(
    path: &Path,
    first_ordinal: u64,
    write: impl FnOnce(&Path, &mut crate::storage::File) -> Result<(), MobileError>,
) -> Result<StagedTemp, MobileError> {
    stage_beside_with_ordinals(path, || next_write().and_then(|n| first_ordinal.checked_add(n)), write)
}

fn stage_beside_with_ordinals(
    path: &Path,
    mut next: impl FnMut() -> Option<u64>,
    write: impl FnOnce(&Path, &mut crate::storage::File) -> Result<(), MobileError>,
) -> Result<StagedTemp, MobileError> {
    let saving = |e| file_error(crate::message!("saving"), e);
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let mut reserved = None;
    for _ in 0..128 {
        let n = next().ok_or_else(|| saving(std::io::Error::other("staged ordinal exhausted")))?; // i18n: literal — internal recovery diagnostic
        let tmp = path.with_file_name(format!("{name}.{n}.tmp"));
        match crate::storage::create_new(&tmp) {
            Ok(file) => {
                reserved = Some((tmp, file));
                break;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(saving(e)),
        }
    }
    let (path, mut file) = reserved.ok_or_else(|| {
        saving(std::io::Error::new(std::io::ErrorKind::AlreadyExists, "staged temporary namespace exhausted")) // i18n: literal — internal recovery diagnostic
    })?;
    // The encoder writes the reservation itself, never reopens its name to
    // truncate it. Establish the receipt from that handle after encoding.
    let result = write(&path, &mut file);
    let owner = file.owned_path(&path);
    if let Err(e) = result {
        if let Ok(owner) = owner {
            StagedTemp { path, owner }.release();
        }
        return Err(e);
    }
    let staged = StagedTemp { path, owner: owner.map_err(saving)? };
    staged.verify()?;
    Ok(staged)
}

fn write_staged_png(
    out: &mut crate::storage::File,
    width: u32,
    height: u32,
    rgba: &[u8],
    icc: &[u8],
) -> Result<(), MobileError> {
    out.write_all(&png_bytes(width, height, rgba, icc)?).map_err(|e| file_error(crate::message!("saving"), e))
}

#[cfg(test)]
pub(crate) fn with_before_artwork_flush<T>(hook: impl FnOnce() + 'static, run: impl FnOnce() -> T) -> T {
    artwork_stage_tests::with_before_flush(move |_| hook(), run)
}

#[cfg(test)]
mod artwork_stage_tests {
    use super::*;
    use std::cell::RefCell;
    #[cfg(unix)]
    use std::rc::Rc;
    use std::sync::PoisonError;

    type FlushHook = Box<dyn FnOnce(&[StagedFile])>;
    thread_local! {
        static BEFORE_FLUSH: RefCell<Option<FlushHook>> = const { RefCell::new(None) };
    }

    pub(super) fn before_flush(staged: &[StagedFile]) {
        let hook = BEFORE_FLUSH.with_borrow_mut(Option::take);
        if let Some(hook) = hook {
            hook(staged);
        }
    }

    pub(super) fn with_before_flush<T>(hook: impl FnOnce(&[StagedFile]) + 'static, run: impl FnOnce() -> T) -> T {
        struct Clear;
        impl Drop for Clear {
            fn drop(&mut self) {
                BEFORE_FLUSH.with_borrow_mut(|hook| *hook = None);
            }
        }
        BEFORE_FLUSH.with_borrow_mut(|prior| {
            assert!(prior.is_none());
            *prior = Some(Box::new(hook));
        });
        let _clear = Clear;
        run()
    }

    struct Scratch(PathBuf);
    impl Scratch {
        fn new() -> Self {
            let dir = std::env::temp_dir().join(format!("menrva-artwork-stage-{}", crate::gallery::fresh_name()));
            fs::create_dir(&dir).unwrap();
            Self(dir)
        }
    }
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn write_bytes(out: &mut crate::storage::File, bytes: &[u8]) -> Result<(), MobileError> {
        out.write_all(bytes).map_err(|e| file_error(crate::message!("saving"), e))
    }

    #[test]
    fn artwork_stage_reservation_preserves_collisions_and_releases_only_owned_partial_write() {
        let _one = crate::storage::simulated::ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        crate::storage::simulated::fresh();
        let root = Scratch::new();
        let path = root.0.join("artwork.json");
        fs::write(&path, b"last committed artwork").unwrap();
        let collision = path.with_file_name("artwork.json.3.tmp");
        fs::write(&collision, b"older recovery evidence").unwrap();
        let next = path.with_file_name("artwork.json.4.tmp");
        let mut names = [3, 4].into_iter();
        let disk = crate::storage::FullDisk::at(&root.0, 3);
        assert!(
            stage_beside_with_ordinals(&path, || names.next(), |_, out| write_bytes(out, b"new revision")).is_err()
        );
        assert!(disk.refused() > 0);
        assert_eq!(fs::read(&collision).unwrap(), b"older recovery evidence");
        assert_eq!(fs::read(&path).unwrap(), b"last committed artwork");
        assert!(!next.exists(), "only the failed reservation is removed");
        disk.make_room(100);
        let mut names = [3, 4].into_iter();
        let staged =
            stage_beside_with_ordinals(&path, || names.next(), |_, out| write_bytes(out, b"new revision")).unwrap();
        assert_eq!(staged.path, next);
        staged.flush().unwrap();
        fs::rename(&staged.path, &path).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"new revision");
        assert_eq!(fs::read(&collision).unwrap(), b"older recovery evidence");
        assert!(!next.exists());
        drop(disk);
        crate::storage::simulated::fresh();
    }

    #[cfg(unix)]
    #[test]
    fn artwork_stage_writes_exclusively_opened_file_and_refuses_substituted_name() {
        use std::os::unix::fs::symlink;
        let root = Scratch::new();
        let path = root.0.join("artwork.json");
        fs::write(&path, b"last committed artwork").unwrap();
        let link = path.with_file_name("artwork.json.3.tmp");
        symlink(&path, &link).unwrap();
        for (ordinal, fail) in [(4, false), (5, true)] {
            let displaced = root.0.join(format!("displaced-{ordinal}"));
            let next = path.with_file_name(format!("artwork.json.{ordinal}.tmp"));
            let mut names = [3, ordinal].into_iter();
            let result = stage_beside_with_ordinals(
                &path,
                || names.next(),
                |temp, out| {
                    assert_eq!(temp, next);
                    // The real writer has its own admitted handle, before any
                    // payload has been written. Replace only its directory entry.
                    fs::rename(temp, &displaced).unwrap();
                    fs::write(temp, b"foreign temporary").unwrap();
                    write_bytes(out, b"our encoded bytes")?;
                    if fail {
                        return Err(file_error(crate::message!("saving"), std::io::Error::other("controlled refusal"))); // i18n: literal — native fixture
                    }
                    Ok(())
                },
            );
            assert!(result.is_err());
            assert_eq!(fs::read(&next).unwrap(), b"foreign temporary");
            assert_eq!(fs::read(&displaced).unwrap(), b"our encoded bytes");
            assert_eq!(fs::read(&path).unwrap(), b"last committed artwork");
            assert!(fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
        }
    }

    fn painted(name: &str, rgba: &[u8]) -> Arc<CanvasSession> {
        CanvasSession::from_image(
            crate::layers::ThumbnailImage { width: 8, height: 8, rgba: rgba.to_vec() },
            name.into(),
        )
    }

    #[cfg(unix)]
    #[test]
    fn actual_artwork_save_refuses_replaced_stage_before_any_publication_and_retries_exact_pixels() {
        let _one = crate::storage::simulated::ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        crate::storage::simulated::fresh();
        let root = Scratch::new();
        let dir = root.0.join("artwork");
        let path = dir.to_string_lossy().into_owned();
        let old = [120u8, 20, 40, 255].repeat(64);
        let new = [40u8, 60, 170, 255].repeat(64);
        let original = painted("Prior artwork", &old); // i18n: literal — native fixture title
        original.save(path.clone()).unwrap();
        let id = original.shared.lock().doc.current();
        drop(original);
        let doc = fs::read(dir.join("artwork.json")).unwrap();
        let layer = layer_path(&dir, id);
        let png = fs::read(&layer).unwrap();
        let changed = painted("New artwork", &new); // i18n: literal — native fixture title
        assert_eq!(changed.shared.lock().doc.current(), id);
        let receipt = Rc::new(RefCell::new(None));
        let found = Rc::clone(&receipt);
        let preserved = root.0.join("encoded-new-layer");
        let displaced = preserved.clone();
        let foreign = png.clone();
        let to = layer.clone();
        let failed = with_before_flush(
            move |staged| {
                let member = staged.iter().find(|m| m.to == to).expect("actual staged pixel member");
                fs::rename(&member.tmp.path, &displaced).unwrap();
                // A valid same-size older layer, not malformed bytes.
                fs::write(&member.tmp.path, foreign).unwrap();
                found.replace(Some(member.tmp.path.clone()));
            },
            || changed.save(path.clone()),
        );
        assert!(failed.is_err());
        let substitute = receipt.borrow_mut().take().unwrap();
        assert_eq!(fs::read(dir.join("artwork.json")).unwrap(), doc);
        assert_eq!(fs::read(&layer).unwrap(), png);
        assert_eq!(fs::read(&substitute).unwrap(), png);
        assert_eq!(layer_png(&fs::read(&preserved).unwrap(), 8, 8).unwrap(), new);
        assert_eq!(changed.edits_saved(), None);
        // The actual refused save cleaned every other owned numeric stage,
        // not its replacement. Retry must also leave that unknown file alone.
        let left: Vec<_> = fs::read_dir(dir.join("layers"))
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|p| p.file_name().and_then(|n| n.to_str()).and_then(staged_for).is_some())
            .collect();
        assert_eq!(left, std::slice::from_ref(&substitute));
        changed.save(path.clone()).unwrap();
        assert_eq!(changed.edits_saved(), Some(changed.edits()));
        assert_eq!(layer_png(&fs::read(&layer).unwrap(), 8, 8).unwrap(), new);
        assert_eq!(fs::read(&substitute).unwrap(), png);
        let reopened = CanvasSession::open(path).unwrap();
        assert_eq!(reopened.name(), changed.name());
        assert!(reopened.prepare_offscreen());
        assert_eq!(reopened.canvas_thumbnail(8).unwrap().rgba, new);
        reopened.release_canvas();
        crate::storage::simulated::fresh();
    }

    #[test]
    fn interrupted_first_save_new_ordinal_is_after_every_retained_older_member() {
        let _one = crate::storage::simulated::ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        crate::storage::simulated::fresh();
        let root = Scratch::new();
        let older = root.0.join("older");
        let old = [140u8, 30, 50, 255].repeat(64);
        let new = [30u8, 50, 140, 255].repeat(64);
        let source = painted("Older recovery", &old); // i18n: literal — native fixture title
        let old_reference = root.0.join("older-reference.png");
        write_png(&old_reference, 2, 2, &[140u8, 30, 50, 255].repeat(4), &[]).unwrap();
        source.set_reference_picture(fs::read(&old_reference).unwrap());
        source.save(older.to_string_lossy().into_owned()).unwrap();
        let id = source.shared.lock().doc.current();
        drop(source);
        let old_doc = fs::read(older.join("artwork.json")).unwrap();
        let old_png = fs::read(layer_path(&older, id)).unwrap();
        let dir = root.0.join("interrupted");
        fs::create_dir_all(dir.join("layers")).unwrap();
        // A previous process's complete numeric recovery evidence. Its
        // largest ordinal is for a different member from our new layer.
        let old_layer = dir.join("layers").join(format!("{}.png.900.tmp", id.0));
        let old_marker = dir.join("artwork.json.901.tmp");
        let old_reference = dir.join("reference.png.899.tmp");
        let old_reference_bytes = fs::read(older.join(crate::reference_window::REFERENCE_PICTURE)).unwrap();
        fs::write(&old_reference, &old_reference_bytes).unwrap();
        fs::write(&old_layer, &old_png).unwrap();
        fs::write(&old_marker, &old_doc).unwrap();
        assert_eq!(new_save_ordinal(&dir).unwrap(), Some(902));
        let changed = painted("Newer recovery", &new); // i18n: literal — native fixture title
        assert_eq!(changed.shared.lock().doc.current(), id);
        let path = dir.to_string_lossy().into_owned();
        let expected_name = changed.name();
        let ended =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                with_before_flush(
                    |staged| {
                        // The actual new encoder supplied a numeric evidence set,
                        // ready for the same normal first-save recovery routine.
                        assert!(staged.iter().all(|m| {
                            staged_for(m.tmp.path.file_name().unwrap().to_str().unwrap()).unwrap().1 >= 902
                        }));
                        cut_short::after(Some(0));
                        cut_short::step();
                    },
                    || changed.save(path.clone()),
                )
            }))
            .unwrap_err();
        assert!(ended.is::<cut_short::Ended>());
        cut_short::after(None);
        drop(changed);
        assert!(!dir.join("artwork.json").exists());
        assert_eq!(fs::read(&old_layer).unwrap(), old_png);
        assert_eq!(fs::read(&old_marker).unwrap(), old_doc);
        assert!(finish_first_save(&dir).unwrap());
        assert_eq!(layer_png(&fs::read(layer_path(&dir, id)).unwrap(), 8, 8).unwrap(), new);
        let opened = CanvasSession::open(path).unwrap();
        assert_eq!(opened.name(), expected_name);
        assert_eq!(opened.reference_picture(), None);
        assert!(!dir.join(crate::reference_window::REFERENCE_PICTURE).exists());
        assert!(opened.prepare_offscreen());
        assert_eq!(opened.canvas_thumbnail(8).unwrap().rgba, new);
        opened.release_canvas();
        assert_eq!(fs::read(&old_layer).unwrap(), old_png);
        assert_eq!(fs::read(&old_marker).unwrap(), old_doc);
        assert_eq!(fs::read(&old_reference).unwrap(), old_reference_bytes);
        crate::storage::simulated::fresh();
    }

    #[test]
    fn first_save_reference_generation_preserves_present_picture_through_actual_prefix_and_conflict_refusal() {
        let _one = crate::storage::simulated::ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        crate::storage::simulated::fresh();
        let root = Scratch::new();
        let older = root.0.join("reference-older");
        let older_picture = root.0.join("old-reference.png");
        let newer_picture = root.0.join("new-reference.png");
        write_png(&older_picture, 2, 2, &[150u8, 20, 30, 255].repeat(4), &[]).unwrap();
        write_png(&newer_picture, 2, 2, &[20u8, 50, 150, 255].repeat(4), &[]).unwrap();
        let old = painted("Older reference owner", &[150u8, 20, 30, 255].repeat(64)); // i18n: literal — native fixture title
        old.set_reference_picture(fs::read(&older_picture).unwrap());
        old.save(older.to_string_lossy().into_owned()).unwrap();
        drop(old);
        let old_doc = fs::read(older.join("artwork.json")).unwrap();
        let old_ref = fs::read(older.join(crate::reference_window::REFERENCE_PICTURE)).unwrap();

        for (present, prefix) in [(true, false), (true, true), (false, false)] {
            let dir = root.0.join(format!("generation-{present}-{prefix}"));
            fs::create_dir_all(dir.join("layers")).unwrap();
            let old_marker = dir.join("artwork.json.901.tmp");
            let old_evidence = dir.join("reference.png.899.tmp");
            fs::write(&old_marker, &old_doc).unwrap();
            fs::write(&old_evidence, &old_ref).unwrap();
            let session = painted("Selected generation", &[20u8, 50, 150, 255].repeat(64)); // i18n: literal — native fixture title
            if present {
                session.set_reference_picture(fs::read(&newer_picture).unwrap());
            }
            let expected = session.reference_picture();
            let path = dir.to_string_lossy().into_owned();
            let final_reference = dir.join(crate::reference_window::REFERENCE_PICTURE);
            let to = final_reference.clone();
            let ended = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                with_before_flush(
                    move |staged| {
                        if prefix {
                            // Interrupt the actual normal writer after
                            // moving this reference into its final name,
                            // but before publishing its document.
                            let index = staged.iter().position(|file| file.to == to).unwrap();
                            assert!(index + 1 < staged.len());
                            cut_short::after(Some(index));
                        } else {
                            cut_short::after(Some(0));
                            cut_short::step();
                        }
                    },
                    || session.save(path.clone()),
                )
            }))
            .unwrap_err();
            assert!(ended.is::<cut_short::Ended>());
            cut_short::after(None);
            drop(session);
            assert!(!dir.join("artwork.json").exists());
            assert_eq!(fs::read(&old_evidence).unwrap(), old_ref);
            if prefix {
                assert_eq!(fs::read(&final_reference).unwrap(), *expected.as_ref().unwrap());
            } else {
                assert!(!final_reference.exists());
            }

            if !present {
                // An explicitly absent newer slot cannot authorize
                // erasure of a previously promoted older final.
                fs::write(&final_reference, &old_ref).unwrap();
                assert!(first_save_available(&dir).is_err());
                assert!(finish_first_save(&dir).is_err());
                assert!(!dir.join("artwork.json").exists());
                assert_eq!(fs::read(&final_reference).unwrap(), old_ref);
                let displaced = root.0.join("explicitly-resolved-older-picture");
                fs::rename(&final_reference, &displaced).unwrap();
                assert_eq!(fs::read(displaced).unwrap(), old_ref);
            } else if !prefix {
                // Interrupt actual first-save recovery immediately after
                // publishing the selected Reference member; its staged
                // evidence stays available for an exact subsequent retry.
                let plan = first_save_plan(&dir).unwrap().unwrap();
                let index = plan.files.iter().position(|file| file.to == final_reference).unwrap();
                let source = plan.files[index].tmp.clone();
                let marker = plan.document.clone();
                let selected = fs::read(&marker).unwrap();
                let displaced = root.0.join("displaced-marker");
                fs::rename(&marker, &displaced).unwrap();
                fs::write(&marker, &old_doc).unwrap();
                assert!(publish_first_save_plan(&dir, plan).is_err());
                assert!(!final_reference.exists());
                assert!(!dir.join("artwork.json").exists());
                assert_eq!(fs::read(&marker).unwrap(), old_doc);
                assert_eq!(fs::read(&displaced).unwrap(), selected);
                fs::remove_file(&marker).unwrap();
                fs::rename(&displaced, &marker).unwrap();
                cut_short::after(Some(index));
                let failed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| finish_first_save(&dir)));
                cut_short::after(None);
                assert!(failed.err().is_some_and(|e| e.is::<cut_short::Ended>()));
                assert!(source.is_file());
                assert_eq!(fs::read(&source).unwrap(), *expected.as_ref().unwrap());
                assert_eq!(fs::read(&final_reference).unwrap(), *expected.as_ref().unwrap());
                assert!(!dir.join("artwork.json").exists());
            }
            assert!(finish_first_save(&dir).unwrap());
            let reopened = CanvasSession::open(path).unwrap();
            assert_eq!(reopened.reference_picture(), expected);
            assert_eq!(fs::read(&old_marker).unwrap(), old_doc);
            assert_eq!(fs::read(&old_evidence).unwrap(), old_ref);
            drop(reopened);
        }
        crate::storage::simulated::fresh();
    }

    #[test]
    fn lone_legacy_first_save_reference_keeps_compatibility_but_multiple_unbound_attempts_refuse() {
        let _one = crate::storage::simulated::ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        crate::storage::simulated::fresh();
        let root = Scratch::new();
        let seed_dir = root.0.join("legacy-seed");
        let picture = root.0.join("legacy-reference.png");
        write_png(&picture, 2, 2, &[150u8, 20, 30, 255].repeat(4), &[]).unwrap();
        let seed = painted("Legacy reference", &[150u8, 20, 30, 255].repeat(64)); // i18n: literal — native fixture title
        seed.set_reference_picture(fs::read(&picture).unwrap());
        seed.save(seed_dir.to_string_lossy().into_owned()).unwrap();
        let id = seed.shared.lock().doc.current();
        let expected = seed.reference_picture();
        drop(seed);
        let mut document: serde_json::Value =
            serde_json::from_slice(&fs::read(seed_dir.join("artwork.json")).unwrap()).unwrap();
        document.as_object_mut().unwrap().remove("first_save_references");
        let document = serde_json::to_vec(&document).unwrap();
        let pixels = fs::read(layer_path(&seed_dir, id)).unwrap();
        for multiple in [false, true] {
            let dir = root.0.join(format!("legacy-{multiple}"));
            fs::create_dir_all(dir.join("layers")).unwrap();
            let picture = dir.join("reference.png.899.tmp");
            let layer = dir.join("layers").join(format!("{}.png.900.tmp", id.0));
            let marker = dir.join("artwork.json.901.tmp");
            fs::write(&picture, expected.as_ref().unwrap()).unwrap();
            fs::write(&layer, &pixels).unwrap();
            fs::write(&marker, &document).unwrap();
            if multiple {
                fs::write(dir.join("artwork.json.898.tmp"), &document).unwrap();
                assert!(finish_first_save(&dir).is_err());
                assert!(!dir.join("artwork.json").exists());
                assert_eq!(fs::read(&picture).unwrap(), *expected.as_ref().unwrap());
                assert_eq!(fs::read(&layer).unwrap(), pixels);
                assert_eq!(fs::read(&marker).unwrap(), document);
            } else {
                assert!(finish_first_save(&dir).unwrap());
                let reopened = CanvasSession::open(dir.to_string_lossy().into_owned()).unwrap();
                assert_eq!(reopened.reference_picture(), expected);
                drop(reopened);
            }
        }
        crate::storage::simulated::fresh();
    }
}

/// Of a file a save wrote beside its place (`<name>.<n>.tmp`), the name it goes to (one with an
/// extension: earlier versions' names dropped it) and its number.
fn staged_for(file: &str) -> Option<(&str, u64)> {
    let (to, n) = file.strip_suffix(".tmp")?.rsplit_once('.')?;
    let n = n.parse().ok().filter(|_| n.bytes().all(|b| b.is_ascii_digit()))?;
    (to.contains('.') && !to.starts_with('.')).then_some((to, n))
}

/// The folders saves are being written into in this run, each as many times as saves into it.
static SAVING: std::sync::Mutex<Vec<PathBuf>> = std::sync::Mutex::new(Vec::new());

/// A save being written into a folder, while this is held.
struct SavingInto(PathBuf);

impl SavingInto {
    fn begin(dir: &Path) -> SavingInto {
        SAVING.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push(dir.to_path_buf());
        SavingInto(dir.to_path_buf())
    }
}

impl Drop for SavingInto {
    fn drop(&mut self) {
        let mut saving = SAVING.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(at) = saving.iter().position(|d| *d == self.0) {
            saving.swap_remove(at);
        }
    }
}

/// Whether a save is being written into `dir` in this run (what it has written beside isn't left
/// from a save cut short).
pub(crate) fn being_saved(dir: &Path) -> bool {
    SAVING.lock().unwrap_or_else(std::sync::PoisonError::into_inner).iter().any(|d| d == dir)
}

/// A save being written into `dir` (see [`being_saved`]) while what this returns is held: a save
/// caught part way, for tests.
#[cfg(test)]
pub(crate) fn saving_into(dir: &Path) -> impl Sized {
    SavingInto::begin(dir)
}

/// Whether the file at `path` holds an artwork's document whole. Sweeps
/// use this conservative projection only; recovery must distinguish a read
/// refusal from bytes that were actually read and found malformed.
pub(crate) fn whole_document(path: &Path) -> bool {
    whole_document_checked(path).unwrap_or(false)
}

pub(crate) fn whole_document_checked(path: &Path) -> std::io::Result<bool> {
    #[cfg(test)]
    recovery_read_hook::reading(path)?;
    let bytes = fs::read(path)?;
    Ok(serde_json::from_slice::<serde_json::Value>(&bytes).ok().is_some_and(|j| j.get("document").is_some()))
}

/// Capture the exact marker whose optional inventory is being admitted.
fn read_first_save_document(path: &Path) -> std::io::Result<Option<(serde_json::Value, crate::storage::OwnedPath)>> {
    #[cfg(test)]
    recovery_read_hook::reading(path)?;
    let (bytes, owner) = native_backup::read_first_save_document(path).map_err(std::io::Error::other)?;
    Ok(serde_json::from_slice::<serde_json::Value>(&bytes)
        .ok()
        .filter(|j| j.get("document").is_some())
        .map(|j| (j, owner)))
}

#[cfg(test)]
pub(crate) mod recovery_read_hook {
    use std::{
        cell::RefCell,
        io,
        path::{Path, PathBuf},
    };

    thread_local! {
        static REFUSAL: RefCell<Option<(PathBuf, usize, io::ErrorKind)>> = const { RefCell::new(None) };
    }

    /// Deterministic actual read-error path, without chmod/root dependence.
    /// `after` successful observations of this file before reads refuse.
    pub(crate) fn with_error<T>(path: &Path, after: usize, kind: io::ErrorKind, run: impl FnOnce() -> T) -> T {
        struct Clear(Option<(PathBuf, usize, io::ErrorKind)>);
        impl Drop for Clear {
            fn drop(&mut self) {
                REFUSAL.with(|r| *r.borrow_mut() = self.0.take());
            }
        }
        let old = REFUSAL.with(|r| r.replace(Some((path.to_path_buf(), after, kind))));
        let _clear = Clear(old);
        run()
    }

    pub(crate) fn reading(path: &Path) -> io::Result<()> {
        REFUSAL.with(|r| {
            if let Some((file, after, kind)) = r.borrow_mut().as_mut()
                && file.as_path() == path
            {
                if *after == 0 {
                    return Err((*kind).into());
                }
                *after -= 1;
            }
            Ok(())
        })
    }
}

struct FirstSavePlan {
    document: PathBuf,
    document_owner: crate::storage::OwnedPath,
    files: Vec<FirstSaveMember>,
    /// Existing exact optional bytes (including a previously moved prefix)
    /// and the explicitly absent slots of this selected generation.
    reference_proofs: Vec<crate::storage::OwnedPath>,
    absent_references: Vec<PathBuf>,
}

fn verify_absent_reference(path: &Path) -> std::io::Result<()> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
        // A final older picture may itself be the only earlier evidence.
        // Refuse rather than erasing it or pretending it is this save's.
        Ok(_) => Err(std::io::Error::other("ambiguous existing Reference picture in first save")), // i18n: literal — internal recovery diagnostic
    }
}

fn verify_first_save_references(proofs: &[crate::storage::OwnedPath], absent: &[PathBuf]) -> std::io::Result<()> {
    for proof in proofs {
        proof.verify()?;
    }
    for path in absent {
        verify_absent_reference(path)?;
    }
    Ok(())
}

struct FirstSaveMember {
    tmp: PathBuf,
    to: PathBuf,
    /// If more than one eligible ordinal remains, moving the newest one
    /// would make an interrupted retry select the older remaining one.
    keep_evidence: bool,
    /// Existing exact byte match, checked while the entire plan was
    /// observational. Keep its receipt rather than rereading large bytes.
    existing: Option<crate::gallery::RetainedFirstSaveMember>,
}

/// Read the first-save evidence without renaming anything. A missing layers
/// folder is legitimate, but an incomplete inventory cannot choose a save.
fn first_save_plan(dir: &Path) -> std::io::Result<Option<FirstSavePlan>> {
    let doc = dir.join("artwork.json");
    if being_saved(dir) {
        return Ok(None);
    }
    match fs::symlink_metadata(&doc) {
        Ok(_) => return Ok(None),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
        Err(e) => return Err(e),
    }
    let left_in = |at: &Path| -> std::io::Result<Vec<(PathBuf, String)>> {
        let mut found = Vec::new();
        for entry in fs::read_dir(at)? {
            let entry = entry?;
            let kind = entry.file_type()?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if at == dir && name.starts_with("artwork.") && name.ends_with(".tmp") && !kind.is_file() {
                return Err(std::io::Error::other("first-save document is not a regular file")); // i18n: literal — internal repair diagnostic
            }
            if kind.is_file() && name.ends_with(".tmp") {
                found.push((entry.path(), name));
            }
        }
        Ok(found)
    };
    let mut left = left_in(dir)?;
    let layers = dir.join("layers");
    match fs::symlink_metadata(&layers) {
        Ok(meta) if meta.file_type().is_dir() => left.extend(left_in(&layers)?),
        Ok(_) => return Err(std::io::Error::other("first-save layers are not a directory")), // i18n: literal — internal repair diagnostic
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
        Err(e) => return Err(e),
    }
    let staged: Vec<(&PathBuf, PathBuf, u64)> = left
        .iter()
        .filter_map(|(tmp, name)| {
            let (to, n) = staged_for(name)?;
            Some((tmp, tmp.with_file_name(to), n))
        })
        .collect();
    let mut candidates: Vec<_> = staged.iter().filter(|(_, to, _)| *to == doc).collect();
    candidates.sort_by_key(|(_, _, n)| *n);
    let mut newest_doc = None;
    for (tmp, _, n) in candidates.into_iter().rev() {
        // Only a successfully read malformed document permits trying an
        // older save. An unavailable newest record may be complete.
        if let Some((document, document_owner)) = read_first_save_document(tmp)? {
            let references = document
                .get("first_save_references")
                .map(|value| serde_json::from_value::<FirstSaveReferences>(value.clone()))
                .transpose()
                .map_err(std::io::Error::other)?;
            newest_doc = Some((tmp.to_path_buf(), *n, references, document_owner));
            break;
        }
    }
    let Some((doc_tmp, last, references, document_owner)) = newest_doc else {
        // An earlier version's: its document alone left, whole.
        if let [(tmp, name)] = left.as_slice()
            && name.starts_with("artwork.")
            && staged_for(name).is_none()
            && let Some((_, document_owner)) = read_first_save_document(tmp)?
        {
            return Ok(Some(FirstSavePlan {
                document: tmp.to_path_buf(),
                document_owner,
                files: Vec::new(),
                reference_proofs: Vec::new(),
                absent_references: Vec::new(),
            }));
        }
        return Ok(None);
    };
    // The preceding marker is evidence of an older attempt, and such
    // optional members cannot belong to the selected newer document.
    // Legacy singleton recovery stays compatible; visibly multiple
    // legacy attempts cannot authorize an unbound optional picture.
    let previous_marker = staged.iter().filter(|(_, to, n)| *to == doc && *n < last).map(|(_, _, n)| *n).max();
    let legacy_ambiguous = references.is_none()
        && (previous_marker.is_some() || {
            let mut names = std::collections::HashSet::new();
            staged.iter().filter(|(_, to, n)| *to != doc && *n <= last).any(|(_, to, _)| !names.insert(to))
        });
    let mut reference_proofs = Vec::new();
    let mut absent_references = Vec::new();
    if legacy_ambiguous {
        // Do not accidentally adopt a formerly promoted optional picture
        // from one of the older attempts. A legacy document has no exact
        // inventory with which to admit those existing final bytes.
        for slot in 0..crate::reference_window::MOST_REFERENCE_WINDOWS {
            let path = first_save_reference_path(dir, slot);
            verify_absent_reference(&path)?;
            absent_references.push(path);
        }
    }
    // the rest of that save (written before its document), the latest for each place
    let mut rest: Vec<(&PathBuf, &PathBuf, u64, bool)> = Vec::new();
    for (tmp, to, n) in &staged {
        if *to == doc || *n > last {
            continue;
        }
        if first_save_reference_slot(dir, to).is_some() {
            if references.is_some() || previous_marker.is_some_and(|older| *n <= older) {
                continue;
            }
            if legacy_ambiguous {
                return Err(std::io::Error::other("unbound Reference picture in multiple legacy first-save attempts")); // i18n: literal — internal recovery diagnostic
            }
        }
        match rest.iter_mut().find(|(_, t, _, _)| *t == to) {
            Some(kept) if kept.2 < *n => *kept = (tmp, to, *n, true),
            Some(kept) => kept.3 = true,
            None => rest.push((tmp, to, *n, false)),
        }
    }
    let mut files = Vec::with_capacity(rest.len());
    for (tmp, to, _, keep_evidence) in rest {
        // An existing final file may be a later, previously promoted
        // member whose ordinal was lost by an earlier interrupted rename.
        // Refuse ambiguous bytes while the whole listing is observational.
        let existing = crate::gallery::check_first_save_member(tmp, to)?;
        files.push(FirstSaveMember { tmp: tmp.to_path_buf(), to: to.to_path_buf(), keep_evidence, existing });
    }
    if let Some(references) = references {
        for (slot, member) in references.into_iter().enumerate() {
            let to = first_save_reference_path(dir, slot);
            let Some(member) = member else {
                verify_absent_reference(&to)?;
                absent_references.push(to);
                continue;
            };
            if let Some(ordinal) = member.ordinal {
                if ordinal >= last {
                    return Err(std::io::Error::other("invalid Reference member ordinal for selected first save")); // i18n: literal — internal recovery diagnostic
                }
                let mut candidates = staged.iter().filter(|(_, target, n)| *target == to && *n == ordinal);
                if let Some((tmp, target, _)) = candidates.next() {
                    if candidates.next().is_some() {
                        return Err(std::io::Error::other("ambiguous selected Reference member ordinal")); // i18n: literal — internal recovery diagnostic
                    }
                    reference_proofs.push(
                        native_backup::verify_first_save_reference(tmp, member.size, member.sha256)
                            .map_err(std::io::Error::other)?,
                    );
                    let existing = crate::gallery::check_first_save_member(tmp, target)?;
                    files.push(FirstSaveMember {
                        tmp: tmp.to_path_buf(),
                        to: target.to_path_buf(),
                        keep_evidence: true,
                        existing,
                    });
                    continue;
                }
            }
            // Normal publication may already have moved this member
            // before an interruption. Only exact admitted final bytes
            // can stand for its missing temporary, never an older one.
            reference_proofs.push(
                native_backup::verify_first_save_reference(&to, member.size, member.sha256)
                    .map_err(std::io::Error::other)?,
            );
        }
    }
    Ok(Some(FirstSavePlan { document: doc_tmp, document_owner, files, reference_proofs, absent_references }))
}

/// Preflight Gallery maintenance while it is still entirely observational.
pub(crate) fn first_save_available(dir: &Path) -> std::io::Result<bool> {
    Ok(first_save_plan(dir)?.is_some())
}

/// Finishes the first save of an artwork into `dir` that the app being ended cut short once all
/// of it was written beside its place, before the document was put there: what it wrote put in
/// place as that save would have, the document last, so the artwork is in the gallery whole.
/// False means no eligible save; an I/O refusal means that could not be told or done.
pub(crate) fn finish_first_save(dir: &Path) -> std::io::Result<bool> {
    let Some(plan) = first_save_plan(dir)? else { return Ok(false) };
    publish_first_save_plan(dir, plan)
}

fn publish_first_save_plan(dir: &Path, plan: FirstSavePlan) -> std::io::Result<bool> {
    plan.document_owner.verify()?;
    verify_first_save_references(&plan.reference_proofs, &plan.absent_references)?;
    let mut retained = Vec::new();
    for member in plan.files {
        if let Some(evidence) = member.existing {
            evidence.verify()?;
            retained.push(evidence);
        } else if let Some(evidence) =
            crate::gallery::publish_first_save_member(&member.tmp, &member.to, member.keep_evidence)?
        {
            retained.push(evidence);
        }
        cut_short::step();
    }
    for evidence in &retained {
        evidence.verify()?;
    }
    plan.document_owner.verify()?;
    verify_first_save_references(&plan.reference_proofs, &plan.absent_references)?;
    if let Some(evidence) = crate::gallery::publish_first_save_member(&plan.document, &dir.join("artwork.json"), false)?
    {
        retained.push(evidence);
    }
    // A crash here leaves the admitted document and the selected evidence
    // on distinct inodes. A new process may safely reuse its temp ordinals.
    cut_short::step();
    for evidence in retained {
        evidence.release_after_publication();
    }
    Ok(true)
}

/// Tests end a save (or a copy in the gallery) part way, as the app being ended would: after so
/// many of its steps (a file written beside its place, one put in place, an artwork copied),
/// nothing after it done and nothing tidied away.
#[cfg(test)]
pub(crate) mod cut_short {
    use std::cell::Cell;

    thread_local! {
        static AFTER: Cell<Option<usize>> = const { Cell::new(None) };
    }

    /// What a save ended part way unwinds with.
    pub(crate) struct Ended;

    /// The next save on this thread ends after `steps` more of its steps (none: it isn't ended).
    pub(crate) fn after(steps: Option<usize>) {
        AFTER.with(|a| a.set(steps));
    }

    /// A step of a save: the one it is to end at ends it (unwinding, with no message).
    pub(crate) fn step() {
        AFTER.with(|a| match a.get() {
            Some(0) => {
                a.set(None);
                std::panic::resume_unwind(Box::new(Ended));
            }
            Some(n) => a.set(Some(n - 1)),
            None => {}
        });
    }
}

#[cfg(not(test))]
pub(crate) mod cut_short {
    pub(crate) fn step() {}
}

/// A PNG of RGBA8 pixels, carrying the colour profile `icc` (none if empty).
pub(crate) fn write_png(path: &Path, width: u32, height: u32, rgba: &[u8], icc: &[u8]) -> Result<(), MobileError> {
    let bytes = png_bytes(width, height, rgba, icc)?;
    crate::storage::write(path, bytes).map_err(|e| file_error(crate::message!("saving"), e))
}

/// A layer's pixels (`width` × `height`, premultiplied RGBA8) as its PNG in its artwork's folder:
/// from its top left corner only as far down and across as anything is painted (a clear layer as
/// one clear pixel), as opening takes a smaller file with the rest clear (see [`Opened::pixels`],
/// which every release since 0.0.6 does). A layer painted in part keeps no room for the clear rows
/// under its paint and the clear columns right of it, and an empty one next to none: a whole clear
/// layer of a 2732 × 2048 canvas took 114 KB, as the fast PNG packing spends bits on every run of
/// 258 clear bytes. Lossless: what is left out is all zeros, which is what opening fills in.
pub(crate) fn write_layer_file(path: &Path, width: u32, height: u32, rgba: &[u8]) -> Result<(), MobileError> {
    let bytes = layer_file_bytes(width, height, rgba)?;
    crate::storage::write(path, bytes).map_err(|e| file_error(crate::message!("saving"), e))
}

fn layer_file_bytes(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, MobileError> {
    // pixels of another size would be written with the wrong rows (#485): refused
    let expected = width as usize * height as usize * 4;
    if rgba.len() != expected {
        return Err(file_error(
            crate::message!("saving a layer"),
            crate::trf("{0} bytes for {1} × {2} pixels", &[("0", &rgba.len()), ("1", &width), ("2", &height)]),
        ));
    }
    let (w, h) = painted_extent(rgba, width, height);
    if (w, h) == (width, height) {
        return png_bytes(width, height, rgba, &[]);
    }
    let (row, kept) = (width as usize * 4, w as usize * 4);
    let mut part = Vec::with_capacity(kept * h as usize);
    for line in rgba.chunks_exact(row).take(h as usize) {
        part.extend_from_slice(line.get(..kept).unwrap_or(line));
    }
    // (a clear layer: one clear pixel)
    part.resize(kept * h as usize, 0);
    png_bytes(w, h, &part, &[])
}

/// [`write_layer_file`], then the file read back from the storage and its pixels checked against
/// `hash`, their [`pixels_hash`] as they were to be written: one that doesn't hold them exactly
/// (written wrong by the storage, or by the packing) fails, and so does the save, which then puts
/// none of its files in place: the layer's file from the last save stays as it was (#485).
#[cfg(test)]
pub(crate) fn write_layer_checked(
    path: &Path,
    width: u32,
    height: u32,
    rgba: &[u8],
    hash: u64,
) -> Result<(), MobileError> {
    write_layer_file(path, width, height, rgba)?;
    check_layer_after_write(path, width, height, hash)
}

fn check_layer_after_write(path: &Path, width: u32, height: u32, hash: u64) -> Result<(), MobileError> {
    #[cfg(test)]
    damaged_writes::after_writing(path);
    verify_written_layer(path, width, height, hash)
}

/// Verify the actual new staged PNG, not merely that the encoder returned
/// success. The decoder used for *opening old artworks* deliberately
/// recovers good rows of damaged files; that is not suitable for accepting
/// a new save. For our non-interlaced trimmed PNG read all physical rows,
/// validate the stream's end, and hash the exact omitted zero margins as
/// they would be expanded. At most the decoder's row/stream buffers and
/// an eight-byte hash tail are additional, never four bytes per canvas
/// pixel. Old PNG pixels, byte encoding, and saved hashes are unchanged.
fn written_layer_hash(path: &Path, width: u32, height: u32) -> Result<u64, MobileError> {
    use std::io::{BufRead, Read, Seek, SeekFrom};
    let io_error = |e: std::io::Error| file_error(crate::message!("checking a layer"), e);
    let malformed = || file_error(crate::message!("saving a layer"), crate::tr("its file didn't read back as written"));
    let stride = usize::try_from(width).ok().and_then(|w| w.checked_mul(4)).filter(|&n| n > 0).ok_or_else(malformed)?;
    let rows = usize::try_from(height).ok().filter(|&n| n > 0).ok_or_else(malformed)?;
    let _canvas_len = stride.checked_mul(rows).ok_or_else(malformed)?;
    let mut file = BufReader::new(fs::File::open(path).map_err(io_error)?);
    // Exact complete terminal marker, also checked by the strict native
    // backup decoder. A missing/corrupt end is a failed *new* write,
    // even when every visible decoded row happened to match.
    const IEND: [u8; 12] = [0, 0, 0, 0, b'I', b'E', b'N', b'D', 0xae, 0x42, 0x60, 0x82];
    file.seek(SeekFrom::End(-12)).map_err(io_error)?;
    let mut tail = [0; 12];
    file.read_exact(&mut tail).map_err(io_error)?;
    if tail != IEND {
        return Err(malformed());
    }
    file.seek(SeekFrom::Start(0)).map_err(io_error)?;
    let png_error = |e: png::DecodingError| file_error(crate::message!("checking a layer"), e);
    let mut reader = png::Decoder::new(&mut file).read_info().map_err(png_error)?;
    let info = reader.info();
    let (w, h) = (info.width, info.height);
    if w == 0
        || h == 0
        || w > width
        || h > height
        || info.interlaced
        || info.animation_control.is_some()
        || reader.output_color_type() != (png::ColorType::Rgba, png::BitDepth::Eight)
    {
        return Err(malformed());
    }
    let stored_stride = usize::try_from(w).ok().and_then(|w| w.checked_mul(4)).ok_or_else(malformed)?;
    let stored_rows = usize::try_from(h).map_err(|_| malformed())?;
    let stored_len = stored_stride.checked_mul(stored_rows).ok_or_else(malformed)?;
    if reader.output_buffer_size() != Some(stored_len) {
        return Err(malformed());
    }
    let mut hash = PixelsHashStream::new();
    for _ in 0..stored_rows {
        let row = reader.next_row().map_err(png_error)?.ok_or_else(malformed)?;
        let data = row.data();
        if data.len() != stored_stride {
            return Err(malformed());
        }
        hash.add(data);
        hash.zeros(stride - stored_stride);
    }
    // Complete stream validation, not lenient row recovery.
    reader.finish().map_err(png_error)?;
    // png finishes at its first completed IEND. The physical input must
    // end at that same marker, not merely have a second IEND as a suffix.
    drop(reader);
    if !file.fill_buf().map_err(io_error)?.is_empty() {
        return Err(malformed());
    }
    hash.zeros((rows - stored_rows) * stride);
    Ok(hash.finish())
}

fn verify_written_layer(path: &Path, width: u32, height: u32, expected: u64) -> Result<(), MobileError> {
    if written_layer_hash(path, width, height)? != expected {
        return Err(file_error(crate::message!("saving a layer"), crate::tr("its file didn't read back as written")));
    }
    Ok(())
}

#[cfg(test)]
mod written_layer_stream_tests {
    use super::*;

    #[test]
    fn streamed_saved_layer_hash_preserves_every_old_word_boundary_and_zero_tail() {
        // Include non-zero partial words, zero runs over resuming partial
        // words, empty slices, and an odd final tail. Check all divisions,
        // not just the even-width layer rows.
        for left in 0..21 {
            for clear in 0..33 {
                for right in 0..25 {
                    let a: Vec<u8> = (0..left).map(|i| (i * 37 + 13) as u8).collect();
                    let b: Vec<u8> = (0..right).map(|i| (i * 83 + 17) as u8).collect();
                    let mut all = a.clone();
                    all.resize(left + clear, 0);
                    all.extend_from_slice(&b);
                    for chunk in 1..=9 {
                        let mut h = PixelsHashStream::new();
                        for bytes in a.chunks(chunk) {
                            h.add(bytes);
                        }
                        h.add(&[]);
                        h.zeros(clear);
                        h.zeros(0);
                        for bytes in b.chunks(chunk) {
                            h.add(bytes);
                        }
                        assert_eq!(
                            h.finish(),
                            pixels_hash(&all),
                            "left {left}, clear {clear}, right {right}, chunk {chunk}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn streamed_new_save_readback_matches_full_expanded_legacy_pixels_on_real_png() {
        let dir = std::env::temp_dir().join(format!("procraft-stream-layer-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("layer.png");
        for (w, h) in [(1u32, 1u32), (2, 9), (3, 11), (17, 6), (31, 13), (2049, 257)] {
            for kind in 0..3 {
                let mut rgba = vec![0u8; w as usize * h as usize * 4];
                if kind == 1 {
                    let i = ((h / 2) as usize * w as usize + (w / 2) as usize) * 4;
                    // Transparent pixels with stored non-zero channels are
                    // real bytes too, not implicitly discarded.
                    rgba[i..i + 4].copy_from_slice(&[17, 31, 9, 0]);
                    rgba[..4].copy_from_slice(&[21, 7, 3, 255]);
                } else if kind == 2 {
                    for (i, b) in rgba.iter_mut().enumerate() {
                        *b = (i.wrapping_mul(31) ^ i.rotate_left(5)) as u8;
                    }
                }
                write_layer_file(&path, w, h, &rgba).unwrap();
                let old = decode_png_into(BufReader::new(fs::File::open(&path).unwrap()), w, h, true).unwrap();
                assert_eq!(old, rgba, "{w}x{h} kind {kind}");
                assert_eq!(written_layer_hash(&path, w, h).unwrap(), pixels_hash(&old), "{w}x{h} kind {kind}");
                assert!(verify_written_layer(&path, w, h, pixels_hash(&rgba)).is_ok());
                assert!(verify_written_layer(&path, w, h, pixels_hash(&rgba) ^ 1).is_err());
            }
        }
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn streamed_new_save_refuses_missing_end_and_valid_wrong_layer_without_changing_old_recovery() {
        let dir = std::env::temp_dir().join(format!("procraft-stream-layer-bad-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("layer.png");
        let (w, h) = (9u32, 17u32);
        let rgba = vec![0u8; (w * h * 4) as usize];
        write_layer_checked(&path, w, h, &rgba, pixels_hash(&rgba)).unwrap();
        let good = fs::read(&path).unwrap();
        // Actual writer elides all but 1x1; even with complete clear pixels
        // the physical PNG terminal integrity must not be silently omitted.
        let mut broken = good.clone();
        broken.truncate(broken.len() - 12);
        fs::write(&path, broken).unwrap();
        assert!(verify_written_layer(&path, w, h, pixels_hash(&rgba)).is_err());
        let mut duplicate = good.clone();
        duplicate.extend_from_slice(&good[good.len() - 12..]);
        fs::write(&path, &duplicate).unwrap();
        assert!(verify_written_layer(&path, w, h, pixels_hash(&rgba)).is_err());
        assert_eq!(decode_png_into(BufReader::new(fs::File::open(&path).unwrap()), w, h, true).unwrap(), rgba);
        fs::write(&path, &good).unwrap();
        assert!(verify_written_layer(&path, w, h, pixels_hash(&rgba)).is_ok());
        let mut wrong = rgba.clone();
        wrong[0] = 1;
        write_layer_file(&path, w, h, &wrong).unwrap();
        assert!(verify_written_layer(&path, w, h, pixels_hash(&rgba)).is_err());
        // A perfectly valid larger PNG is not a valid newly written
        // layer of the expected extent. Old-document recovery still crops.
        write_png(&path, w + 1, h, &vec![0; (w as usize + 1) * h as usize * 4], &[]).unwrap();
        assert!(written_layer_hash(&path, w, h).is_err());
        assert_eq!(decode_png_into(BufReader::new(fs::File::open(&path).unwrap()), w, h, true).unwrap(), rgba);
        fs::remove_dir_all(&dir).unwrap();
    }
}

/// Tests have the storage write layer files wrong, as a failing disk would: in one folder only, so
/// the saves of tests running beside are left alone.
#[cfg(test)]
pub(crate) mod damaged_writes {
    use std::path::{Path, PathBuf};

    static IN: std::sync::Mutex<Vec<PathBuf>> = std::sync::Mutex::new(Vec::new());

    pub(crate) struct DamagedFolder(PathBuf);

    impl Drop for DamagedFolder {
        fn drop(&mut self) {
            let mut folders = IN.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(at) = folders.iter().rposition(|p| *p == self.0) {
                folders.remove(at);
            }
        }
    }

    /// Layer files written into the artwork folder `dir` come out with a byte changed while
    /// this guard is held. Parallel fixtures cannot stop each other's simulated damage.
    pub(crate) fn in_folder(dir: &Path) -> DamagedFolder {
        IN.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push(dir.to_path_buf());
        DamagedFolder(dir.to_path_buf())
    }

    /// A layer file just written at `path` (in its folder's `layers`), changed if its folder is
    /// the one asked for: a byte in the middle of its pixels' data.
    pub(crate) fn after_writing(path: &Path) {
        let dir = path.parent().and_then(Path::parent);
        let wanted =
            IN.lock().unwrap_or_else(std::sync::PoisonError::into_inner).iter().any(|p| Some(p.as_path()) == dir);
        if !wanted {
            return;
        }
        if let Ok(mut bytes) = std::fs::read(path) {
            let at = bytes.len() / 2;
            if let Some(b) = bytes.get_mut(at) {
                *b ^= 0x5A;
            }
            let _ = std::fs::write(path, bytes);
        }
    }
}

/// How far from its top left corner `rgba` (`width` × `height`, 4 bytes a pixel) holds anything
/// but zeros: the width and height that take in every such pixel, at least 1 × 1.
pub(crate) fn painted_extent(rgba: &[u8], width: u32, height: u32) -> (u32, u32) {
    let row = (width as usize * 4).max(1);
    let rows = || rgba.chunks_exact(row).take(height as usize);
    let Some(bottom) = rows().rposition(|line| line.iter().any(|&v| v != 0)) else { return (1, 1) };
    // the rightmost byte with anything, in any row down to there, and the pixel it is in
    let right = rows().take(bottom + 1).filter_map(|line| line.iter().rposition(|&v| v != 0)).max().unwrap_or(0);
    let w = u32::try_from(right / 4 + 1).unwrap_or(width).clamp(1, width.max(1));
    let h = u32::try_from(bottom + 1).unwrap_or(height).clamp(1, height.max(1));
    (w, h)
}

/// A PNG of premultiplied RGBA8 pixels (as the GPU gives them), none on failure but empty.
pub(crate) fn rgba_png(width: u32, height: u32, premultiplied: &[u8]) -> Vec<u8> {
    png_bytes(width, height, &straight_alpha(premultiplied), &[]).unwrap_or_default()
}

/// A PNG of RGBA8 pixels as they are (a layer's store's plane).
pub(crate) fn png_of(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, MobileError> {
    png_bytes(width, height, rgba, &[])
}

/// The RGBA8 pixels of the PNG `bytes`, which must be `width` × `height`.
pub(crate) fn png_pixels(bytes: &[u8], width: u32, height: u32) -> Result<Vec<u8>, MobileError> {
    decode_png(std::io::Cursor::new(bytes), width, height)
}

/// The width and height the PNG `bytes` says it has.
pub(crate) fn png_size(bytes: &[u8]) -> Option<(u32, u32)> {
    let reader = png::Decoder::new(std::io::Cursor::new(bytes)).read_info().ok()?;
    Some((reader.info().width, reader.info().height))
}

/// A PNG of straight RGBA8 pixels, carrying `icc` if it isn't empty.
fn png_bytes(width: u32, height: u32, rgba: &[u8], icc: &[u8]) -> Result<Vec<u8>, MobileError> {
    let mut out = Vec::new();
    let mut info = png::Info::with_size(width, height);
    info.color_type = png::ColorType::Rgba;
    info.bit_depth = png::BitDepth::Eight;
    if !icc.is_empty() {
        info.icc_profile = Some(std::borrow::Cow::Borrowed(icc));
    }
    {
        let mut encoder =
            png::Encoder::with_info(&mut out, info).map_err(|e| file_error(crate::message!("saving"), e))?;
        encoder.set_compression(png::Compression::Fast);
        let mut writer = encoder.write_header().map_err(|e| file_error(crate::message!("saving"), e))?;
        writer.write_image_data(rgba).map_err(|e| file_error(crate::message!("saving"), e))?;
        writer.finish().map_err(|e| file_error(crate::message!("saving"), e))?;
    }
    Ok(out)
}

/// A package's preview (straight RGBA8, at most [`PACKAGE_PREVIEW_SIDE`] a side) as a PNG carrying
/// `icc`: without its alpha when every pixel is opaque (as a canvas with its background shown is),
/// and packed harder than a layer's save, as it is made once a share and is small: a picture of
/// grainy paint keeps a third or more less room than as a save writes a picture.
fn preview_png(width: u32, height: u32, rgba: &[u8], icc: &[u8]) -> Result<Vec<u8>, MobileError> {
    let pixels = rgba.as_chunks::<4>().0;
    let opaque = pixels.iter().all(|&[_, _, _, a]| a == 255);
    let rgb: Vec<u8>;
    let (colour, data) = if opaque {
        rgb = pixels.iter().flat_map(|&[r, g, b, _]| [r, g, b]).collect();
        (png::ColorType::Rgb, rgb.as_slice())
    } else {
        (png::ColorType::Rgba, rgba)
    };
    let mut out = Vec::new();
    let mut info = png::Info::with_size(width, height);
    info.color_type = colour;
    info.bit_depth = png::BitDepth::Eight;
    if !icc.is_empty() {
        info.icc_profile = Some(std::borrow::Cow::Borrowed(icc));
    }
    {
        let mut encoder =
            png::Encoder::with_info(&mut out, info).map_err(|e| file_error(crate::message!("saving"), e))?;
        encoder.set_compression(png::Compression::Balanced);
        let mut writer = encoder.write_header().map_err(|e| file_error(crate::message!("saving"), e))?;
        writer.write_image_data(data).map_err(|e| file_error(crate::message!("saving"), e))?;
        writer.finish().map_err(|e| file_error(crate::message!("saving"), e))?;
    }
    Ok(out)
}

/// A layer's pixels waiting for the GPU: as they are, or (an opened artwork's) still its PNG file,
/// read and decoded only as each goes up, so a large artwork isn't all in memory at once.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Opened {
    Pixels(Vec<u8>),
    /// An explicitly installed model raster, not a file that was read from disk.
    /// Its immutable owner can outlive an asynchronous canvas constructor.
    ModelPixels(Arc<Vec<u8>>),
    File(PathBuf),
    /// Its PNG file's bytes, read before its folder went (see [`CanvasSession::hold_opened_files`]).
    Png(Vec<u8>),
}

impl Opened {
    /// The pixels, `width` × `height`: a layer's file of another size (one a crop's save left as
    /// it was) comes in from its top left corner, cut or with clear pixels to fill, rather than
    /// be lost.
    pub(crate) fn pixels(self, width: u32, height: u32) -> Result<Vec<u8>, MobileError> {
        match self {
            Opened::Pixels(rgba) => Ok(rgba),
            Opened::ModelPixels(rgba) => Ok(Arc::unwrap_or_clone(rgba)),
            Opened::File(path) => {
                // (tried twice: the file was there)
                let file = fs::File::open(&path)
                    .or_else(|_| fs::File::open(&path))
                    .map_err(|e| file_error(crate::message!("opening a layer"), e))?;
                decode_png_into(BufReader::new(file), width, height, true)
            }
            Opened::Png(bytes) => decode_png_into(std::io::Cursor::new(bytes), width, height, true),
        }
    }
}

impl CanvasSession {
    /// Reads the layers' files the artwork was opened from into memory, as they are (packed), so
    /// that their folder can go before the canvas is made: an artwork opened from a folder of the
    /// moment (a file brought in and opened at once). A file that can't be read stays where it is
    /// (it is told, and shows empty, when the canvas is made).
    pub fn hold_opened_files(&self) {
        let mut st = self.shared.lock();
        hold_files(&mut st.pending_pixels);
        if let Some(scene) = st.scene.as_mut() {
            scene.hold_opened_files();
        }
    }
}

/// The files among `layers` read into memory, as they are.
pub(crate) fn hold_files(layers: &mut [(LayerId, Opened)]) {
    for (_, layer) in layers {
        if let Opened::File(path) = layer
            && let Ok(bytes) = fs::read(&*path)
        {
            *layer = Opened::Png(bytes);
        }
    }
}

/// A layer's PNG `bytes` decoded as [`Opened::pixels`] decodes its file.
pub(crate) fn layer_png(bytes: &[u8], width: u32, height: u32) -> Result<Vec<u8>, MobileError> {
    decode_png_into(std::io::Cursor::new(bytes), width, height, true)
}

/// Layers decoded on a few threads, `read(i)` making layer `i`'s, and handed to `put` in order on
/// this thread, `at_once` of them held at most (being read, or read and waiting for one before
/// them to be put): an artwork of many layers is never all in memory at once. `put` returning
/// false stops the reading (what is being read is let go).
pub(crate) fn read_in_order<T: Send>(
    count: usize,
    at_once: usize,
    read: impl Fn(usize) -> T + Sync,
    mut put: impl FnMut(usize, T) -> bool,
) {
    let at_once = at_once.max(1);
    let workers =
        std::thread::available_parallelism().map_or(2, |n| n.get()).saturating_sub(1).clamp(1, 6).min(at_once);
    // how many more may be held, and whether the reading stops
    let room = (parking_lot::Mutex::new((at_once, false)), parking_lot::Condvar::new());
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|scope| {
        let (send, receive) = std::sync::mpsc::channel();
        for _ in 0..workers {
            let (send, room, next, read) = (send.clone(), &room, &next, &read);
            scope.spawn(move || {
                loop {
                    // room for a layer first, then the next layer: those held are always the
                    // first not yet put, so the one put next never waits for room
                    {
                        let mut r = room.0.lock();
                        while r.0 == 0 && !r.1 {
                            room.1.wait(&mut r);
                        }
                        if r.1 {
                            break;
                        }
                        r.0 -= 1;
                    }
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    if i >= count || send.send((i, read(i))).is_err() {
                        break;
                    }
                }
            });
        }
        drop(send);
        /// Stops the readers once the putting ends, however it ends.
        struct Stop<'a>(&'a (parking_lot::Mutex<(usize, bool)>, parking_lot::Condvar));
        impl Drop for Stop<'_> {
            fn drop(&mut self) {
                self.0.0.lock().1 = true;
                self.0.1.notify_all();
            }
        }
        let _stop = Stop(&room);
        let mut waiting = std::collections::BTreeMap::new();
        let mut at = 0;
        for (i, item) in receive {
            waiting.insert(i, item);
            while let Some(item) = waiting.remove(&at) {
                let go_on = put(at, item);
                at += 1;
                // let go of: another may be read
                room.0.lock().0 += 1;
                room.1.notify_one();
                if !go_on {
                    return;
                }
            }
        }
    });
}

/// Layers' pixels as they are, waiting for the GPU.
pub(crate) fn opened(layers: Vec<(LayerId, Vec<u8>)>) -> Vec<(LayerId, Opened)> {
    layers.into_iter().map(|(id, rgba)| (id, Opened::Pixels(rgba))).collect()
}

/// Waiting layers' pixels, `width` × `height`, and the layers that couldn't be read (left out).
#[cfg(test)]
pub(crate) fn opened_pixels(
    layers: Vec<(LayerId, Opened)>,
    width: u32,
    height: u32,
) -> (Vec<(LayerId, Vec<u8>)>, Vec<LayerId>) {
    let mut unread = Vec::new();
    let pixels = layers
        .into_iter()
        .filter_map(|(id, layer)| match layer.pixels(width, height) {
            Ok(rgba) => Some((id, rgba)),
            Err(e) => {
                log::error!("layer {id:?}: {e}");
                unread.push(id);
                None
            }
        })
        .collect();
    (pixels, unread)
}

/// The layers named `names` couldn't be read, as the app tells it.
pub(crate) fn unreadable_said(names: &[String]) -> String {
    match names {
        [one] => format!("The layer “{one}” couldn't be read and shows empty. Its file is kept as it was."),
        _ => format!(
            "{} layers couldn't be read and show empty: {}. Their files are kept as they were.",
            names.len(),
            names.join(", ")
        ),
    }
}

/// Where a layer's file that couldn't be read is kept once the layer is painted on: beside the
/// layers (whose folder a save tidies), never written over.
pub(crate) fn unreadable_path(dir: &Path, id: LayerId) -> PathBuf {
    dir.join(format!("unreadable-{}.png", id.0))
}

/// Keeps this occurrence of a layer's unreadable file aside before a save
/// replaces or tidies it away. An earlier recovery file may contain wholly
/// different bytes: preserve it and reserve another name instead.
fn keep_unreadable_aside(dir: &Path, id: LayerId) -> Result<(), MobileError> {
    crate::gallery::preserve_unreadable_member(&layer_path(dir, id), &unreadable_path(dir, id))
        .map_err(|e| file_error(crate::message!("keeping a layer's unreadable file"), e))
}

/// A PNG's RGBA8 pixels, which must be `width` × `height`.
pub(crate) fn read_png(path: &Path, width: u32, height: u32) -> Result<Vec<u8>, MobileError> {
    let file = fs::File::open(path).map_err(|e| file_error(crate::message!("opening a layer"), e))?;
    decode_png(BufReader::new(file), width, height)
}

/// The RGBA8 pixels of the PNG `from` reads, which must be `width` × `height`.
fn decode_png(from: impl std::io::BufRead + std::io::Seek, width: u32, height: u32) -> Result<Vec<u8>, MobileError> {
    decode_png_into(from, width, height, false)
}

/// As [`decode_png`]; `fit`, a PNG of another size is taken from its top left corner into
/// `width` × `height` (cut, or clear where it is smaller).
fn decode_png_into(
    from: impl std::io::BufRead + std::io::Seek,
    width: u32,
    height: u32,
    fit: bool,
) -> Result<Vec<u8>, MobileError> {
    let decoder = png::Decoder::new(from);
    let mut reader = decoder.read_info().map_err(|e| file_error(crate::message!("opening a layer"), e))?;
    let (color, depth) = reader.output_color_type();
    let (w, h, interlaced) = (reader.info().width, reader.info().height, reader.info().interlaced);
    let sized = w == width && h == height;
    if (!sized && !fit) || color != png::ColorType::Rgba || depth != png::BitDepth::Eight {
        return Err(file_error(crate::message!("opening a layer"), format!("{w}×{h} {color:?}")));
    }
    // (a smaller one is how a save leaves out the clear rows and columns at a layer's bottom and
    // right, see `write_layer_file`; a larger one is a crop's save cut short)
    if w > width || h > height {
        log::warn!("a layer of {w}×{h} opened into {width}×{height}, from its top left");
    }
    let line = width as usize * 4;
    let mut buf = vec![0; line * height as usize];
    if interlaced {
        // not one of ours: whole or not at all
        let mut whole = vec![0; w as usize * 4 * h as usize];
        reader.next_frame(&mut whole).map_err(|e| file_error(crate::message!("opening a layer"), e))?;
        for (row, from) in buf.chunks_mut(line).zip(whole.chunks(w as usize * 4)) {
            for (to, from) in row.iter_mut().zip(from) {
                *to = *from;
            }
        }
        return Ok(buf);
    }
    // row by row: one damaged part way keeps the rows before the damage (the rest clear) rather
    // than the whole layer being lost
    for (y, row) in buf.chunks_mut(line).enumerate().take(h as usize) {
        match reader.next_row() {
            Ok(Some(read)) => {
                for (to, from) in row.iter_mut().zip(read.data()) {
                    *to = *from;
                }
            }
            Ok(None) => break,
            Err(e) if y == 0 => return Err(file_error(crate::message!("opening a layer"), e)),
            Err(e) => {
                log::error!("a layer read as far as row {y}: {e}");
                break;
            }
        }
    }
    Ok(buf)
}

/// Premultiplied RGBA8 pixels with straight alpha instead.
impl CanvasSession {
    /// The flattened picture as it is exported, full size: its width, height, pixels (straight
    /// RGBA8; a CMYK canvas's as its press prints them) and the colour profile they are in.
    fn finished_picture(
        &self,
        run: &crate::export_run::ExportRun<'_>,
    ) -> Result<(u32, u32, Vec<u8>, Vec<u8>), MobileError> {
        self.exported(0.0);
        run.stage("waiting for the canvas", "")?;
        let (w, h, rgba, icc) = {
            let mut guard = self.shared.lock_finished_for_export(run)?;
            let st = &mut *guard;
            st.finish_stroke();
            st.settle();
            let (w, h) = (st.doc.width(), st.doc.height());
            run.say(&format!("{w}×{h}, {} layers", st.doc.layers().len()));
            let icc = st.doc.picture_icc();
            let proof = proof_table(&st.doc);
            let (Some(canvas), Some(gpu)) = (st.canvas.as_mut(), st.gpu.as_ref()) else {
                return Err(file_error(
                    crate::message!("reading the picture"),
                    crate::tr("the canvas is not shown yet"),
                ));
            };
            run.stage("reading the picture", "")?;
            canvas.render_finished(gpu, &mut st.doc);
            let rgba = canvas.read_composite(gpu).map_err(|e| file_error(crate::message!("reading the picture"), e))?;
            (w, h, rgba, (icc, proof))
        };
        run.stage("making it ready to write", "")?;
        let (icc, proof) = icc;
        let mut straight = rgba;
        straighten(&mut straight);
        if let Some(table) = proof {
            table.apply_rgba(&mut straight, false);
        }
        Ok((w, h, straight, icc))
    }
}

/// What an artwork called `name` is called as a file it is exported to, before the extension:
/// its letters, digits, spaces, `_` and `-` (the rest left out, the ends trimmed), or "Untitled
/// Artwork" with none left; a layered package's (`package`) with underscores for its spaces.
#[uniffi::export]
pub fn export_file_name(name: String, package: bool) -> String {
    let kept: String = name.chars().filter(|c| c.is_alphanumeric() || " _-".contains(*c)).collect();
    let base = match kept.trim() {
        "" => "Untitled Artwork",
        k => k,
    };
    if package { base.replace(' ', "_") } else { base.to_owned() }
}

/// How finely JPEGs are written (1..100): fine enough to keep a painting's edges and grain.
pub(crate) const JPEG_QUALITY: u8 = 92;

/// Straight RGBA8 pixels laid onto white, as RGB8 (for a JPEG, which has nothing see-through); an
/// error if there is no memory for them (a big canvas's, on a computer short of it), not a crash.
pub(crate) fn onto_white(rgba: &[u8]) -> Result<Vec<u8>, MobileError> {
    let (pixels, _) = rgba.as_chunks::<4>();
    let mut out = Vec::new();
    out.try_reserve_exact(pixels.len() * 3).map_err(|e| file_error(crate::message!("making the picture"), e))?;
    for &[r, g, b, a] in pixels {
        let a = u16::from(a);
        let over = |c: u8| ((u16::from(c) * a + 255 * (255 - a) + 127) / 255) as u8;
        out.extend_from_slice(&[over(r), over(g), over(b)]);
    }
    Ok(out)
}

/// [`straight_alpha`] in place, in pieces made side by side.
pub(crate) fn straighten(rgba: &mut [u8]) {
    menrva_engine::par::each_part(rgba, 1 << 20, |piece| {
        for px in piece.as_chunks_mut::<4>().0 {
            let [r, g, b, a] = *px;
            let alpha = u32::from(a);
            let un = |c: u8| (u32::from(c) * 255 + alpha / 2).checked_div(alpha).map_or(0, |v| v.min(255) as u8);
            *px = [un(r), un(g), un(b), a];
        }
    });
}

pub(crate) fn straight_alpha(rgba: &[u8]) -> Vec<u8> {
    // in pieces made side by side
    let pieces: Vec<&[u8]> = rgba.chunks(1 << 20).collect();
    let made = menrva_engine::par::side_by_side(&pieces, |piece| straight_piece(piece));
    let mut out = Vec::with_capacity(rgba.len());
    for (piece, made) in pieces.iter().zip(made) {
        out.extend_from_slice(&made.unwrap_or_else(|| straight_piece(piece)));
    }
    out
}

/// [`straight_alpha`] of one piece (whole pixels).
fn straight_piece(rgba: &[u8]) -> Vec<u8> {
    let (pixels, _) = rgba.as_chunks::<4>();
    let mut out = Vec::with_capacity(rgba.len());
    for &[r, g, b, a] in pixels {
        let alpha = u32::from(a);
        let un = |c: u8| (u32::from(c) * 255 + alpha / 2).checked_div(alpha).map_or(0, |v| v.min(255) as u8);
        out.extend_from_slice(&[un(r), un(g), un(b), a]);
    }
    out
}

/// How bringing in a document's pages went.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum PagesOutcome {
    Imported,
    /// More pages than a canvas their size holds as layers (`most`).
    TooManyPages {
        most: u32,
    },
    /// A page couldn't be read.
    Unreadable,
}

/// Makes an artwork named `name` in the folder `dir` from `count` pages, each a `width` x `height`
/// PNG `page-N.png` (N from 1) in the folder `pages`: a layer each, "Page N", the first at the
/// bottom, with Page Assist on and `dpi` its resolution. Used for a PDF's pages.
#[uniffi::export]
pub fn import_pages(
    pages: String,
    count: u32,
    width: u32,
    height: u32,
    dpi: f32,
    dir: String,
    name: String,
) -> PagesOutcome {
    use menrva_engine::document::Layer;
    let most = menrva_engine::document::canvas_edge_most();
    let (w, h) = (width.clamp(1, most), height.clamp(1, most));
    let most = Document::new(w, h).layer_cap();
    if count as usize > most {
        return PagesOutcome::TooManyPages { most: u32::try_from(most).unwrap_or(u32::MAX) };
    }
    let mut layers = Vec::new();
    let mut pixels = Vec::new();
    for n in 1..=count.max(1) {
        let id = LayerId(u64::from(n));
        match read_png(&Path::new(&pages).join(format!("page-{n}.png")), w, h) {
            Ok(rgba) => pixels.push((id, rgba)),
            Err(e) => {
                log::error!("a page: {e}");
                return PagesOutcome::Unreadable;
            }
        }
        layers.push(Layer {
            id,
            name: format!("Page {n}"),
            visible: true,
            opacity: 1.0,
            blend: BlendMode::Normal,
            alpha_lock: false,
            clipped: false,
            locked: false,
            reference: false,
            kind: LayerKind::Paint,
            parent: None,
            collapsed: false,
            text: None,
            private: false,
            assisted: false,
            plugin: None,
            filter: None,
            marks: Default::default(),
            outside: None,
        });
    }
    let mut doc = Document::from_layers(w, h, layers, LayerId(1));
    if dpi.is_finite() && dpi > 0.0 {
        doc.dpi = dpi.clamp(1.0, 9999.0);
    }
    doc.animation = Some(menrva_engine::animation::Animation { pages: true, ..Default::default() });
    let (name, generated) = crate::artwork_title::normalized(&name, crate::DEFAULT_NAME);
    // the first page is the gallery's thumbnail until the artwork is opened
    let first = pixels.first().map(|(_, p)| thumbnail(p, w, h, THUMBNAIL_SIDE));
    // the folder isn't an artwork until it is whole (taken away if the app stops meanwhile)
    let importing = match crate::gallery::Importing::begin(Path::new(&dir)) {
        Ok(importing) => importing,
        Err(e) => {
            log::error!("admitting page import journal: {e}");
            return PagesOutcome::Unreadable;
        }
    };
    let session = CanvasSession::with_document_title(doc, name, generated, pixels);
    if let Err(e) = session.save(dir.clone()) {
        log::error!("saving imported pages: {e}");
        return PagesOutcome::Unreadable;
    }
    if let Some((tw, th, thumb)) = first
        && let Err(e) = write_atomically(&Path::new(&dir).join("thumbnail.png"), |p| write_png(p, tw, th, &thumb, &[]))
    {
        log::error!("imported pages' thumbnail: {e}");
    }
    if importing.done() { PagesOutcome::Imported } else { PagesOutcome::Unreadable }
}

/// How bringing in a PSD went.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum PsdOutcome {
    Imported,
    /// More layers than a canvas its size holds (`most`): none of it comes in.
    TooManyLayers {
        most: u32,
    },
    /// A canvas larger than this device holds (its sides, or a layer's memory).
    TooLarge,
    /// A colour mode or sample depth not admitted by the PSD parser.
    Unsupported,
    /// Not a PSD, or damaged.
    Unreadable,
}

/// The time-lapse the package at `path` keeps, its segments written into the folder `dir` as
/// `segment-N.mp4` (N from 1, in order); none if it keeps none.
#[uniffi::export]
pub fn package_time_lapse(path: String, dir: String) -> Result<Option<PackageTimeLapse>, MobileError> {
    let bytes = fs::read(&path).map_err(|e| file_error(crate::message!("opening the file"), e))?;
    let Some(t) = menrva_engine::native::read_time_lapse(&bytes)
        .map_err(|e| file_error(crate::message!("opening the file"), format!("{e:?}")))?
    else {
        return Ok(None);
    };
    let dir = Path::new(&dir);
    if !t.segments.is_empty() {
        fs::create_dir_all(dir).map_err(|e| file_error(crate::message!("saving the time-lapse"), e))?;
    }
    let mut segments = Vec::with_capacity(t.segments.len());
    for (i, data) in t.segments.iter().enumerate() {
        let file = dir.join(format!("segment-{}.mp4", i + 1));
        crate::storage::write(&file, data).map_err(|e| file_error(crate::message!("saving the time-lapse"), e))?;
        segments.push(file.to_string_lossy().into_owned());
    }
    Ok(Some(PackageTimeLapse {
        recording: t.recording,
        quality: t.quality,
        resolution: t.resolution,
        hevc: t.hevc,
        segments,
        width: t.frame_size.0,
        height: t.frame_size.1,
        fps: t.fps,
        bitrate: t.bitrate,
    }))
}

/// Keeps the preview the layered package at `path` brings (its `QuickLook/Thumbnail.png`) as the
/// gallery's thumbnail of the artwork made of it in the folder `dir`, until that is opened and
/// saved; false if it brings none (or it can't be kept).
#[uniffi::export]
pub fn keep_package_thumbnail(path: String, dir: String) -> bool {
    // Bound the *optional* preview before ZIP extraction, not the artwork package. The
    // retained bytes remain opaque: thumbnail display has its own format/extent admission.
    const MAX_PREVIEW_ENTRY: usize = 8 << 20;
    let Some(zip) = menrva_engine::zip::ZipReader::open(Path::new(&path)) else {
        return false;
    };
    let mut matches = zip.facts().filter(|f| f.name == PACKAGE_PREVIEW);
    let Some(fact) = matches.next() else {
        return false;
    };
    if matches.next().is_some()
        || !fact.plain
        || fact.encrypted
        || fact.size > MAX_PREVIEW_ENTRY
        || fact.compressed > MAX_PREVIEW_ENTRY
    {
        return false;
    }
    let Some(png) = zip.read(PACKAGE_PREVIEW) else {
        return false;
    };
    let kept = write_atomically(&Path::new(&dir).join("thumbnail.png"), |p| {
        crate::storage::write(p, &png).map_err(|e| file_error(crate::message!("keeping the package's preview"), e))
    });
    if let Err(e) = &kept {
        log::error!("{e}");
    }
    kept.is_ok()
}

/// Where a layered package keeps its preview.
const PACKAGE_PREVIEW: &str = "QuickLook/Thumbnail.png";

/// Makes the layered PSD (or PSB) at `path` an artwork named `name` in the folder `dir`: its
/// layers, groups and masks, and its flattened picture as the gallery's thumbnail until opened.
/// The file is only read, a part at a time where it is needed: each layer is read and written as
/// a file of its own a few at a time, so a file of many layers is never all in memory, and the
/// document goes last, so an import cut short (the app stopped) leaves no artwork in the gallery.
#[uniffi::export]
pub fn import_psd(path: String, dir: String, name: String) -> PsdOutcome {
    use menrva_engine::psd::{self, FileSource, PsdError};
    let file = match FileSource::open(Path::new(&path)) {
        Ok(f) => f,
        Err(e) => {
            log::error!("opening a PSD: {e}");
            return PsdOutcome::Unreadable;
        }
    };
    let art = match psd::open(&file) {
        Ok(a) => a,
        Err(PsdError::TooManyLayers(most)) => {
            return PsdOutcome::TooManyLayers { most: u32::try_from(most).unwrap_or(u32::MAX) };
        }
        Err(PsdError::TooLarge) => return PsdOutcome::TooLarge,
        Err(PsdError::Unsupported(_)) => return PsdOutcome::Unsupported,
        Err(e) => {
            log::error!("reading a PSD: {e:?}");
            return PsdOutcome::Unreadable;
        }
    };
    if art.salvaged {
        log::warn!("a PSD's layers couldn't be read: its flattened picture came in as its one layer");
    }
    log::info!(
        "importing a PSD: {} x {}, {} layers",
        art.document.width(),
        art.document.height(),
        art.document.layers().len()
    );
    // the folder isn't an artwork until it is whole (taken away if the app stops meanwhile)
    let importing = match crate::gallery::Importing::begin(Path::new(&dir)) {
        Ok(importing) => importing,
        Err(e) => {
            log::error!("admitting PSD import journal: {e}");
            return PsdOutcome::Unreadable;
        }
    };
    match write_psd_artwork(&art, Path::new(&dir), name) {
        Ok(()) => {
            if !importing.done() {
                return PsdOutcome::Unreadable;
            }
            let approximations = art.blend_approximations();
            if !approximations.is_empty() {
                log::warn!(
                    "PSD import: {} editable paint layer blend mode(s) approximated as Normal; source keys are not round-tripped",
                    approximations.len()
                );
                // Bound the diagnostic even for a file with many layers. Log raw key bytes and
                // native IDs, not the imported file's layer names, paths or artwork contents.
                for a in approximations.iter().take(8) {
                    log::warn!("PSD import: layer {:?}, unsupported blend key {:02x?}", a.layer, a.source_key);
                }
            }
            let approximations = art.composition_approximations();
            if !approximations.is_empty() {
                log::warn!(
                    "PSD import: {} group composition or clipping approximation(s); layers remain editable",
                    approximations.len()
                );
                for a in approximations.iter().take(8) {
                    log::warn!("PSD import composition approximation: {a:?}");
                }
            }
            PsdOutcome::Imported
        }
        Err(e) => {
            log::error!("saving an imported PSD: {e}");
            PsdOutcome::Unreadable
        }
    }
}

/// The PSD's artwork written into the folder `dir`, named `name`: each layer read and written whole
/// as it is read (a few side by side, as many as the memory work side by side may hold takes: each
/// holds its pixels, what they are read from, and its file), none for a clear one; the thumbnail;
/// the document last.
fn write_psd_artwork<S: menrva_engine::psd::Source + ?Sized>(
    art: &menrva_engine::psd::PsdArtwork<'_, S>,
    dir: &Path,
    name: String,
) -> Result<(), MobileError> {
    let (w, h) = (art.document.width(), art.document.height());
    fs::create_dir_all(dir.join("layers")).map_err(|e| file_error(crate::message!("making the folder"), e))?;
    let ids = art.layers_with_pixels();
    let each = w as usize * h as usize * 4 * 3;
    let written = menrva_engine::par::side_by_side_within(&ids, each, |&id| -> Result<bool, MobileError> {
        let Some(rgba) = art.pixels(id) else { return Ok(false) };
        write_atomically(&layer_path(dir, id), |p| write_layer_file(p, w, h, &rgba))?;
        Ok(true)
    });
    let mut files = Vec::with_capacity(ids.len());
    for (id, done) in ids.iter().zip(written) {
        match done.unwrap_or_else(|| Err(file_error(crate::message!("writing a layer"), crate::tr("it stopped")))) {
            Ok(true) => files.push((*id, Opened::File(layer_path(dir, *id)))),
            Ok(false) => {}
            Err(e) => return Err(e),
        }
    }
    // the gallery's thumbnail until it is opened: the flattened picture on the white of a new
    // canvas, made small as it is read
    if let Some((tw, th, thumb)) = art.thumbnail(THUMBNAIL_SIDE)
        && let Err(e) = write_atomically(&dir.join("thumbnail.png"), |p| write_png(p, tw, th, &thumb, &[]))
    {
        log::error!("an imported PSD's thumbnail: {e}");
    }
    // the document last, its layers the files just written
    let generated = name.trim().is_empty();
    let name = if generated { crate::DEFAULT_NAME.to_owned() } else { name };
    let session = CanvasSession::with_document_title(art.document.clone(), name, generated, Vec::new());
    session.shared.lock().pending_pixels = files;
    session.save(dir.to_string_lossy().into_owned())
}

/// The picture scaled down (box filter) to fit `side`, straight alpha, for viewing elsewhere.
/// A picture (`width` x `height`, RGBA) turned `turns` quarter turns clockwise.
fn turned(width: u32, height: u32, rgba: Vec<u8>, turns: u8) -> (u32, u32, Vec<u8>) {
    let turns = u32::from(turns % 4);
    let rgba = menrva_engine::native::orient(rgba, width as usize, height as usize, 4, turns, false, false);
    if turns % 2 == 1 { (height, width, rgba) } else { (width, height, rgba) }
}

pub(crate) fn thumbnail(rgba: &[u8], width: u32, height: u32, side: u32) -> (u32, u32, Vec<u8>) {
    let scale = (side as f32 / width.max(height).max(1) as f32).min(1.0);
    let (tw, th) = (((width as f32 * scale).round() as u32).max(1), ((height as f32 * scale).round() as u32).max(1));
    // at full size each pixel is only made straight
    let whole = width as usize * height as usize * 4;
    if (tw, th) == (width, height)
        && let Some(all) = rgba.get(..whole)
    {
        return (tw, th, straight_alpha(all));
    }
    // each row averaged on its own, side by side
    let rows: Vec<u32> = (0..th).collect();
    let made = menrva_engine::par::side_by_side(&rows, |&ty| thumbnail_row(rgba, width, height, tw, th, ty));
    let mut out = Vec::with_capacity(tw as usize * th as usize * 4);
    for (&ty, row) in rows.iter().zip(made) {
        out.extend_from_slice(&row.unwrap_or_else(|| thumbnail_row(rgba, width, height, tw, th, ty)));
    }
    (tw, th, out)
}

/// A layer's thumbnail as the canvas makes one: the part of it painted on (a mask's, what isn't
/// white; all of it, if nothing is), scaled down to fit `side`, premultiplied.
fn layer_thumbnail_of(rgba: &[u8], width: u32, height: u32, mask: bool, side: u32) -> (u32, u32, Vec<u8>) {
    let painted = |p: &[u8; 4]| if mask { p[0] < 255 } else { p[3] > 0 };
    let row_bytes = width as usize * 4;
    let mut bounds: Option<[usize; 4]> = None;
    for (y, row) in rgba.chunks_exact(row_bytes.max(4)).take(height as usize).enumerate() {
        let pixels = row.as_chunks::<4>().0;
        let Some(first) = pixels.iter().position(painted) else { continue };
        let last = pixels.iter().rposition(painted).unwrap_or(first);
        bounds = Some(match bounds {
            Some([x0, y0, x1, _]) => [x0.min(first), y0, x1.max(last + 1), y + 1],
            None => [first, y, last + 1, y + 1],
        });
    }
    let Some([x0, y0, x1, y1]) = bounds else { return premultiplied_thumbnail(rgba, width, height, side) };
    let mut cut = Vec::with_capacity((x1 - x0) * (y1 - y0) * 4);
    for y in y0..y1 {
        cut.extend_from_slice(rgba.get(y * row_bytes + x0 * 4..y * row_bytes + x1 * 4).unwrap_or_default());
    }
    premultiplied_thumbnail(&cut, (x1 - x0) as u32, (y1 - y0) as u32, side)
}

/// The picture (premultiplied) scaled down (box filter) to fit `side`, still premultiplied: a
/// layer's thumbnail.
pub(crate) fn premultiplied_thumbnail(rgba: &[u8], width: u32, height: u32, side: u32) -> (u32, u32, Vec<u8>) {
    let scale = (side as f32 / width.max(height).max(1) as f32).min(1.0);
    let (tw, th) = (((width as f32 * scale).round() as u32).max(1), ((height as f32 * scale).round() as u32).max(1));
    let whole = width as usize * height as usize * 4;
    if (tw, th) == (width, height)
        && let Some(all) = rgba.get(..whole)
    {
        return (tw, th, all.to_vec());
    }
    let mut out = Vec::with_capacity(tw as usize * th as usize * 4);
    for ty in 0..th {
        out.extend_from_slice(&thumbnail_row_as(rgba, width, height, tw, th, ty, false));
    }
    (tw, th, out)
}

/// Row `ty` of [`thumbnail`]'s `tw` x `th` picture: each pixel the average of the premultiplied
/// pixels it covers, made straight.
fn thumbnail_row(rgba: &[u8], width: u32, height: u32, tw: u32, th: u32, ty: u32) -> Vec<u8> {
    thumbnail_row_as(rgba, width, height, tw, th, ty, true)
}

/// [`thumbnail_row`], made `straight` or left premultiplied.
fn thumbnail_row_as(rgba: &[u8], width: u32, height: u32, tw: u32, th: u32, ty: u32, straight: bool) -> Vec<u8> {
    let mut out = Vec::with_capacity((tw * 4) as usize);
    {
        let (y0, y1) = (ty * height / th, ((ty + 1) * height / th).max(ty * height / th + 1));
        for tx in 0..tw {
            let (x0, x1) = (tx * width / tw, ((tx + 1) * width / tw).max(tx * width / tw + 1));
            let mut sum = [0u32; 4];
            let mut n = 0u32;
            for y in y0..y1.min(height) {
                for x in x0..x1.min(width) {
                    let i = ((y * width + x) * 4) as usize;
                    if let Some(px) = rgba.get(i..i + 4) {
                        for (s, v) in sum.iter_mut().zip(px) {
                            *s += u32::from(*v);
                        }
                        n += 1;
                    }
                }
            }
            let n = n.max(1);
            let [r, g, b, a] = sum.map(|s| s / n);
            if !straight {
                out.extend_from_slice(&[r, g, b, a].map(|c| c.min(255) as u8));
                continue;
            }
            // premultiplied to straight
            let un = |c: u32| (c * 255 + a / 2).checked_div(a).map_or(0, |v| v.min(255) as u8);
            out.extend_from_slice(&[un(r), un(g), un(b), a as u8]);
        }
    }
    out
}

#[cfg(test)]
mod material_projection_save_tests {
    use super::*;
    use crate::history_size_tests::{new_canvas, opened, text};
    use menrva_engine::{
        geom::IRect,
        material_binding::{BlobKind, BlobRef, MaterialBinding},
    };
    use menrva_gpu::{Gpu, STORE_OIL_BOUND, STORE_OIL_MATERIAL};
    use std::collections::BTreeMap;
    use std::sync::PoisonError;

    #[derive(Debug, PartialEq, Eq)]
    struct NativeState {
        visible: Vec<u8>,
        store: Option<(u32, Vec<Vec<u8>>, Option<MaterialBinding>)>,
    }
    fn actual(s: &CanvasSession, id: LayerId) -> NativeState {
        let mut guard = s.shared.lock();
        let st = &mut *guard;
        let (c, g) = (st.canvas.as_mut().unwrap(), st.gpu.as_ref().unwrap());
        c.render(g, &mut st.doc, None);
        let visible = c.read_layer(g, id).unwrap();
        let store = c.store(id).map(|store| {
            (store.kind, store.planes.iter().map(|p| c.read_layer(g, *p).unwrap()).collect(), store.material.clone())
        });
        NativeState { visible, store }
    }
    fn inventory(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
        fn walk(root: &Path, at: &Path, out: &mut BTreeMap<PathBuf, Vec<u8>>) {
            for entry in fs::read_dir(at).unwrap() {
                let p = entry.unwrap().path();
                if p.is_dir() {
                    walk(root, &p, out);
                } else {
                    out.insert(p.strip_prefix(root).unwrap().to_path_buf(), fs::read(&p).unwrap());
                }
            }
        }
        let mut out = BTreeMap::new();
        walk(dir, dir, &mut out);
        out
    }
    fn native_projection_guard(palette: Option<BlobRef>) {
        let gpu = Gpu::headless().expect("actual native GPU required for material snapshot witness");
        let dir = std::env::temp_dir().join(format!("menrva-held-material-save-{}", crate::gallery::fresh_name()));
        let s = new_canvas(&gpu, 16, 16);
        let id = s.shared.lock().doc.current();
        let kind = if palette.is_some() { STORE_OIL_BOUND } else { STORE_OIL_MATERIAL };
        let commit = |s: &CanvasSession, n: u8, revision: u64| {
            let mut guard = s.shared.lock();
            let st = &mut *guard;
            let (c, g) = (st.canvas.as_mut().unwrap(), st.gpu.as_ref().unwrap());
            c.render(g, &mut st.doc, None);
            // Carrier fixture, not a claimed spectral or measured optical
            // result. Physical stock and opaque/visible bytes are actual GPU
            // transactions. Kind4 uses the canonical local-standard palette.
            let mut raw = vec![[0, 0, 0, 255].repeat(16); 7];
            for q in raw[0].as_chunks_mut::<4>().0 {
                q[0] = n;
            }
            let shown = [n * 10, 20, 10, 255].repeat(16);
            let rect = IRect::new(2, 2, 6, 6);
            let cv = c.id();
            let version = c.layer_version(id);
            let result = if let Some(palette) = &palette {
                let binding = MaterialBinding::new(revision, palette.clone(), None).unwrap();
                c.commit_bound_oil_material_region(g, &st.doc, id, cv, version, rect, &shown, &raw, binding)
            } else {
                c.commit_oil_material_region(g, &st.doc, id, cv, version, rect, &shown, &raw)
            };
            assert!(result.unwrap());
        };
        let store_path = crate::layer_store::store_path(&dir, id);
        let check_disk = |wanted: &NativeState| {
            let bytes = fs::read(&store_path).unwrap();
            let stored = crate::layer_store::decode(&bytes, (16, 16)).unwrap();
            let (kind, raw, binding) = wanted.store.as_ref().unwrap();
            assert_eq!(stored.kind, *kind);
            assert_eq!(&stored.planes, raw);
            assert_eq!(&stored.material, binding);
            assert_eq!(stored.layer_hash, pixels_hash(&wanted.visible));
            let pixels = layer_png(&fs::read(layer_path(&dir, id)).unwrap(), 16, 16).unwrap();
            assert_eq!(pixels, wanted.visible);
        };

        commit(&s, 5, 1);
        let first = actual(&s, id);
        assert_eq!(first.store.as_ref().unwrap().0, kind);
        s.save(text(&dir)).unwrap();
        check_disk(&first);
        let last_disk = inventory(&dir);

        // A real newer material edit before Transform makes pre-tool autosave
        // have work to keep; the old disk state remains intact on refusal.
        commit(&s, 8, 2);
        let before = actual(&s, id);
        assert_ne!(before, first);
        assert!(s.transform_begin().is_some());
        assert!(s.transform_set_size(8.0, 8.0).is_some());
        let preview = actual(&s, id);
        assert_ne!(preview.visible, before.visible, "actual moved/scaled GPU preview");
        assert_eq!(preview.store, before.store, "raw material did not follow the preview");
        let changed = {
            let st = s.shared.lock();
            let c = st.canvas.as_ref().unwrap();
            assert!(c.material_projection_held(id));
            assert!(c.has_held_material_projection());
            c.changed().clone()
        };
        assert!(changed.contains(&id));

        // Read-ahead refuses the actual visible held owner, and removes a
        // previously cached preview receipt. Also drive snapshot admission
        // against that exact current cached preview and the fallback path.
        let (mut ahead, known) = {
            let mut saved = s.shared.saving.lock().unwrap_or_else(PoisonError::into_inner);
            (LayersAhead::new(&dir, &mut saved), saved.known(&dir))
        };
        {
            let st = s.shared.lock();
            let (c, g) = (st.canvas.as_ref().unwrap(), st.gpu.as_ref().unwrap());
            let bytes = c.start_reading_layer(g, id).unwrap().pixels().unwrap();
            assert_eq!(bytes, preview.visible);
            ahead.layers.insert(
                id,
                ReadLayer {
                    canvas: c.id(),
                    version: c.layer_version(id),
                    hash: pixels_hash(&bytes),
                    rgba: Some(bytes),
                },
            );
        }
        {
            let mut st = s.shared.lock();
            assert!(
                st.save_snapshot(&dir, &known, Some(&mut ahead), false, None).is_err(),
                "current-preview read ahead cannot publish retained raw material"
            );
            assert!(
                st.save_snapshot(&dir, &known, None, false, None).is_err(),
                "fallback cannot pair pre-transform pixels with the live preview"
            );
            let prior_doc = st.before_tool().expect("ordinary transform pre-tool doc");
            assert!(
                st.save_snapshot(&dir, &known, Some(&mut ahead), true, Some(prior_doc)).is_err(),
                "pre-tool snapshot still refuses held material"
            );
        }
        s.read_layers_ahead(&mut ahead, &dir, &known).unwrap();
        assert!(!ahead.layers.contains_key(&id), "held owner's preview cache purged");
        {
            let mut saved = s.shared.saving.lock().unwrap_or_else(PoisonError::into_inner);
            assert!(s.save_before_tool(&mut saved, &text(&dir)).is_err(), "actual pre-tool autosave owner refusal");
        }
        assert!(s.save(text(&dir)).is_err(), "actual explicit save must refuse");
        assert_eq!(inventory(&dir), last_disk, "previous complete artwork and history are untouched");
        assert_eq!(actual(&s, id), preview, "refusal did not commit, flatten, cancel or repaint preview");
        assert!(s.shared.lock().canvas.as_ref().unwrap().changed().contains(&id), "dirty receipt survived refusal");

        s.transform_end(false);
        assert_eq!(actual(&s, id), before, "cancel restores exactly the original visible and raw owner");
        assert!(!s.shared.lock().canvas.as_ref().unwrap().has_held_material_projection());
        s.save(text(&dir)).unwrap();
        check_disk(&before);

        // Commit the ordinary transform deliberately: its existing one-step
        // flatten is not changed by this fix, and undo restores exact kind3/4
        // raw and visible bytes, including via durable history reopen.
        assert!(s.transform_begin().is_some());
        assert!(s.transform_set_size(8.0, 8.0).is_some());
        s.transform_end(true);
        let committed = actual(&s, id);
        assert_ne!(committed.visible, before.visible);
        assert!(committed.store.is_none(), "ordinary transform commit flattens the material owner");
        s.save(text(&dir)).unwrap();
        assert!(!store_path.exists());
        drop(s);
        let reopened = opened(&dir, &gpu);
        assert_eq!(actual(&reopened, id), committed);
        assert!(reopened.undo().is_some());
        assert_eq!(actual(&reopened, id), before, "durable inverse restores both material and visible pixels");
        reopened.save(text(&dir)).unwrap();
        check_disk(&before);
        assert_eq!(gpu.errors(), 0);
        drop(reopened);
        fs::remove_dir_all(dir).unwrap();
        eprintln!(
            "MATERIAL HELD SNAPSHOT NATIVE EXECUTED kind={kind}: cache/fallback/pre-tool/explicit refusal, cancel, commit, durable inverse"
        );
    }
    #[test]
    fn actual_kind3_transform_preview_never_saves_a_split_material_owner() {
        native_projection_guard(None);
    }
    #[test]
    #[ignore = "requires exact original local CIE D65 and 1931 CMF files and native GPU"]
    fn actual_kind4_transform_preview_never_saves_a_split_material_owner() {
        let bytes = |key: &str| fs::read(std::env::var_os(key).expect("authorized local CIE source path")).unwrap();
        let palette = crate::spectral_palette::Palette::authored_four(
            &bytes("PROCRAFT_PIGMENT_D65_CSV"),
            &bytes("PROCRAFT_PIGMENT_CMF_CSV"),
        )
        .unwrap();
        let blob = BlobRef::from_body(BlobKind::Palette, palette.wire_arc()).unwrap();
        native_projection_guard(Some(blob));
    }
}

#[cfg(test)]
mod read_window_tests {
    use super::ReadWindow;
    use std::cell::Cell;
    use std::time::{Duration, Instant};

    #[test]
    fn a_busy_look_yields_after_one_shared_budget_even_if_history_would_keep_changing() {
        let start = Instant::now();
        let slice = Duration::from_millis(9);
        let due = start + slice;
        let clock = Cell::new(start);
        let mut window = ReadWindow::Before(due);
        let waits = Cell::new(0);
        let mut admitted = 0;
        for _ in 0..256 {
            if window.admit(
                || clock.get(),
                || false,
                |most| {
                    waits.set(waits.get() + 1);
                    assert_eq!(most, due - clock.get());
                    clock.set(clock.get() + slice / 2);
                },
            ) {
                admitted += 1;
            }
        }
        assert_eq!((waits.get(), admitted), (2, 1));
        assert!(matches!(window, ReadWindow::Yielded));
        assert!(!window.admit(|| due, || true, |_| waits.set(waits.get() + 1)));
        assert_eq!(waits.get(), 2);
    }

    #[test]
    fn expired_busy_looks_do_not_wait_again_or_restart_a_refused_snapshot() {
        let due = Instant::now();
        let mut window = ReadWindow::Before(due);
        assert!(window.expired(due));
        let mut waited = false;
        assert!(!window.admit(|| due, || false, |_| waited = true));
        assert!(!waited);
    }

    #[test]
    fn quiet_reads_finish_and_manual_and_overdue_reads_keep_their_wait() {
        let due = Instant::now();
        let mut window = ReadWindow::Before(due);
        let full = |most| assert_eq!(most, crate::FRAMES_LAY_MOST);
        assert!(window.admit(|| due, || true, full));
        assert!(window.expired(due));
        let mut manual = ReadWindow::default();
        assert!(manual.admit(|| due, || false, full));
        assert!(!manual.expired(due));
    }
}

#[cfg(test)]
mod signature_tests {
    use super::*;

    #[test]
    fn a_package_s_preview_is_kept_as_the_thumbnail_until_opened() {
        let root = std::env::temp_dir().join(format!("procraft-package-preview-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let preview: Vec<u8> = (0..=255u8).cycle().take(1000).collect();
        let with = root.join("with.procreate");
        let mut zip = menrva_engine::zip::ZipWriter::new();
        zip.add("Document.archive", b"plist");
        zip.add(PACKAGE_PREVIEW, &preview);
        fs::write(&with, zip.finish()).unwrap();
        let without = root.join("without.procreate");
        let mut zip = menrva_engine::zip::ZipWriter::new();
        zip.add("Document.archive", b"plist");
        fs::write(&without, zip.finish()).unwrap();
        let dir = root.join("artwork");
        fs::create_dir_all(&dir).unwrap();
        let path = |p: &Path| p.to_string_lossy().into_owned();
        // a package with a preview: its 1000 bytes, as they are
        assert!(keep_package_thumbnail(path(&with), path(&dir)));
        assert_eq!(fs::read(dir.join("thumbnail.png")).unwrap(), preview);
        // one without, a file that isn't a zip, or none at all: nothing is kept, the thumbnail
        // there before stays
        fs::write(dir.join("thumbnail.png"), [7u8; 3]).unwrap();
        assert!(!keep_package_thumbnail(path(&without), path(&dir)));
        fs::write(root.join("not.zip"), b"not a zip").unwrap();
        assert!(!keep_package_thumbnail(path(&root.join("not.zip")), path(&dir)));
        assert!(!keep_package_thumbnail(path(&root.join("gone.procreate")), path(&dir)));
        assert_eq!(fs::read(dir.join("thumbnail.png")).unwrap(), [7u8; 3]);
        // A small compressed member with an oversized extracted preview is refused before
        // extraction; this is independent of PNG validity or the artwork's own size.
        let oversized = root.join("oversized.procreate");
        let mut zip = menrva_engine::zip::ZipWriter::new();
        zip.add(PACKAGE_PREVIEW, &vec![0; (8 << 20) + 1]);
        fs::write(&oversized, zip.finish()).unwrap();
        assert!(!keep_package_thumbnail(path(&oversized), path(&dir)));
        assert_eq!(fs::read(dir.join("thumbnail.png")).unwrap(), [7u8; 3]);
        let repeated = root.join("repeated.procreate");
        let mut zip = menrva_engine::zip::ZipWriter::new();
        zip.add(PACKAGE_PREVIEW, b"first");
        zip.add(PACKAGE_PREVIEW, b"second");
        fs::write(&repeated, zip.finish()).unwrap();
        assert!(!keep_package_thumbnail(path(&repeated), path(&dir)));
        assert_eq!(fs::read(dir.join("thumbnail.png")).unwrap(), [7u8; 3]);
        // no file left beside it by the writes
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn the_autosave_waits_longer_after_a_slow_save() {
        use std::time::Duration;
        let every = Duration::from_secs(3);
        // a quick save: its usual time
        assert_eq!(autosave_pause(every, Duration::from_millis(200)), every);
        assert_eq!(autosave_pause(every, Duration::ZERO), every);
        // one in the painting's way for long: four times as long, at most a few seconds
        assert_eq!(autosave_pause(every, Duration::from_millis(1100)), Duration::from_millis(4400));
        assert_eq!(autosave_pause(every, Duration::from_secs(20)), AUTOSAVE_PAUSE_MOST);
        assert_eq!(autosave_pause(every, Duration::MAX), AUTOSAVE_PAUSE_MOST);
        // one that failed: four times as long as it took, at most half a minute
        assert_eq!(autosave_wait(every, Duration::from_millis(200)), every);
        assert_eq!(autosave_wait(every, Duration::from_millis(1500)), Duration::from_secs(6));
        assert_eq!(autosave_wait(every, Duration::from_secs(20)), AUTOSAVE_LONGEST);
        assert_eq!(autosave_wait(every, Duration::MAX), AUTOSAVE_LONGEST);
    }

    #[test]
    fn a_layer_file_cut_short_keeps_the_rows_before_the_cut() {
        let (w, h) = (64u32, 64u32);
        // each row its own grey, so a row in the wrong place shows
        let rgba: Vec<u8> = (0..w * h)
            .flat_map(|i| {
                let g = (i / w * 4) as u8;
                [g, 255 - g, g, 255]
            })
            .collect();
        let path = std::env::temp_dir().join(format!("procraft-cut-layer-{}.png", std::process::id()));
        write_png(&path, w, h, &rgba, &[]).unwrap();
        let whole = fs::read(&path).unwrap();
        let _ = fs::remove_file(&path);
        assert_eq!(layer_png(&whole, w, h).unwrap(), rgba);
        // cut short part way: the first rows as they were, the rest clear
        let cut = layer_png(&whole[..whole.len() * 2 / 3], w, h).unwrap();
        let line = w as usize * 4;
        let kept = cut.chunks(line).zip(rgba.chunks(line)).take_while(|(a, b)| a == b).count();
        assert!(kept > 0 && kept < h as usize, "{kept} rows kept");
        assert!(cut[kept * line..].iter().all(|&v| v == 0));
        // cut before any row: none can be read
        assert!(layer_png(&whole[..40], w, h).is_err());
    }

    #[test]
    fn a_layer_file_of_another_size_opens_from_its_top_left() {
        let (w, h) = (6u32, 4u32);
        let rgba: Vec<u8> = (0..w * h).flat_map(|i| [(i % w) as u8 * 40, (i / w) as u8 * 60, 7, 255]).collect();
        let path = std::env::temp_dir().join(format!("procraft-sized-layer-{}.png", std::process::id()));
        write_png(&path, w, h, &rgba, &[]).unwrap();
        let bytes = fs::read(&path).unwrap();
        let _ = fs::remove_file(&path);
        let at = |px: &[u8], cw: u32, x: u32, y: u32| px[((y * cw + x) * 4) as usize..][..4].to_vec();
        // smaller: the top left part
        let cut = layer_png(&bytes, 4, 3).unwrap();
        assert_eq!(cut.len(), 4 * 3 * 4);
        for (x, y) in [(0, 0), (3, 0), (0, 2), (3, 2)] {
            assert_eq!(at(&cut, 4, x, y), at(&rgba, w, x, y));
        }
        // bigger: all of it at the top left, clear around it
        let grown = layer_png(&bytes, 8, 5).unwrap();
        assert_eq!(at(&grown, 8, 5, 3), at(&rgba, w, 5, 3));
        assert_eq!(at(&grown, 8, 6, 0), vec![0; 4]);
        assert_eq!(at(&grown, 8, 0, 4), vec![0; 4]);
        // anything else read by size still must be that size
        assert!(read_png_bytes_sized(&bytes, 4, 3).is_err());
    }

    fn read_png_bytes_sized(bytes: &[u8], width: u32, height: u32) -> Result<Vec<u8>, MobileError> {
        decode_png(std::io::Cursor::new(bytes.to_vec()), width, height)
    }

    #[test]
    fn a_signature_is_kept_as_the_android_app_keeps_it() {
        let dir = std::env::temp_dir().join(format!("procraft-signature-{}", std::process::id()));
        let path = dir.to_string_lossy().into_owned();
        assert!(read_signature(path.clone()).is_empty());
        let strokes = vec![vec![0.1, 0.2, 0.3, 0.4], vec![0.5, 0.5]];
        write_signature(path.clone(), strokes.clone()).unwrap();
        assert_eq!(read_signature(path.clone()), strokes);
        // as the Android app wrote it: an array of arrays of numbers
        fs::write(dir.join("about").join("signature.json"), "[[0.25,0.75,1.0,0.0]]").unwrap();
        assert_eq!(read_signature(path), vec![vec![0.25, 0.75, 1.0, 0.0]]);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn owned_atomic_write_refusal_keeps_old_bytes_and_retry_releases_temporary() {
        let _one = crate::storage::simulated::ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        crate::storage::simulated::fresh();
        let dir = std::env::temp_dir().join(format!("menrva-owned-write-{}", crate::gallery::fresh_name()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("artwork.json");
        fs::write(&path, b"old artwork").unwrap();
        let write =
            |at: &Path| crate::storage::write(at, b"replacement").map_err(|e| file_error(crate::message!("saving"), e));
        let disk = crate::storage::FullDisk::at(&dir, 3);
        assert!(write_atomically(&path, write).is_err());
        assert!(disk.refused() > 0);
        assert_eq!(fs::read(&path).unwrap(), b"old artwork");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        disk.make_room(100);
        write_atomically(&path, write).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"replacement");
        let blocked = dir.join("blocked");
        fs::create_dir(&blocked).unwrap();
        fs::write(blocked.join("keep"), b"not ours").unwrap();
        assert!(write_atomically(&blocked, write).is_err());
        assert_eq!(fs::read(blocked.join("keep")).unwrap(), b"not ours");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 2);
        drop(disk);
        crate::storage::simulated::fresh();
        fs::remove_file(blocked.join("keep")).unwrap();
        fs::remove_dir(&blocked).unwrap();
        write_atomically(&blocked, write).unwrap();
        assert_eq!(fs::read(&blocked).unwrap(), b"replacement");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 2);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn owned_atomic_write_never_publishes_or_removes_substituted_name() {
        let dir = std::env::temp_dir().join(format!("menrva-substituted-write-{}", crate::gallery::fresh_name()));
        fs::create_dir(&dir).unwrap();
        let final_path = dir.join("artwork.json");
        let preserved = dir.join("displaced");
        fs::write(&final_path, b"old").unwrap();
        let seen = std::cell::RefCell::new(None);
        let result = write_atomically(&final_path, |temp| {
            fs::rename(temp, &preserved).unwrap();
            fs::write(temp, b"foreign").unwrap();
            seen.replace(Some(temp.to_path_buf()));
            Ok(())
        });
        assert!(result.is_err());
        assert_eq!(fs::read(&final_path).unwrap(), b"old");
        assert_eq!(fs::read(seen.into_inner().unwrap()).unwrap(), b"foreign");
        assert!(preserved.is_file());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn untouched_signature_edit_keeps_unreadable_bytes_and_explicit_clear_is_atomic() {
        let _one = crate::storage::simulated::ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        crate::storage::simulated::fresh();
        let dir = std::env::temp_dir().join(format!("menrva-signature-edit-{}", crate::gallery::fresh_name()));
        let path = dir.to_string_lossy().into_owned();
        write_signature_edit(path.clone(), None).unwrap();
        assert!(!dir.exists());
        assert!(write_signature_edit(path.clone(), Some(Vec::new())).is_err());
        assert!(!dir.exists());
        fs::create_dir(&dir).unwrap();
        write_signature_edit(path.clone(), None).unwrap();
        assert!(!dir.join("about").exists());
        let about = dir.join("about");
        fs::create_dir(&about).unwrap();
        let signature = about.join("signature.json");
        let unreadable = b"not a signature\x00\xff (keep exact bytes)";
        fs::write(&signature, unreadable).unwrap();
        assert!(read_signature(path.clone()).is_empty());
        write_signature_edit(path.clone(), None).unwrap();
        write_photo(path.clone(), b"new author photo".to_vec()).unwrap();
        assert_eq!(fs::read(&signature).unwrap(), unreadable);
        let disk = crate::storage::FullDisk::at(&dir, 1);
        assert!(write_signature_edit(path.clone(), Some(Vec::new())).is_err());
        assert_eq!(fs::read(&signature).unwrap(), unreadable);
        assert_eq!(fs::read_dir(&about).unwrap().count(), 2);
        drop(disk);
        write_signature_edit(path.clone(), Some(Vec::new())).unwrap();
        assert_eq!(fs::read(&signature).unwrap(), b"[]");
        let signed = vec![vec![0.2, 0.3, 0.5, 0.7]];
        write_signature_edit(path.clone(), Some(signed.clone())).unwrap();
        assert_eq!(read_signature(path.clone()), signed);
        let literal = b" [ [0.2, 0.3, 0.5, 0.7] ]\n";
        fs::write(&signature, literal).unwrap();
        write_signature_edit(path, None).unwrap();
        assert_eq!(fs::read(&signature).unwrap(), literal);
        assert_eq!(fs::read_dir(&about).unwrap().count(), 2);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_photo_and_signature_are_replaced_whole_with_nothing_left_beside() {
        let dir = std::env::temp_dir().join(format!("procraft-about-{}", std::process::id()));
        let path = dir.to_string_lossy().into_owned();
        write_photo(path.clone(), b"first photo".to_vec()).unwrap();
        write_signature(path.clone(), vec![vec![0.1, 0.2]]).unwrap();
        write_photo(path.clone(), b"second".to_vec()).unwrap();
        write_signature(path.clone(), vec![vec![0.3, 0.4, 0.5, 0.6]]).unwrap();
        let about = dir.join("about");
        assert_eq!(fs::read(about.join("photo.jpg")).unwrap(), b"second");
        assert_eq!(read_signature(path), vec![vec![0.3, 0.4, 0.5, 0.6]]);
        let mut left: Vec<String> =
            fs::read_dir(&about).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        left.sort();
        assert_eq!(left, ["photo.jpg", "signature.json"]);
        let _ = fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod committed_notice_tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::sync::PoisonError;

    // Exact post-publication boundary, before the same lazy fields method passed to v2 listeners.
    // Only tests owning this synchronous save thread can install a hook.
    type HookFn = Box<dyn FnMut(&Path, &DocumentSaveReceipt)>;
    thread_local! {
        static AT_NOTIFICATION: RefCell<Option<HookFn>> = const { RefCell::new(None) };
    }
    pub(super) fn before_notification(dir: &Path, notice: &DocumentSaveReceipt) {
        AT_NOTIFICATION.with_borrow_mut(|hook| {
            if let Some(hook) = hook.as_mut() {
                hook(dir, notice);
            }
        });
    }
    struct Hook;
    impl Drop for Hook {
        fn drop(&mut self) {
            AT_NOTIFICATION.with_borrow_mut(|hook| *hook = None);
        }
    }
    fn at_notification(f: impl FnMut(&Path, &DocumentSaveReceipt) + 'static) -> Hook {
        AT_NOTIFICATION.with_borrow_mut(|hook| {
            assert!(hook.is_none());
            *hook = Some(Box::new(f));
        });
        Hook
    }
    fn header(dir: &Path) -> serde_json::Value {
        serde_json::from_slice(&fs::read(dir.join("artwork.json")).unwrap()).unwrap()
    }

    #[test]
    fn document_save_notification_retains_actual_published_generation_after_same_path_rename() {
        let _one = crate::storage::simulated::ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        crate::storage::simulated::fresh();
        let root = std::env::temp_dir().join(format!("menrva-committed-notice-{}", crate::gallery::fresh_name()));
        let store = crate::gallery::ArtworkStore::open(root.to_string_lossy().into_owned());
        let dir = PathBuf::from(store.new_folder(None));
        let path = dir.to_string_lossy().into_owned();
        let s = CanvasSession::new(8, 8);
        let captured = Rc::new(RefCell::new(Vec::new()));
        let events = Rc::clone(&captured);
        let rename = Arc::clone(&store);
        let h = at_notification(move |dir, notice| {
            let actual = header(dir);
            assert_eq!(actual["name"], notice.name);
            assert_eq!(actual["changes"], notice.changes);
            assert_eq!(
                actual.get("generated_untitled_name").and_then(serde_json::Value::as_str),
                notice.generated_untitled_name.as_deref()
            );
            if events.borrow().is_empty() {
                // Actual post-publication Gallery rename before dispatch: the path now contains
                // a later authored title, not the title of the save about to be reported.
                rename.rename(dir.to_string_lossy().into_owned(), "later: {0} / 模型".into());
                assert_eq!(header(dir)["name"], "later: {0} / 模型");
                assert_ne!(crate::folders::artwork_name(dir), notice.name);
            }
            events.borrow_mut().push((
                notice.fields(),
                notice.generated_untitled_name.clone(),
                notice.changes,
                notice.scope,
            ));
        });

        s.save(path.clone()).expect("first actual publication");
        assert_eq!(captured.borrow().len(), 1);
        let first_count = {
            let events = captured.borrow();
            let first = &events[0];
            assert_eq!(first.0["document"], crate::folders::folder_name(&dir));
            assert_eq!(first.0["name"], crate::DEFAULT_NAME);
            assert_eq!(first.0.as_object().unwrap().len(), 2, "stable v2 wire contract");
            assert_eq!(first.1.as_deref(), Some(crate::DEFAULT_NAME));
            assert_eq!(first.3, SaveScope::Complete);
            first.2
        };
        assert!(s.set_name("later: {0} / 模型".into()));
        s.save(path.clone()).expect("second actual publication");
        {
            let events = captured.borrow();
            assert_eq!(events.len(), 2);
            assert_eq!(events[1].0["name"], "later: {0} / 模型");
            assert!(events[1].1.is_none());
            assert!(events[1].2 > first_count);
            assert_eq!(events[1].3, SaveScope::Complete);
        }
        assert_eq!(s.edits_saved(), Some(s.edits()));

        let disk = crate::storage::FullDisk::at(&root, 0);
        assert!(s.set_name("unpublished".into()));
        assert!(s.save(path.clone()).is_err());
        assert!(disk.refused() > 0);
        assert_eq!(captured.borrow().len(), 2, "failed publication cannot emit success");
        assert_eq!(header(&dir)["name"], "later: {0} / 模型");
        assert_ne!(s.edits_saved(), Some(s.edits()));
        drop(disk);
        crate::storage::simulated::fresh();
        drop(h);
        s.release_canvas();
        drop(s);
        drop(store);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn before_tool_document_save_notification_owns_partial_receipt_not_full_acknowledgement() {
        let s = crate::tests::session(128, 128).expect("headless actual GPU for partial notice");
        let root = std::env::temp_dir().join(format!("menrva-partial-notice-{}", crate::gallery::fresh_name()));
        let store = crate::gallery::ArtworkStore::open(root.to_string_lossy().into_owned());
        let dir = PathBuf::from(store.new_folder(None));
        let path = dir.to_string_lossy().into_owned();
        let gpu = s.shared.lock().gpu.clone().expect("native GPU");
        let view = crate::tests::window_view(&s, 128);
        let frame = || {
            s.draw(
                &view,
                menrva_gpu::wgpu::TextureFormat::Rgba8Unorm,
                (128, 128),
                menrva_engine::profile::Profile::Srgb,
                std::time::Instant::now(),
            );
            gpu.flush();
        };
        s.stroke_begin(crate::PointerKind::Stylus, vec![crate::tests::sample(32., 40., 0.)]);
        s.stroke_add(vec![crate::tests::sample(80., 40., 8.)]);
        s.stroke_end(vec![]);
        for _ in 0..5 {
            frame();
        }
        let layer = s.shared.lock().doc.current();
        let original = |s: &CanvasSession| {
            let mut st = s.shared.lock();
            let st = &mut *st;
            let (c, g) = (st.canvas.as_mut().unwrap(), st.gpu.as_ref().unwrap());
            c.render_finished(g, &mut st.doc);
            c.start_reading_layer(g, layer).unwrap().pixels().unwrap()
        };
        let pixels = original(&s);
        assert!(pixels.iter().any(|&v| v != 0));
        s.save(path.clone()).unwrap();
        let last_full = s.edits_saved();
        let layer_file = crate::project::layer_path(&dir, layer);
        let before = fs::read(&layer_file).unwrap();
        assert!(s.transform_begin().is_some());
        for _ in 0..10 {
            s.transform_arrow(1., 0.);
        }
        for _ in 0..3 {
            frame();
        }
        assert_ne!(original(&s), pixels);
        assert!(!s.shared.lock().settled());
        assert!(s.set_name("before tool".into()));

        let captured = Rc::new(RefCell::new(None));
        let event = Rc::clone(&captured);
        let rename = Arc::clone(&store);
        let h = at_notification(move |dir, notice| {
            assert_eq!(header(dir)["name"], "before tool");
            assert_eq!(notice.scope, SaveScope::BeforeTool);
            rename.rename(dir.to_string_lossy().into_owned(), "later title".into());
            assert_eq!(header(dir)["name"], "later title");
            *event.borrow_mut() = Some(notice.fields());
        });
        {
            let mut saved = s.shared.saving.lock().unwrap_or_else(PoisonError::into_inner);
            assert!(s.save_before_tool(&mut saved, &path).expect("actual partial publication"));
        }
        drop(h);
        assert_eq!(captured.borrow().as_ref().unwrap()["name"], "before tool");
        assert_eq!(fs::read(&layer_file).unwrap(), before);
        assert!(!s.shared.lock().settled());
        assert_eq!(s.edits_saved(), last_full, "true partial publication never acknowledges unfinished pixels");
        drop(s.transform_end(false));
        s.release_canvas();
        drop(s);
        drop(store);
        fs::remove_dir_all(root).unwrap();
    }
}

#[cfg(test)]
mod first_save_retry_tests {
    use super::*;
    use crate::gallery::{ArtworkStore, GalleryEntry};
    use std::sync::PoisonError;
    use std::time::{Duration, Instant};

    struct Artwork {
        root: PathBuf,
        dir: PathBuf,
        store: Arc<ArtworkStore>,
        session: Arc<CanvasSession>,
    }
    impl Artwork {
        fn new() -> Self {
            let root = std::env::temp_dir().join(format!("menrva-first-save-{}", crate::gallery::fresh_name()));
            let store = ArtworkStore::open(root.to_string_lossy().into_owned());
            let dir = PathBuf::from(store.new_folder(None));
            let session = CanvasSession::from_image(
                crate::layers::ThumbnailImage { width: 8, height: 8, rgba: [80u8, 40, 160, 255].repeat(64) },
                "Unchanged initial picture".into(),
            );
            Self { root, dir, store, session }
        }
        fn path(&self) -> String {
            self.dir.to_string_lossy().into_owned()
        }
        fn start(&self) {
            Arc::clone(&self.session).start_autosave(self.path());
        }
        fn document(&self) -> PathBuf {
            self.dir.join("artwork.json")
        }
        fn shown(&self) -> Vec<String> {
            ArtworkStore::for_reading(self.store.root())
                .list(None)
                .into_iter()
                .filter_map(|entry| match entry {
                    GalleryEntry::Artwork { artwork } => Some(artwork.dir),
                    GalleryEntry::Stack { .. } => None,
                })
                .collect()
        }
        fn wait_saved(&self) {
            wait("initial artwork publication", || {
                self.session.edits_saved() == Some(self.session.edits()) && self.document().is_file()
            });
        }
    }
    impl Drop for Artwork {
        fn drop(&mut self) {
            self.session.stop_autosave();
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    fn wait(what: &str, mut ready: impl FnMut() -> bool) {
        let until = Instant::now() + Duration::from_secs(20);
        while Instant::now() < until {
            if ready() {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(ready(), "timed out waiting for {what}");
    }

    #[test]
    fn first_save_full_disk_recovers_unchanged_without_drawing_or_another_start() {
        let _one = crate::storage::simulated::ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        crate::storage::simulated::fresh();
        let f = Artwork::new();
        let disk = crate::storage::FullDisk::at(&f.root, 0);
        let edits = f.session.edits();
        let frames = f.session.activity().frames;
        let nudge = f.session.shared.nudge.seen();
        assert!(f.shown().is_empty());
        f.start();
        // Actual writer refusal and the native failure latch, not a synthetic receipt.
        let mut reason = None;
        wait("first real storage refusal", || {
            reason = reason.take().or_else(|| f.session.take_save_failure());
            reason.is_some()
        });
        assert!(crate::storage::says_full(&reason.unwrap()));
        assert!(disk.refused() > 0);
        assert_eq!(f.session.edits_saved(), None);
        assert_eq!(f.session.edits(), edits);
        assert!(!f.document().exists());
        assert!(f.shown().is_empty(), "failed publication is never a Gallery item");
        let refused = disk.refused();
        // Wait for a timed retry, without issuing an edit, frame, user command or nudge.
        wait("second real refused write, by the timed retry", || disk.refused() > refused);
        {
            let saved = f.session.shared.saving.lock().unwrap_or_else(PoisonError::into_inner);
            assert!(saved.kept_at(&f.dir).is_none());
            assert!(saved.apart.is_none(), "an attempted first save cannot seed a pre-tool receipt");
            assert_eq!(f.session.take_save_failure(), None, "one warning per failure episode");
        }
        disk.make_room(2 * 1024 * 1024);
        f.wait_saved();
        assert_eq!(f.session.edits(), edits);
        assert_eq!(f.session.activity().frames, frames);
        assert_eq!(f.session.shared.nudge.seen(), nudge, "recovery was not an edit/frame wake");
        assert_eq!(f.shown(), vec![f.path()]);
        assert_eq!(changes_in(&f.dir), Some(0));
        let layer = f.session.shared.lock().doc.current();
        let file = fs::read(layer_path(&f.dir, layer)).unwrap();
        assert_eq!(layer_png(&file, 8, 8).unwrap(), [80u8, 40, 160, 255].repeat(64));
        assert!(!f.session.shared.save_failure.lock().unwrap_or_else(PoisonError::into_inner).1);
        assert!(!crate::storage::full(), "a durable retry ends the storage-full episode");

        // A kept first save goes idle: no further rewrites, no second Gallery item.
        std::thread::sleep(Duration::from_millis(100));
        let looks = f.session.activity().autosave_looks;
        let bytes = disk.taken();
        std::thread::sleep(AUTOSAVE_FAILED_RETRY * 2);
        assert_eq!(f.session.activity().autosave_looks, looks);
        assert_eq!(disk.taken(), bytes);
        assert_eq!(f.shown(), vec![f.path()]);
        f.session.stop_autosave();
        drop(disk);
        crate::storage::simulated::fresh();
    }

    #[test]
    fn existing_open_and_already_kept_artwork_do_not_republish_an_initial_document() {
        let _one = crate::storage::simulated::ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        crate::storage::simulated::fresh();
        let f = Artwork::new();
        f.session.save(f.path()).unwrap();
        let prior = fs::read(f.document()).unwrap();
        let opened = CanvasSession::open(f.path()).unwrap();
        assert_eq!(opened.edits_saved(), None, "open is a baseline, not a new save notification");
        let disk = crate::storage::FullDisk::at(&f.root, 0);
        let bytes = disk.taken();
        Arc::clone(&opened).start_autosave(f.path());
        std::thread::sleep(AUTOSAVE_FAILED_RETRY);
        assert_eq!(opened.take_save_failure(), None);
        opened.stop_autosave();
        drop(opened);
        f.start();
        std::thread::sleep(AUTOSAVE_FAILED_RETRY);
        assert_eq!(f.session.take_save_failure(), None);
        assert_eq!(disk.refused(), 0, "neither opening nor already committed startup writes");
        assert_eq!(disk.taken(), bytes);
        assert_eq!(fs::read(f.document()).unwrap(), prior);
        f.session.stop_autosave();
        drop(disk);
        crate::storage::simulated::fresh();
    }

    #[test]
    fn a_whole_save_to_another_destination_cannot_acknowledge_the_new_one() {
        let _one = crate::storage::simulated::ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        crate::storage::simulated::fresh();
        let f = Artwork::new();
        let old = f.root.join("old");
        f.session.save(old.to_string_lossy().into_owned()).unwrap();
        let old_bytes = fs::read(old.join("artwork.json")).unwrap();
        let edits = f.session.edits();
        let disk = crate::storage::FullDisk::at(&f.dir, 0);
        f.start();
        let mut failure = None;
        wait("new destination refused despite another path's committed revision", || {
            failure = failure.take().or_else(|| f.session.take_save_failure());
            failure.is_some()
        });
        assert!(disk.refused() > 0);
        assert!(!f.document().exists());
        assert_eq!(f.session.edits_saved(), Some(edits), "old path's receipt was not erased");
        disk.make_room(2 * 1024 * 1024);
        f.wait_saved();
        assert_eq!(f.session.edits(), edits);
        assert_eq!(fs::read(old.join("artwork.json")).unwrap(), old_bytes);
        {
            let saved = f.session.shared.saving.lock().unwrap_or_else(PoisonError::into_inner);
            assert_eq!(saved.kept_at(&f.dir), Some(edits));
            assert!(saved.kept_at(&old).is_none());
        }
        f.session.stop_autosave();
        drop(disk);
        crate::storage::simulated::fresh();
    }

    #[test]
    fn explicit_background_first_save_is_the_receipt_the_idle_keeper_accepts() {
        let _one = crate::storage::simulated::ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        crate::storage::simulated::fresh();
        let f = Artwork::new();
        f.session.set_shown(false);
        f.start();
        f.session.save(f.path()).expect("actual explicit/background first publication");
        let original = fs::read(f.document()).unwrap();
        let disk = crate::storage::FullDisk::at(&f.root, 0);
        f.session.set_shown(true);
        std::thread::sleep(AUTOSAVE_FAILED_RETRY * 2);
        assert_eq!(disk.refused(), 0, "the resumed worker did not attempt a second publication");
        assert_eq!(f.session.take_save_failure(), None);
        assert_eq!(fs::read(f.document()).unwrap(), original);
        assert_eq!(f.shown(), vec![f.path()]);
        f.session.stop_autosave();
        drop(disk);
        crate::storage::simulated::fresh();
    }

    #[test]
    fn refusing_to_leave_unsaved_first_art_and_then_stopping_ends_its_pending_retry() {
        let _one = crate::storage::simulated::ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        crate::storage::simulated::fresh();
        let f = Artwork::new();
        let disk = crate::storage::FullDisk::at(&f.root, 0);
        f.start();
        wait("original first save refusal", || disk.refused() > 0);
        let left = Arc::clone(&f.session).save_to_leave(f.path());
        let Leaving::Stays { title, message } = left else {
            panic!("an unsaved first artwork must stay on failed close");
        };
        let (expected_title, expected_message) =
            crate::storage::leave_unsaved_said("No space left on device (os error 28)", false);
        assert_eq!((title, message), (expected_title, expected_message));
        assert_eq!(f.session.edits_saved(), None);
        assert!(f.shown().is_empty());
        // Explicit leave-without-saving calls stop. Making room later must not resurrect
        // this abandoned Gallery item or allow a stale worker to publish it.
        f.session.stop_autosave();
        let looks = f.session.activity().autosave_looks;
        disk.make_room(2 * 1024 * 1024);
        std::thread::sleep(AUTOSAVE_FAILED_RETRY * 2);
        assert_eq!(f.session.activity().autosave_looks, looks);
        assert!(!f.document().exists());
        assert!(f.shown().is_empty());
        drop(disk);
        crate::storage::simulated::fresh();
    }

    #[test]
    fn a_first_pretool_publication_is_not_a_complete_startup_receipt() {
        let s = crate::tests::session(128, 128).expect("native GPU for the actual held tool");
        let root = std::env::temp_dir().join(format!("menrva-first-partial-{}", crate::gallery::fresh_name()));
        let store = ArtworkStore::open(root.to_string_lossy().into_owned());
        let dir = PathBuf::from(store.new_folder(None));
        let path = dir.to_string_lossy().into_owned();
        struct Cleanup(Arc<CanvasSession>, PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                self.0.stop_autosave();
                self.0.release_canvas();
                let _ = fs::remove_dir_all(&self.1);
            }
        }
        let _cleanup = Cleanup(Arc::clone(&s), root);
        let gpu = s.shared.lock().gpu.clone().expect("native GPU");
        let view = crate::tests::window_view(&s, 128);
        let frame = || {
            s.draw(
                &view,
                menrva_gpu::wgpu::TextureFormat::Rgba8Unorm,
                (128, 128),
                menrva_engine::profile::Profile::Srgb,
                Instant::now(),
            );
            gpu.flush();
        };
        s.stroke_begin(crate::PointerKind::Stylus, vec![crate::tests::sample(32., 40., 0.)]);
        s.stroke_add(vec![crate::tests::sample(80., 40., 8.)]);
        s.stroke_end(vec![]);
        for _ in 0..5 {
            frame();
        }
        assert!(s.transform_begin().is_some());
        for _ in 0..10 {
            s.transform_arrow(1., 0.);
        }
        for _ in 0..3 {
            frame();
        }
        let other = store.new_folder(None);
        {
            let mut saved = s.shared.saving.lock().unwrap_or_else(PoisonError::into_inner);
            assert!(s.save_before_tool(&mut saved, &path).expect("first partial save"));
            assert!(!s.save_before_tool(&mut saved, &path).unwrap(), "same target is already current");
            assert!(s.save_before_tool(&mut saved, &other).unwrap(), "a different target still needs the snapshot");
            assert!(Path::new(&other).join("artwork.json").is_file());
            assert!(saved.kept_at(Path::new(&other)).is_none());
            assert!(!s.save_before_tool(&mut saved, &other).unwrap());
            assert!(s.save_before_tool(&mut saved, &path).unwrap(), "the last receipt now belongs to the other path");
            assert!(saved.kept_at(&dir).is_none());
        }
        assert!(dir.join("artwork.json").is_file());
        assert_eq!(s.edits_saved(), None);
        Arc::clone(&s).start_autosave(path);
        std::thread::sleep(Duration::from_millis(150));
        assert!(!s.shared.lock().settled());
        assert_eq!(s.edits_saved(), None, "the partial document is not the tool's final edit receipt");
        drop(s.transform_end(false));
        frame();
        wait("whole publication after the tool ends", || s.edits_saved() == Some(s.edits()));
        s.stop_autosave();
        assert_eq!(s.shared.saving.lock().unwrap_or_else(PoisonError::into_inner).kept_at(&dir), Some(s.edits()));
        assert!(dir.join("thumbnail.png").is_file());
        assert_eq!(gpu.errors(), 0);
    }
}

#[cfg(test)]
mod leave_save_tests {
    use super::*;
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;
    use std::sync::PoisonError;
    use std::time::{Duration, Instant};

    // Test-only, per synchronous save thread. The real snapshot and its
    // revision have already been captured and the state lock released, but
    // the actual disk writer has not run. Do not substitute or forge receipts.
    type SnapshotHook = Box<dyn FnMut(&CanvasSession, &Path, u64)>;
    thread_local! {
        static SNAPSHOT_HOOK: RefCell<Option<SnapshotHook>> = const { RefCell::new(None) };
    }
    pub(super) fn after_snapshot(session: &CanvasSession, dir: &Path, edits: u64) {
        SNAPSHOT_HOOK.with_borrow_mut(|hook| {
            if let Some(hook) = hook.as_mut() {
                hook(session, dir, edits);
            }
        });
    }
    struct Hook;
    impl Drop for Hook {
        fn drop(&mut self) {
            SNAPSHOT_HOOK.with_borrow_mut(|hook| *hook = None);
        }
    }
    fn change_during(saves: usize) -> (Hook, Rc<Cell<usize>>) {
        let calls = Rc::new(Cell::new(0usize));
        let count = Rc::clone(&calls);
        SNAPSHOT_HOOK.with_borrow_mut(|hook| {
            assert!(hook.is_none());
            *hook = Some(Box::new(move |session, _, captured| {
                let n = count.get() + 1;
                count.set(n);
                if n <= saves {
                    // A normal public artwork edit, not a synthetic atomic
                    // revision change. The disk snapshot still has the old name.
                    assert!(session.set_name(format!("during-save-{n}")));
                    assert_ne!(session.edits(), captured);
                }
            }));
        });
        (Hook, calls)
    }

    struct Fixture {
        root: PathBuf,
        dir: PathBuf,
        session: Arc<CanvasSession>,
    }
    impl Fixture {
        fn new() -> Self {
            let root = std::env::temp_dir().join(format!("menrva-leave-revision-{}", crate::gallery::fresh_name()));
            fs::create_dir(&root).unwrap();
            let dir = root.join("artwork");
            // An actual unshown image artwork, with layer bytes and a real
            // disk document. No headless-GPU availability or timing skip.
            let session = CanvasSession::from_image(
                crate::layers::ThumbnailImage { width: 8, height: 8, rgba: [80u8, 40, 160, 255].repeat(64) },
                "before".into(),
            );
            // Keep resumed autosave from racing the intermediate assertions.
            // Explicit saves still run while the app is not shown.
            session.set_shown(false);
            session.save(dir.to_string_lossy().into_owned()).unwrap();
            Self { root, dir, session }
        }
        fn text(&self) -> String {
            self.dir.to_string_lossy().into_owned()
        }
        fn disk_name(&self) -> String {
            let bytes = fs::read(self.dir.join("artwork.json")).unwrap();
            let file: ArtworkFile = serde_json::from_slice(&bytes).unwrap();
            file.name
        }
        fn layer(&self) -> Vec<u8> {
            let id = self.session.shared.lock().doc.current();
            fs::read(layer_path(&self.dir, id)).unwrap()
        }
        fn autosave_generation(&self) -> u64 {
            self.session.shared.saving.lock().unwrap_or_else(PoisonError::into_inner).autosave
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            self.session.stop_autosave();
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    #[test]
    fn save_to_leave_stable_revision_succeeds_once_and_changed_revision_retries() {
        let f = Fixture::new();
        let layer = f.layer();
        let (hook, calls) = change_during(0);
        assert_eq!(Arc::clone(&f.session).save_to_leave(f.text()), Leaving::Left);
        drop(hook);
        assert_eq!(calls.get(), 1);
        assert_eq!(f.session.edits_saved(), Some(f.session.edits()));
        assert_eq!(f.disk_name(), "before");

        assert!(f.session.set_name("retry-start".into()));
        let (hook, calls) = change_during(1);
        assert_eq!(Arc::clone(&f.session).save_to_leave(f.text()), Leaving::Left);
        drop(hook);
        assert_eq!(calls.get(), 2, "one stale write then one matching write");
        assert_eq!(f.session.edits_saved(), Some(f.session.edits()));
        assert_eq!(f.disk_name(), "during-save-1");
        assert_eq!(f.layer(), layer, "name-only edits preserve actual layer bytes");
    }

    #[test]
    fn save_to_leave_exhausted_stale_snapshots_stay_open_and_resume_autosave() {
        let f = Fixture::new();
        let layer = f.layer();
        assert!(f.session.set_name("leaving-start".into()));
        let generation = f.autosave_generation();
        let (hook, calls) = change_during(LEAVE_SAVES);
        let outcome = Arc::clone(&f.session).save_to_leave(f.text());
        drop(hook);
        assert_eq!(calls.get(), LEAVE_SAVES, "bounded attempts, not a busy loop");
        let Leaving::Stays { title, message } = outcome else {
            panic!("a stale third snapshot must never authorize leaving");
        };
        assert_eq!(title, crate::tr("The artwork changed while saving."));
        assert_eq!(message, crate::tr("Leaving without saving loses the changes made since it was last saved."));
        assert_ne!(f.session.edits_saved(), Some(f.session.edits()));
        assert_eq!(f.disk_name(), format!("during-save-{}", LEAVE_SAVES - 1));
        assert_eq!(f.session.name(), format!("during-save-{LEAVE_SAVES}"));
        assert_eq!(f.layer(), layer);
        // Stop-on-leave then restart-on-refusal. The latest name is still
        // unsaved because the fixture is hidden, not because the worker was lost.
        assert_eq!(f.autosave_generation(), generation.wrapping_add(2));

        // Resume normal saving of the newest real revision. No new edit or
        // artificial save receipt is required; the retry was kept scheduled.
        f.session.set_shown(true);
        f.session.shared.nudge.nudge();
        let until = Instant::now() + Duration::from_secs(10);
        while f.session.edits_saved() != Some(f.session.edits()) && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(5));
        }
        f.session.stop_autosave();
        assert_eq!(f.session.edits_saved(), Some(f.session.edits()), "resumed autosave persisted newest revision");
        assert_eq!(f.disk_name(), format!("during-save-{LEAVE_SAVES}"));
        assert_eq!(f.layer(), layer);
        assert_eq!(Arc::clone(&f.session).save_to_leave(f.text()), Leaving::Left);
    }

    #[test]
    fn save_to_leave_real_storage_refusal_keeps_old_document_and_unsaved_revision() {
        let _one = crate::storage::simulated::ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        crate::storage::simulated::fresh();
        let f = Fixture::new();
        let before = fs::read(f.dir.join("artwork.json")).unwrap();
        let layer = f.layer();
        let disk = crate::storage::FullDisk::at(&f.root, 0);
        assert!(f.session.set_name("still in memory".into()));
        let result = Arc::clone(&f.session).save_to_leave(f.text());
        f.session.stop_autosave();
        let Leaving::Stays { title, message } = result else {
            panic!("disk full must keep the artwork open");
        };
        assert_eq!(title, crate::tr("Not enough storage"));
        assert_eq!(
            message,
            format!(
                "{} {}",
                crate::tr("Free some space to keep saving."),
                crate::tr("Leaving without saving loses the changes made since it was last saved.")
            )
        );
        assert!(disk.refused() > 0);
        assert_eq!(f.session.name(), "still in memory");
        assert_ne!(f.session.edits_saved(), Some(f.session.edits()));
        assert_eq!(fs::read(f.dir.join("artwork.json")).unwrap(), before);
        assert_eq!(f.layer(), layer);
        drop(disk);
        crate::storage::simulated::fresh();
        assert_eq!(Arc::clone(&f.session).save_to_leave(f.text()), Leaving::Left);
        assert_eq!(f.disk_name(), "still in memory");
    }
}

#[cfg(test)]
mod slow_save_tests {
    use std::time::Duration;

    use super::SaveTook;

    /// A save of two seconds or more says where its time went (reading ahead, the snapshot holding
    /// the canvas, writing, waiting for a quiet moment); a quicker one says nothing.
    #[test]
    fn a_slow_save_says_where_its_time_went() {
        let ms = Duration::from_millis;
        let quick = SaveTook { all: ms(1900), reading: ms(1000), held: ms(200), writing: ms(600) };
        assert_eq!(quick.line(3, 72), None);
        let slow = SaveTook { all: ms(5300), reading: ms(1200), held: ms(3900), writing: ms(150) };
        assert_eq!(
            slow.line(3, 72).as_deref(),
            Some(
                "a save took 5300 ms: 3 layers read ahead (72 MB) in 1200 ms, the canvas held 3900 ms for the \
                 snapshot, the files written in 150 ms, the rest waiting for a moment with nothing under way"
            )
        );
    }
}
