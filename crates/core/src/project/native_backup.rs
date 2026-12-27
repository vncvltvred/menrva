//! Separate versioned native saved-project archive. Compatible .procraft
//! and .procreate package bytes are not changed. The first native backup
//! scope is bounded ordinary 2D projects and exact current/active history.
//! Time-lapse and previous-version folders are deliberately NOT included;
//! unsupported external artwork/crop/Board/plugin owners are refused.
//! All source paths are actual saved owner paths. Manifest SHA256 verifies
//! bytes, not authorship. Import also runs real typed and GPU native restore
//! admission before a fresh Gallery project can become visible. The Gallery
//! cover is a derived exception: if a restored document has private layers,
//! replace its archived thumbnail with a filtered native render or omit it.
//! The original archive, editable content and manifest receipt remain exact.

use super::{ArtworkFile, CanvasSession, FORMAT, VERSION, history_file, pixels_hash};
use menrva_engine::{
    document::{Document, LayerId},
    zip::{StrictZipReader, ZipWriter},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeSet, HashMap},
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

pub(super) const MAX_ENTRY: u64 = 64 * 1024 * 1024;
pub(super) const MAX_HISTORY: u64 = 128 * 1024 * 1024;
pub(super) const MAX_FILES: usize = 2048;
const MAX_TOTAL: u64 = 256 * 1024 * 1024;
const MAX_MANIFEST: u64 = 1024 * 1024;
const MANIFEST: &str = "ProCraftNativeBackup.json";
const FORMAT_TAG: &str = "procraft-native-saved-backup";
const BACKUP_VERSION: u32 = 1;
const MAX_LAYERS: usize = 128;
static NEXT_PART: AtomicU64 = AtomicU64::new(0);

#[derive(Debug)]
pub enum NativeBackupError {
    Invalid(String),
    Unsupported(&'static str),
    Io(std::io::Error),
    Exists,
    Changed,
    Cancelled,
    Limit,
}
impl std::fmt::Display for NativeBackupError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Invalid(s) => write!(f, "{}: {s}", crate::tr("Invalid native backup")),
            Self::Unsupported(s) => f.write_str(crate::tr(s)),
            Self::Io(e) => write!(f, "{}: {e}", crate::tr("Native backup file error")),
            Self::Exists => {
                f.write_str(crate::tr("The native backup destination already exists. Nothing was overwritten."))
            }
            Self::Changed => {
                f.write_str(crate::tr("The saved project changed during backup. Save and close it, then try again."))
            }
            Self::Cancelled => f.write_str(crate::tr("Native backup cancelled.")),
            Self::Limit => {
                f.write_str(crate::tr("This project exceeds the initial native backup size or file-count limits."))
            }
        }
    }
}
impl std::error::Error for NativeBackupError {}
impl From<std::io::Error> for NativeBackupError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}
type Result<T> = std::result::Result<T, NativeBackupError>;
fn invalid(s: impl Into<String>) -> NativeBackupError {
    NativeBackupError::Invalid(s.into())
}
fn unsupported() -> NativeBackupError {
    NativeBackupError::Unsupported(
        "Native backup currently supports bounded ordinary 2D projects without a model, plugin, Board, off-canvas layer data or retained crop. Save a compatible copy separately if you need another format.",
    )
}
fn check_cancel(cancelled: &dyn Fn() -> bool) -> Result<()> {
    if cancelled() { Err(NativeBackupError::Cancelled) } else { Ok(()) }
}
fn digest(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    name: String,
    size: u64,
    sha256: [u8; 32],
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    format: String,
    version: u32,
    /// Explicit format contract: no incompatible package interpretation.
    time_lapse_included: bool,
    previous_versions_included: bool,
    files: Vec<Entry>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeBackupReceipt {
    pub identity: [u8; 32],
    pub files: usize,
    pub bytes: u64,
}
fn receipt(m: &Manifest, bytes: &[u8]) -> NativeBackupReceipt {
    NativeBackupReceipt { identity: digest(bytes), files: m.files.len(), bytes: m.files.iter().map(|e| e.size).sum() }
}
fn safe_component(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s != "."
        && s != ".."
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}
fn safe_name(name: &str) -> bool {
    // Only actual native file families. Exact named-file admission below
    // additionally rejects any unused, unowned, or unknown archive entry.
    let mut p = name.split('/');
    match (p.next(), p.next(), p.next()) {
        (Some(n), None, None) => {
            safe_component(n)
                && (n == "artwork.json"
                    || n == "thumbnail.png"
                    || n == "reference.png"
                    || (n.starts_with("reference-") && n.ends_with(".png")))
        }
        (Some("layers"), Some(n), None) => safe_component(n) && (n.ends_with(".png") || n.ends_with(".store")),
        (Some("history"), Some(n), None) => safe_component(n),
        (Some("about"), Some(n), None) => matches!(n, "photo.jpg" | "signature.json"),
        _ => false,
    }
}

/// A named file inside the actual saved tree. No symlink traversal or
/// arbitrary directory walks; each parent is an admitted regular directory.
fn named_file(root: &Path, name: &str) -> Result<Option<PathBuf>> {
    if !safe_name(name) {
        return Err(invalid("unsafe saved file name"));
    }
    let mut path = root.to_path_buf();
    let mut components = name.split('/').peekable();
    while let Some(part) = components.next() {
        path.push(part);
        let meta = match fs::symlink_metadata(&path) {
            Ok(m) => m,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.into()),
        };
        if if components.peek().is_some() { !meta.file_type().is_dir() } else { !meta.file_type().is_file() } {
            return Err(invalid("saved path is not a regular native file or directory"));
        }
    }
    Ok(Some(path))
}
fn required(root: &Path, name: &str) -> Result<PathBuf> {
    named_file(root, name)?.ok_or_else(|| invalid(format!("missing {name}")))
}
pub(super) fn read_exact_file(path: &Path, limit: u64) -> Result<Vec<u8>> {
    let meta = fs::symlink_metadata(path)?;
    if !meta.file_type().is_file() {
        return Err(invalid("not a regular file"));
    }
    if meta.len() > limit {
        return Err(NativeBackupError::Limit);
    }
    let mut file = fs::File::open(path)?;
    let mut data = Vec::with_capacity(usize::try_from(meta.len()).map_err(|_| NativeBackupError::Limit)?);
    std::io::Read::by_ref(&mut file).take(limit + 1).read_to_end(&mut data)?;
    if data.len() as u64 != meta.len() {
        return Err(NativeBackupError::Changed);
    }
    Ok(data)
}
pub(super) fn ordinary_document(doc: &Document) -> bool {
    let (w, h) = (doc.width(), doc.height());
    w > 0
        && h > 0
        && w <= 1024
        && h <= 1024
        && doc.layers().len() <= MAX_LAYERS
        && doc.board.is_empty()
        && doc.layers().iter().all(|l| !l.drawn_from_data() && l.plugin.is_none() && l.outside.is_none())
        && doc.clone().repaired() == *doc
}

/// Backup-only independent zlib boundary proof. The ordinary save verifier
/// intentionally checks exact decoded pixels and physical PNG EOF, not this
/// second full inflate. png 0.18 permits discarded IDAT bytes and missing
/// Adler after all rows; the backup's small (1024²) admission makes a second
/// bounded verification practical. No compressed copies or new dependency.
fn exact_layer_zlib(bytes: &[u8], w: u32, h: u32) -> Result<()> {
    exact_png_zlib(bytes, w, h, 4, 1024)
}

/// Shared compressed-stream boundary proof for the existing bounded
/// native backup and ordinary 8-bit RGB/RGBA ORA exchange. Each owner
/// validates its actual IHDR, complete physical chunks and CRC separately.
/// Native backup retains its original identical 1024² RGBA admission;
/// ORA alone can request up to 2048² and three or four channels.
/// Never use this for unknown/interlaced/other bit depth data.
pub(super) fn exact_png_zlib(bytes: &[u8], w: u32, h: u32, channels: usize, max_side: u32) -> Result<()> {
    use miniz_oxide::{
        DataFormat, MZFlush, MZStatus,
        inflate::stream::{InflateState, inflate},
    };
    if max_side == 0
        || max_side > 2048
        || !matches!(channels, 3 | 4)
        || w == 0
        || h == 0
        || w > max_side
        || h > max_side
        || !bytes.starts_with(b"\x89PNG\r\n\x1a\n")
    {
        return Err(invalid("saved layer zlib bounds or signature"));
    }
    let expected = (w as usize * channels + 1) * h as usize;
    // One extra byte discriminates excess decoded rows/output. The
    // temporary output is dropped before the caller's ordinary decode.
    let mut output = vec![0; expected + 1];
    let mut state = InflateState::new_boxed(DataFormat::Zlib);
    let (mut at, mut written, mut ended, mut seen) = (8usize, 0usize, false, false);
    let bad = || invalid("saved layer zlib stream length or checksum");
    for _ in 0..65_536 {
        let head = bytes.get(at..at.checked_add(8).ok_or_else(bad)?).ok_or_else(bad)?;
        let len = u32::from_be_bytes(head[..4].try_into().unwrap()) as usize;
        let start = at + 8;
        let end = start.checked_add(len).ok_or_else(bad)?;
        let next = end.checked_add(4).ok_or_else(bad)?;
        let mut input = bytes.get(start..end).ok_or_else(bad)?;
        if next > bytes.len() {
            return Err(bad());
        }
        at = next;
        if &head[4..8] == b"IDAT" {
            seen = true;
            while !input.is_empty() {
                if ended {
                    return Err(bad());
                }
                let result = inflate(&mut state, input, &mut output[written..], MZFlush::None);
                written = written.checked_add(result.bytes_written).ok_or_else(bad)?;
                if written > expected || result.bytes_consumed > input.len() {
                    return Err(bad());
                }
                input = &input[result.bytes_consumed..];
                match result.status {
                    Ok(MZStatus::StreamEnd) => {
                        ended = true;
                        if !input.is_empty() {
                            return Err(bad());
                        }
                    }
                    Ok(MZStatus::Ok) if result.bytes_consumed != 0 || result.bytes_written != 0 => {}
                    _ => return Err(bad()),
                }
            }
        } else if &head[4..8] == b"IEND" {
            if !seen || len != 0 || at != bytes.len() {
                return Err(bad());
            }
            // If the last IDAT was consumed with dictionary output pending,
            // finish must actually reach the complete Adler-checked end.
            while !ended {
                let result = inflate(&mut state, &[], &mut output[written..], MZFlush::Finish);
                written = written.checked_add(result.bytes_written).ok_or_else(bad)?;
                if written > expected || result.bytes_consumed != 0 {
                    return Err(bad());
                }
                match result.status {
                    Ok(MZStatus::StreamEnd) => ended = true,
                    Ok(MZStatus::Ok) if result.bytes_written != 0 => {}
                    _ => return Err(bad()),
                }
            }
            return if written == expected { Ok(()) } else { Err(bad()) };
        }
    }
    Err(bad())
}

/// Native trimmed ordinary PNG: the saved extent can be smaller than the
/// canvas only for exact trailing transparent zeros. Decode the *entire*
/// stored PNG; do not use the ordinary recovery decoder that can stop on
/// a damaged row and leave unknown pixels transparent.
pub(super) fn strict_layer_png(bytes: &[u8], w: u32, h: u32) -> Result<Vec<u8>> {
    if !bytes.ends_with(&[0, 0, 0, 0, b'I', b'E', b'N', b'D', 0xae, 0x42, 0x60, 0x82]) {
        return Err(invalid("incomplete saved layer PNG"));
    }
    let mut input = std::io::Cursor::new(bytes);
    let mut options = png::DecodeOptions::default();
    options.set_skip_ancillary_crc_failures(false);
    // The independent bounded inflate below checks Adler and exact zlib
    // consumption; retain the native decoder for RGBA/filter interpretation.
    let mut reader =
        png::Decoder::new_with_options(&mut input, options).read_info().map_err(|e| invalid(e.to_string()))?;
    let info = reader.info();
    let (pw, ph) = (info.width, info.height);
    if pw == 0
        || ph == 0
        || pw > w
        || ph > h
        || info.interlaced
        || info.animation_control.is_some()
        || reader.output_color_type() != (png::ColorType::Rgba, png::BitDepth::Eight)
    {
        return Err(invalid("unsupported saved layer PNG extent or format"));
    }
    exact_layer_zlib(bytes, pw, ph)?;
    let n = pw as usize * ph as usize * 4;
    if reader.output_buffer_size() != Some(n) {
        return Err(invalid("saved layer PNG size"));
    }
    let mut exact = vec![0; n];
    let frame = reader.next_frame(&mut exact).map_err(|e| invalid(e.to_string()))?;
    if frame.buffer_size() != n {
        return Err(invalid("short saved layer PNG"));
    }
    reader.finish().map_err(|e| invalid(e.to_string()))?;
    drop(reader);
    if input.position() != bytes.len() as u64 {
        return Err(invalid("trailing saved layer PNG bytes"));
    }
    let mut whole = vec![0; w as usize * h as usize * 4];
    let stride = w as usize * 4;
    let row = pw as usize * 4;
    for (to, from) in whole.chunks_exact_mut(stride).zip(exact.chunks_exact(row)) {
        to.get_mut(..row).ok_or_else(|| invalid("saved layer row"))?.copy_from_slice(from);
    }
    Ok(whole)
}

#[cfg(test)]
mod strict_png_tests {
    use super::*;
    #[test]
    fn native_backup_rejects_exact_zlib_end_corruption_with_recomputed_png_crc() {
        let rgba = [17, 32, 75, 255, 0, 0, 0, 0];
        let good = crate::project::png_of(2, 1, &rgba).unwrap();
        assert_eq!(strict_layer_png(&good, 2, 1).unwrap(), rgba);
        // Writer's actual final nonempty IDAT, CRC+length rebuilt for all
        // negative specimens. Thus physical IEND and PNG chunk CRC alone
        // cannot discriminate those damaged compressed streams.
        let mut at = 8usize;
        let mut last = None;
        while at < good.len() {
            let len = u32::from_be_bytes(good[at..at + 4].try_into().unwrap()) as usize;
            let next = at + 12 + len;
            if &good[at + 4..at + 8] == b"IDAT" && len > 0 {
                last = Some((at, len));
            }
            at = next;
        }
        let (at, len) = last.unwrap();
        assert!(len >= 4);
        let original = &good[at + 8..at + 8 + len];
        let changed = |body: &[u8]| {
            let mut out = good[..at].to_vec();
            out.extend_from_slice(&(body.len() as u32).to_be_bytes());
            let from = out.len();
            out.extend_from_slice(b"IDAT");
            out.extend_from_slice(body);
            let crc = menrva_engine::zip::crc32(&out[from..]);
            out.extend_from_slice(&crc.to_be_bytes());
            out.extend_from_slice(&good[at + 12 + len..]);
            out
        };
        let mut flipped = original.to_vec();
        *flipped.last_mut().unwrap() ^= 1;
        let mut excess = original.to_vec();
        excess.push(0);
        for wrong in [changed(&flipped), changed(&original[..len - 1]), changed(&excess)] {
            assert!(exact_layer_zlib(&wrong, 2, 1).is_err());
            assert!(strict_layer_png(&wrong, 2, 1).is_err());
        }
        // Large enough to exercise dictionary output/stream chunk boundaries.
        let big: Vec<u8> = (0..257 * 269 * 4usize).map(|i| (i.wrapping_mul(31) ^ i.rotate_left(5)) as u8).collect();
        let bytes = crate::project::png_of(257, 269, &big).unwrap();
        assert_eq!(strict_layer_png(&bytes, 257, 269).unwrap(), big);
    }

    #[test]
    fn native_backup_refuses_duplicate_iend_after_a_complete_layer() {
        let rgba = [17, 32, 75, 255, 0, 0, 0, 0];
        let mut bytes = crate::project::png_of(2, 1, &rgba).unwrap();
        assert_eq!(strict_layer_png(&bytes, 2, 1).unwrap(), rgba);
        let tail = bytes[bytes.len() - 12..].to_vec();
        bytes.extend_from_slice(&tail);
        assert!(strict_layer_png(&bytes, 2, 1).is_err());
    }
}

struct Plan {
    names: Vec<String>,
    missing: Vec<String>,
    hashes: HashMap<LayerId, u64>,
    stores: Vec<(LayerId, Vec<u8>)>,
    size: (u32, u32),
    history: Option<history_file::BackupHistory>,
}
fn optional(root: &Path, name: String, yes: &mut BTreeSet<String>, no: &mut Vec<String>) -> Result<Option<PathBuf>> {
    let found = named_file(root, &name)?;
    if found.is_some() {
        yes.insert(name);
    } else {
        no.push(name);
    }
    Ok(found)
}
fn plan(root: &Path, cancelled: &dyn Fn() -> bool) -> Result<Plan> {
    plan_from(root, root, cancelled)
}

// A kept version owns its own document and pixels, but its immutable
// history files live with the original artwork. Never substitute the
// original's current pixels or current history index for that version.
fn version_file_root<'a>(root: &'a Path, history_root: &'a Path, name: &str) -> &'a Path {
    if name.starts_with("history/") { history_root } else { root }
}
fn plan_from(root: &Path, history_root: &Path, cancelled: &dyn Fn() -> bool) -> Result<Plan> {
    check_cancel(cancelled)?;
    let document_bytes = read_exact_file(&required(root, "artwork.json")?, 8 << 20)?;
    let raw: serde_json::Value = serde_json::from_slice(&document_bytes).map_err(|e| invalid(e.to_string()))?;
    let file: ArtworkFile = serde_json::from_slice(&document_bytes).map_err(|e| invalid(e.to_string()))?;
    if file.format != FORMAT
        || file.version != VERSION
        || !ordinary_document(&file.document)
        || file.model.is_some()
        || file.plugin.is_some()
        || !file.outside.is_empty()
        || !file.rough.is_empty()
        || file.plugin_layer.is_some()
        || !file.plugin_values.is_empty()
        || file.history.is_some() && file.undo_history.is_none()
        || file.references.len() >= crate::reference_window::MOST_REFERENCE_WINDOWS
    {
        return Err(unsupported());
    }
    // The ordinary document reader can drop an unreadable Layer record.
    // A verified portable backup cannot call that a complete project.
    let canonical_doc: serde_json::Value =
        serde_json::from_slice(&serde_json::to_vec(&file.document).map_err(|e| invalid(e.to_string()))?)
            .map_err(|e| invalid(e.to_string()))?;
    if raw.get("document") != Some(&canonical_doc) {
        return Err(invalid("one or more saved document fields could not be admitted without repair"));
    }
    let doc = &file.document;
    let size = (doc.width(), doc.height());
    let mut names = BTreeSet::new();
    let mut missing = Vec::new();
    names.insert("artwork.json".to_owned());
    for n in ["thumbnail.png", "about/photo.jpg", "about/signature.json"] {
        optional(root, n.to_owned(), &mut names, &mut missing)?;
    }
    if file.reference.is_some() {
        optional(root, "reference.png".into(), &mut names, &mut missing)?;
    }
    for i in 0..file.references.len() {
        optional(root, crate::reference_window::more_picture(i), &mut names, &mut missing)?;
    }
    let mut hashes = HashMap::new();
    let mut stores = Vec::new();
    for layer in doc.layers() {
        check_cancel(cancelled)?;
        let id = layer.id;
        let pixel = doc.pixel_layer_ids().any(|p| p == id);
        let image = optional(root, format!("layers/{}.png", id.0), &mut names, &mut missing)?;
        optional(root, format!("layers/{}.thumb.png", id.0), &mut names, &mut missing)?;
        let store = optional(root, format!("layers/{}.store", id.0), &mut names, &mut missing)?;
        if !pixel && (image.is_some() || store.is_some()) {
            return Err(invalid("non-pixel layer has a saved pixel/store owner"));
        }
        if let Some(path) = image {
            let bytes = read_exact_file(&path, MAX_ENTRY)?;
            let rgba = strict_layer_png(&bytes, size.0, size.1)?;
            hashes.insert(id, pixels_hash(&rgba));
        }
        if let Some(path) = store {
            let bytes = read_exact_file(&path, MAX_ENTRY)?;
            let opened = crate::layer_store::decode(&bytes, size)
                .ok_or_else(|| invalid("invalid current private material store"))?;
            if !menrva_gpu::is_material_kind(opened.kind)
                || !crate::layer_store::oil_encoding(doc)
                || opened.bound_owner.is_some_and(|owner| owner != id)
                || hashes.get(&id) != Some(&opened.layer_hash)
            {
                return Err(invalid("private store does not match its actual pixel/owner/profile"));
            }
            stores.push((id, bytes));
            if stores.len() > 1 {
                return Err(invalid("multiple incompatible current material owners"));
            }
        }
    }
    // Old private relief or plugin store owners may be supported later.
    // A typed current material store is never relabeled or dropped here.
    let history = match &file.undo_history {
        Some(saved) => {
            let history =
                history_file::strict_backup_history(history_root, saved, doc, &hashes, &stores).map_err(invalid)?;
            for n in &history.names {
                required(history_root, n)?;
                names.insert(n.clone());
            }
            Some(history)
        }
        None => None,
    };
    let names: Vec<_> = names.into_iter().collect();
    if names.len() > MAX_FILES {
        return Err(NativeBackupError::Limit);
    }
    let mut total = 0u64;
    for name in &names {
        let len = fs::metadata(required(version_file_root(root, history_root, name), name)?)?.len();
        if len > MAX_ENTRY {
            return Err(NativeBackupError::Limit);
        }
        total = total.checked_add(len).ok_or(NativeBackupError::Limit)?;
        if total > MAX_TOTAL {
            return Err(NativeBackupError::Limit);
        }
    }
    Ok(Plan { names, missing, hashes, stores, size, history })
}
fn verify_files(root: &Path, plan: &Plan, m: &Manifest, cancelled: &dyn Fn() -> bool) -> Result<()> {
    verify_files_from(root, root, plan, m, cancelled)
}
fn verify_files_from(
    root: &Path,
    history_root: &Path,
    plan: &Plan,
    m: &Manifest,
    cancelled: &dyn Fn() -> bool,
) -> Result<()> {
    if plan.names.len() != m.files.len() || plan.names.iter().zip(&m.files).any(|(n, e)| n != &e.name) {
        return Err(NativeBackupError::Changed);
    }
    for name in &plan.missing {
        if named_file(root, name)?.is_some() {
            return Err(NativeBackupError::Changed);
        }
    }
    for entry in &m.files {
        check_cancel(cancelled)?;
        let data =
            read_exact_file(&required(version_file_root(root, history_root, &entry.name), &entry.name)?, MAX_ENTRY)?;
        if data.len() as u64 != entry.size || digest(&data) != entry.sha256 {
            return Err(NativeBackupError::Changed);
        }
    }
    Ok(())
}
struct Part(PathBuf);
impl Drop for Part {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}
fn create_part(parent: &Path) -> Result<(Part, fs::File)> {
    for _ in 0..128 {
        let name = format!(
            ".procraft-native-backup-{}-{}.part",
            std::process::id(),
            NEXT_PART.fetch_add(1, Ordering::Relaxed)
        );
        let path = parent.join(name);
        match fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(f) => return Ok((Part(path), f)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.into()),
        }
    }
    Err(NativeBackupError::Exists)
}

/// The desktop caller must keep its strict closed-Gallery source lease for
/// this whole method; the duplicate exact-byte verification also catches
/// a changed saved document/source. Never ordinary-save or re-export pixels.
pub fn export_saved_native_backup(
    source: &Path,
    target: &Path,
    cancelled: &dyn Fn() -> bool,
    progress: &dyn Fn(f32),
) -> Result<NativeBackupReceipt> {
    if !fs::symlink_metadata(source)?.file_type().is_dir() {
        return Err(invalid("source is not a saved Gallery directory"));
    }
    let root = fs::canonicalize(source)?;
    let parent = fs::canonicalize(target.parent().ok_or_else(|| invalid("no backup destination folder"))?)?;
    let name = target.file_name().ok_or_else(|| invalid("no backup destination name"))?;
    let target = parent.join(name);
    if parent.starts_with(&root) {
        return Err(invalid("backup destination is inside the source project"));
    }
    if fs::symlink_metadata(&target).is_ok() {
        return Err(NativeBackupError::Exists);
    }
    let source = plan(&root, cancelled)?;
    let (part, out) = create_part(&parent)?;
    let mut zip = ZipWriter::to(std::io::BufWriter::new(out));
    let mut files = Vec::with_capacity(source.names.len());
    let mut total = 0u64;
    for (i, name) in source.names.iter().enumerate() {
        check_cancel(cancelled)?;
        let bytes = read_exact_file(&required(&root, name)?, MAX_ENTRY)?;
        total = total.checked_add(bytes.len() as u64).ok_or(NativeBackupError::Limit)?;
        if total > MAX_TOTAL {
            return Err(NativeBackupError::Limit);
        }
        files.push(Entry { name: name.clone(), size: bytes.len() as u64, sha256: digest(&bytes) });
        // Native layers/material/history are already compressed; do not
        // waste CPU or another full archive allocation re-deflating them.
        zip.add_aligned(name, &bytes, 1);
        progress((i + 1) as f32 / source.names.len() as f32 * 0.8);
    }
    let manifest = Manifest {
        format: FORMAT_TAG.into(),
        version: BACKUP_VERSION,
        time_lapse_included: false,
        previous_versions_included: false,
        files,
    };
    let bytes = serde_json::to_vec(&manifest).map_err(|e| invalid(e.to_string()))?;
    if bytes.len() as u64 > MAX_MANIFEST {
        return Err(NativeBackupError::Limit);
    }
    zip.add_aligned(MANIFEST, &bytes, 1);
    let mut out = zip.finish_to()?;
    out.flush()?;
    out.get_ref().sync_all()?;
    drop(out);
    // Validate again that the source and copied raw data still belong to
    // the same actual saved document and carrier. Verify the written ZIP
    // before publishing it, not merely the writer's success return.
    let second = plan(&root, cancelled)?;
    if source.names != second.names || source.missing != second.missing {
        return Err(NativeBackupError::Changed);
    }
    verify_files(&root, &second, &manifest, cancelled)?;
    {
        let (zip, back, back_bytes) = read_archive(&part.0)?;
        if back != manifest || back_bytes != bytes {
            return Err(invalid("archive manifest changed on disk"));
        }
        for e in &manifest.files {
            check_cancel(cancelled)?;
            let _ = entry_bytes(&zip, e)?;
        }
    }
    progress(0.95);
    check_cancel(cancelled)?;
    // Atomic no-overwrite publication. A destination filesystem without
    // hard-link support fails explicitly rather than copying over a file.
    fs::hard_link(&part.0, &target).map_err(|e| {
        if e.kind() == std::io::ErrorKind::AlreadyExists { NativeBackupError::Exists } else { e.into() }
    })?;
    progress(1.0);
    Ok(receipt(&manifest, &bytes))
}

// Only the separate, versioned portable .pcbak owner uses this admission:
// its original v1 writer and today's writer both emit exact stored records.
// Repacked valid ZIP64/descriptor archives can still prove the same manifest.
// Ordinary artwork/package and legacy history recovery remain independent.
fn read_archive(path: &Path) -> Result<(StrictZipReader<'static>, Manifest, Vec<u8>)> {
    const MAX_ARCHIVE: u64 = MAX_TOTAL + MAX_MANIFEST + (4 << 20);
    let m = fs::symlink_metadata(path)?;
    if !m.file_type().is_file() || m.len() > MAX_ARCHIVE {
        return Err(NativeBackupError::Limit);
    }
    // Bound the actual opened file, not solely the initial path metadata.
    // Stable symlinks were already refused; a substituted FIFO/symlink
    // must not defeat this by blocking or redirecting the restore worker.
    #[cfg(unix)]
    let file = {
        use rustix::fs::{Mode, OFlags, open};
        fs::File::from(
            open(path, OFlags::RDONLY | OFlags::NONBLOCK | OFlags::NOFOLLOW | OFlags::CLOEXEC, Mode::empty())
                .map_err(std::io::Error::from)?,
        )
    };
    #[cfg(windows)]
    let file = {
        use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
        let file = fs::OpenOptions::new().read(true).custom_flags(0x0020_0000).open(path)?;
        if file.metadata()?.file_attributes() & 0x400 != 0 {
            return Err(invalid("native backup archive is not a regular file"));
        }
        file
    };
    #[cfg(not(any(unix, windows)))]
    let file = fs::File::open(path)?;
    let zip = StrictZipReader::from_file(file, MAX_ARCHIVE, MAX_FILES + 1, MAX_ENTRY as usize)
        .ok_or_else(|| invalid("native backup archive records disagree or are unreadable"))?;
    let mut found = std::collections::BTreeMap::new();
    for e in zip.facts() {
        let entry_max = if e.name == MANIFEST { MAX_MANIFEST } else { MAX_ENTRY };
        if !e.plain
            || e.encrypted
            || (!safe_name(e.name) && e.name != MANIFEST)
            || (e.size as u64) > entry_max
            || e.compressed as u64 > MAX_ENTRY
            || found.insert(e.name.to_owned(), e.size as u64).is_some()
        {
            return Err(invalid("unsafe, duplicate, or oversized native backup entry"));
        }
        if found.len() > MAX_FILES + 1 {
            return Err(NativeBackupError::Limit);
        }
    }
    if !found.contains_key(MANIFEST) {
        return Err(invalid("native backup manifest missing"));
    }
    let bytes = zip.read(MANIFEST).ok_or_else(|| invalid("native backup manifest unreadable"))?;
    let manifest: Manifest = serde_json::from_slice(&bytes).map_err(|e| invalid(e.to_string()))?;
    if serde_json::to_vec(&manifest).map_err(|e| invalid(e.to_string()))? != bytes
        || manifest.format != FORMAT_TAG
        || manifest.version != BACKUP_VERSION
        || manifest.time_lapse_included
        || manifest.previous_versions_included
        || manifest.files.is_empty()
        || manifest.files.len() > MAX_FILES
        || manifest.files.iter().zip(manifest.files.iter().skip(1)).any(|(a, b)| a.name >= b.name)
    {
        return Err(invalid("noncanonical or unsupported native backup manifest"));
    }
    found.remove(MANIFEST);
    if found.len() != manifest.files.len() || !found.contains_key("artwork.json") {
        return Err(invalid("native backup manifest file set"));
    }
    let mut total = 0u64;
    for e in &manifest.files {
        if !safe_name(&e.name) || found.get(&e.name) != Some(&e.size) {
            return Err(invalid("native backup entry is not its declared file"));
        }
        total = total.checked_add(e.size).ok_or(NativeBackupError::Limit)?;
        if e.size > MAX_ENTRY || total > MAX_TOTAL {
            return Err(NativeBackupError::Limit);
        }
    }
    Ok((zip, manifest, bytes))
}
fn entry_bytes(zip: &StrictZipReader<'_>, e: &Entry) -> Result<Vec<u8>> {
    let bytes = zip.read(&e.name).ok_or_else(|| invalid(format!("unreadable {}", e.name)))?;
    if bytes.len() as u64 != e.size || digest(&bytes) != e.sha256 {
        return Err(invalid(format!("digest mismatch {}", e.name)));
    }
    Ok(bytes)
}
fn create_verified_file(root: &Path, name: &str, data: &[u8]) -> Result<()> {
    if !safe_name(name) {
        return Err(invalid("unsafe restore name"));
    }
    let path = root.join(name);
    let parent = path.parent().ok_or_else(|| invalid("missing restore parent"))?;
    if parent != root {
        match fs::create_dir(parent) {
            Ok(()) => (),
            Err(e)
                if e.kind() == std::io::ErrorKind::AlreadyExists
                    && fs::symlink_metadata(parent).is_ok_and(|m| m.file_type().is_dir()) =>
            {
                ()
            }
            Err(e) => return Err(e.into()),
        }
    }
    let mut f = fs::OpenOptions::new().write(true).create_new(true).open(path)?;
    f.write_all(data)?;
    f.sync_all()?;
    Ok(())
}

/// Actual native offscreen restore of the staged saved project, including
/// GPU history's existing structural guards, not a success inferred just
/// from ZIP hashes or a lenient CanvasSession::open. No save or brush edit
/// is made. Whole stage remains hidden behind the Gallery import journal.
enum RestoredThumbnail {
    Exact,
    Private(Option<Vec<u8>>),
}

fn verify_native_restore(root: &Path, plan: &Plan) -> Result<RestoredThumbnail> {
    let session = CanvasSession::open(root.to_string_lossy().into_owned()).map_err(|e| invalid(e.to_string()))?;
    if !session.prepare_offscreen() {
        return Err(invalid("native renderer could not verify this project"));
    }
    // The current native recovery owner reports independent material or
    // history refusal even if a visible-layer fallback is renderable.
    // Never call a fallback backup verified merely because it looks intact.
    let custody = session.material_custody_status();
    if custody.unavailable_layers != 0
        || custody.current_material_refused
        || custody.history_refused
        || custody.kind == crate::material_status::MaterialOwnerKind::InvalidBinding
    {
        return Err(invalid("native restore refused saved material or undo history"));
    }
    let mut guard = session.shared.lock();
    let st = &mut *guard;
    let rebuild_private_thumbnail =
        !st.doc.private_layers().is_empty() && plan.names.iter().any(|name| name == "thumbnail.png");
    let (c, g) = (
        st.canvas.as_mut().ok_or_else(|| invalid("native canvas unavailable"))?,
        st.gpu.as_ref().ok_or_else(|| invalid("native GPU unavailable"))?,
    );
    c.render(g, &mut st.doc, None);
    let counts = plan.history.as_ref().map_or((0, 0), |h| h.counts);
    if c.steps_ahead() != counts
        || plan.history.as_ref().is_some_and(|h| c.steps_made() != h.steps_made)
        || c.stores().len() != plan.stores.len()
    {
        return Err(invalid("native restore did not retain the named undo/redo or material owners"));
    }
    for (&id, &hash) in &plan.hashes {
        let rgba = c.read_layer(g, id).map_err(|e| invalid(e.to_string()))?;
        if pixels_hash(&rgba) != hash {
            return Err(invalid("native restored layer differs from saved pixels"));
        }
    }
    for (id, bytes) in &plan.stores {
        let expected = crate::layer_store::decode(bytes, plan.size).ok_or_else(|| invalid("saved material store"))?;
        let actual = c.store(*id).ok_or_else(|| invalid("missing actual restored material store"))?;
        if actual.kind != expected.kind
            || actual.material != expected.material
            || actual.planes.len() != expected.planes.len()
        {
            return Err(invalid("native restored material metadata differs"));
        }
        for (p, want) in actual.planes.iter().zip(&expected.planes) {
            if c.read_layer(g, *p).map_err(|e| invalid(e.to_string()))?.as_slice() != want.as_slice() {
                return Err(invalid("native restored raw material differs"));
            }
        }
    }
    drop(guard);
    // The verified archive may legitimately contain an older, unfiltered
    // display derivative. Editable data and its manifest remain exact. Never
    // let that derivative become a public Gallery cover for private layers.
    Ok(if rebuild_private_thumbnail {
        RestoredThumbnail::Private(session.preview_png(super::THUMBNAIL_SIDE))
    } else {
        RestoredThumbnail::Exact
    })
}

// Called only once the complete extracted source and exact file set were
// verified. The stage is still unpublished. Only the derived cover can
// change; if rendering refused, omit it rather than exposing stale pixels.
fn publish_restored_thumbnail(root: &Path, thumbnail: RestoredThumbnail) -> Result<()> {
    let RestoredThumbnail::Private(bytes) = thumbnail else { return Ok(()) };
    let path = required(root, "thumbnail.png")?;
    match bytes {
        Some(bytes) => {
            let (part, mut out) = create_part(root)?;
            out.write_all(&bytes)?;
            out.sync_all()?;
            drop(out);
            fs::rename(&part.0, &path)?;
        }
        None => fs::remove_file(&path)?,
    }
    Ok(())
}

/// Source-bound receipt for making a separate copy of the actual kept
/// artwork. The fingerprint covers the note and admitted complete file set,
/// including the older document's own history index and private stores.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct EarlierCopyOffer {
    pub kept_ms: u64,
    pub identity: String,
    pub files: u32,
    pub bytes: u64,
}

pub(crate) struct EarlierCopy {
    pub(crate) offer: EarlierCopyOffer,
    manifest: Manifest,
}

fn earlier_note(dir: &Path) -> Result<(PathBuf, Vec<u8>, u64)> {
    // A legacy interrupted in-place swap is ambiguous. Its evidence
    // remains exactly where it is; do not clean it up or interpret it.
    for name in ["previous.making", "previous.replaced", "previous.restoring"] {
        match fs::symlink_metadata(dir.join(name)) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            Ok(_) => return Err(invalid("an interrupted earlier-version operation is present")),
            Err(e) => return Err(e.into()),
        }
    }
    let previous = dir.join(crate::previous::FOLDER);
    if !fs::symlink_metadata(&previous)?.file_type().is_dir() {
        return Err(invalid("earlier version is not a regular directory"));
    }
    let note = read_exact_file(&previous.join("kept.txt"), 4096)?;
    let when = std::str::from_utf8(&note)
        .ok()
        .and_then(|s| s.lines().next())
        .and_then(|s| s.trim().parse::<u64>().ok())
        .filter(|n| *n > 0 && *n <= 253_402_300_799_999)
        .ok_or_else(|| invalid("earlier-version date is not recorded"))?;
    Ok((previous, note, when))
}

/// Called under the original's closed-owner lease. With a fresh staging
/// path, creates only a copy of the exact files offered; never modifies
/// the previous version, current document or their shared history.
pub(crate) fn capture_earlier_copy(
    dir: &Path,
    stage: Option<&Path>,
    expected: Option<&EarlierCopyOffer>,
) -> Result<EarlierCopy> {
    let (previous, note, kept_ms) = earlier_note(dir)?;
    let source = plan_from(&previous, dir, &|| false)?;
    // Names already sorted and bounded by the original strict backup owner.
    let mut entries = Vec::with_capacity(source.names.len());
    for name in &source.names {
        let root = version_file_root(&previous, dir, name);
        let bytes = read_exact_file(&required(root, name)?, MAX_ENTRY)?;
        entries.push(Entry { name: name.clone(), size: bytes.len() as u64, sha256: digest(&bytes) });
    }
    let manifest = Manifest {
        format: FORMAT_TAG.to_owned(),
        version: BACKUP_VERSION,
        time_lapse_included: false,
        previous_versions_included: false,
        files: entries,
    };
    let canonical = serde_json::to_vec(&manifest).map_err(|e| invalid(e.to_string()))?;
    let mut digestor = Sha256::new();
    digestor.update(b"procraft earlier copy/1\0");
    // This is a local Gallery offer, not a portable file ID. Identical
    // document/file bytes in two separate artworks do not authorize a
    // copy from an artwork other than the one explicitly selected.
    let source_name = dir.to_str().ok_or_else(|| invalid("invalid local artwork path"))?;
    digestor.update((source_name.len() as u64).to_le_bytes());
    digestor.update(source_name.as_bytes());
    digestor.update((note.len() as u64).to_le_bytes());
    digestor.update(&note);
    digestor.update(&canonical);
    let identity = digestor.finalize().iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().concat();
    let offer = EarlierCopyOffer {
        kept_ms,
        identity,
        files: u32::try_from(manifest.files.len()).map_err(|_| NativeBackupError::Limit)?,
        bytes: manifest
            .files
            .iter()
            .try_fold(0u64, |total, e| total.checked_add(e.size))
            .filter(|total| *total <= MAX_TOTAL)
            .ok_or(NativeBackupError::Limit)?,
    };
    if expected.is_some_and(|want| want != &offer) {
        return Err(NativeBackupError::Changed);
    }
    if let Some(stage) = stage {
        // A fresh sibling of the Gallery (not deep inside it): a process
        // ending before renderer verification cannot publish an artwork.
        if fs::read_dir(stage)?.next().is_some() {
            return Err(invalid("earlier copy stage is not empty"));
        }
        for entry in manifest
            .files
            .iter()
            .filter(|e| e.name != "artwork.json")
            .chain(manifest.files.iter().filter(|e| e.name == "artwork.json"))
        {
            let root = version_file_root(&previous, dir, &entry.name);
            let bytes = read_exact_file(&required(root, &entry.name)?, MAX_ENTRY)?;
            if bytes.len() as u64 != entry.size || digest(&bytes) != entry.sha256 {
                return Err(NativeBackupError::Changed);
            }
            create_verified_file(stage, &entry.name, &bytes)?;
        }
    }
    let again = plan_from(&previous, dir, &|| false)?;
    if again.names != source.names || again.missing != source.missing {
        return Err(NativeBackupError::Changed);
    }
    let (_, again_note, again_ms) = earlier_note(dir)?;
    if again_note != note || again_ms != kept_ms {
        return Err(NativeBackupError::Changed);
    }
    verify_files_from(&previous, dir, &again, &manifest, &|| false)?;
    Ok(EarlierCopy { offer, manifest })
}

/// Run after releasing the original's closed-owner lease: native opening
/// of the isolated staging project must not recursively take that lease.
pub(crate) fn verify_earlier_copy(stage: &Path, capture: &EarlierCopy) -> Result<()> {
    let actual = plan(stage, &|| false)?;
    verify_files(stage, &actual, &capture.manifest, &|| false)?;
    let thumbnail = verify_native_restore(stage, &actual)?;
    verify_files(stage, &actual, &capture.manifest, &|| false)?;
    let mut after = BTreeSet::new();
    for e in fs::read_dir(stage)? {
        let e = e?;
        let name = e.file_name().into_string().map_err(|_| invalid("unexpected earlier-copy file"))?;
        if e.file_type()?.is_dir() && matches!(name.as_str(), "layers" | "history" | "about") {
            for part in fs::read_dir(e.path())? {
                let part = part?;
                if !part.file_type()?.is_file() {
                    return Err(invalid("unexpected earlier-copy subdirectory"));
                }
                let leaf = part.file_name().into_string().map_err(|_| invalid("unexpected earlier-copy file"))?;
                after.insert(format!("{name}/{leaf}"));
                if after.len() > MAX_FILES {
                    return Err(NativeBackupError::Limit);
                }
            }
        } else if e.file_type()?.is_file() {
            after.insert(name);
        } else {
            return Err(invalid("unexpected earlier-copy owner"));
        }
        if after.len() > MAX_FILES {
            return Err(NativeBackupError::Limit);
        }
    }
    if after.iter().ne(actual.names.iter()) {
        return Err(invalid("native earlier copy changed its exact saved file set"));
    }
    publish_restored_thumbnail(stage, thumbnail)
}

/// The Gallery alone creates this fresh directory, holds its import journal
/// and removes it on failure. No direct restore over any existing artwork.
pub(crate) fn restore_into_new_gallery_folder(
    archive: &Path,
    root: &Path,
    journal: &str,
    cancelled: &dyn Fn() -> bool,
    progress: &dyn Fn(f32),
) -> Result<NativeBackupReceipt> {
    let initial = fs::read_dir(root)?.collect::<std::io::Result<Vec<_>>>()?;
    if initial.len() != 1
        || !initial
            .iter()
            .all(|e| e.file_name() == std::ffi::OsStr::new(journal) && e.file_type().is_ok_and(|t| t.is_file()))
    {
        return Err(invalid("restore requires a fresh, held Gallery import directory"));
    }
    let (zip, manifest, bytes) = read_archive(archive)?;
    let mut wrote = 0usize;
    // The document is written last; the import journal hides the entire
    // new directory until actual native validation below has succeeded.
    for e in manifest
        .files
        .iter()
        .filter(|e| e.name != "artwork.json")
        .chain(manifest.files.iter().filter(|e| e.name == "artwork.json"))
    {
        check_cancel(cancelled)?;
        let data = entry_bytes(&zip, e)?;
        create_verified_file(root, &e.name, &data)?;
        wrote += 1;
        progress(wrote as f32 / manifest.files.len() as f32 * 0.75);
    }
    drop(zip);
    let actual = plan(root, cancelled)?;
    verify_files(root, &actual, &manifest, cancelled)?;
    check_cancel(cancelled)?;
    let thumbnail = verify_native_restore(root, &actual)?;
    // Staging the native reader must not modify the retained artwork files.
    verify_files(root, &actual, &manifest, cancelled)?;
    let mut after = BTreeSet::new();
    for e in fs::read_dir(root)? {
        let e = e?;
        let name = e.file_name().into_string().map_err(|_| invalid("unexpected restore file"))?;
        if name == journal && e.file_type()?.is_file() {
            continue;
        }
        if e.file_type()?.is_dir() && matches!(name.as_str(), "layers" | "history" | "about") {
            for part in fs::read_dir(e.path())? {
                let part = part?;
                if !part.file_type()?.is_file() {
                    return Err(invalid("unexpected restore subdirectory"));
                }
                let leaf = part.file_name().into_string().map_err(|_| invalid("unexpected restore file"))?;
                after.insert(format!("{name}/{leaf}"));
                if after.len() > MAX_FILES {
                    return Err(NativeBackupError::Limit);
                }
            }
        } else if e.file_type()?.is_file() {
            after.insert(name);
        } else {
            return Err(invalid("unexpected restore owner"));
        }
        if after.len() > MAX_FILES {
            return Err(NativeBackupError::Limit);
        }
    }
    if after.iter().ne(actual.names.iter()) {
        return Err(invalid("native restore changed its saved file set"));
    }
    check_cancel(cancelled)?;
    publish_restored_thumbnail(root, thumbnail)?;
    progress(1.0);
    Ok(receipt(&manifest, &bytes))
}

// Explicit portable native backup v1 only. The ordinary package reader and
// legacy history salvage are not tightened by this archive-admission owner.
#[cfg(test)]
mod strict_archive_tests {
    use super::*;
    use crate::history_size_tests::{folder, text};
    use menrva_engine::zip::{ZipReader as LegacyZipReader, crc32};

    // Actual CPython 3.12.16 zipfile outputs, using force_zip64 for both
    // members. The pipe has data descriptors, and GLOBAL also forces the
    // writer's ZIP64 directory via its reduced fixture-only size threshold.
    const PYTHON_SEEK: &str = "UEsDBC0AAAAIAAAAIQBGxj4m//////////8MABQAYXJ0d29yay5qc29uAQAQAGAMAAAAAAAAVAAAAAAAAADtzNENgCAMBcB/p3gTuAWDVKhJQwRTi+L2Js7xboBLU3KgSdit2CTXcaKYa47uL3abMVxhF1oPSIN4PN0rSs/j0Bbrkjhw4MCBAwcOHDhw4MDhHz5QSwMELQAAAAgAAAAhAHthlgL//////////xkAFABQcm9DcmFmdE5hdGl2ZUJhY2t1cC5qc29uAQAQABwBAAAAAAAAxQAAAAAAAABlTV1ugzAMvoufzZQ4CVCuUlUoBaNlBYKSwKRWvfs8tLdJtmx9vy+YYlp8gQ62FIfkp1KtvoSDq+wPHqu7Hx77BggHpxziCp1GKGHhfvZb5j6sw7yPPEI3+TkzSgwfIe65/zPk/5IpzJyhu75g9QtLtU/lO6bHx1eWAoQcnoIaXbfyf3pytYhJKdQtkpZDDdoGjcLGoalRyzQNaueQlEESQl8skrWCyaoWjUGFgrnLSWkyWNOvXTsSsxjMGePOQGdv79v7B1BLAQItAy0AAAAIAAAAIQBGxj4mVAAAAGAMAAAMAAAAAAAAAAAAAACAAQAAAABhcnR3b3JrLmpzb25QSwECLQMtAAAACAAAACEAe2GWAsUAAAAcAQAAGQAAAAAAAAAAAAAAgAGSAAAAUHJvQ3JhZnROYXRpdmVCYWNrdXAuanNvblBLBQYAAAAAAgACAIEAAACiAQAAAAA=";
    const PYTHON_PIPE: &str = "UEsDBC0ACAAIAAAAIQAAAAAA//////////8MABQAYXJ0d29yay5qc29uAQAQAAAAAAAAAAAAAAAAAAAAAADtzNENgCAMBcB/p3gTuAWDVKhJQwRTi+L2Js7xboBLU3KgSdit2CTXcaKYa47uL3abMVxhF1oPSIN4PN0rSs/j0Bbrkjhw4MCBAwcOHDhw4MDhHz5QSwcIRsY+JlQAAAAAAAAAYAwAAAAAAABQSwMELQAIAAgAAAAhAAAAAAD//////////xkAFABQcm9DcmFmdE5hdGl2ZUJhY2t1cC5qc29uAQAQAAAAAAAAAAAAAAAAAAAAAABlTV1ugzAMvoufzZQ4CVCuUlUoBaNlBYKSwKRWvfs8tLdJtmx9vy+YYlp8gQ62FIfkp1KtvoSDq+wPHqu7Hx77BggHpxziCp1GKGHhfvZb5j6sw7yPPEI3+TkzSgwfIe65/zPk/5IpzJyhu75g9QtLtU/lO6bHx1eWAoQcnoIaXbfyf3pytYhJKdQtkpZDDdoGjcLGoalRyzQNaueQlEESQl8skrWCyaoWjUGFgrnLSWkyWNOvXTsSsxjMGePOQGdv79v7B1BLBwh7YZYCxQAAAAAAAAAcAQAAAAAAAFBLAQItAy0ACAAIAAAAIQBGxj4mVAAAAGAMAAAMAAAAAAAAAAAAAACAAQAAAABhcnR3b3JrLmpzb25QSwECLQMtAAgACAAAACEAe2GWAsUAAAAcAQAAGQAAAAAAAAAAAAAAgAGqAAAAUHJvQ3JhZnROYXRpdmVCYWNrdXAuanNvblBLBQYAAAAAAgACAIEAAADSAQAAAAA=";
    const PYTHON_GLOBAL: &str = "UEsDBC0ACAAIAAAAIQAAAAAA//////////8MABQAYXJ0d29yay5qc29uAQAQAAAAAAAAAAAAAAAAAAAAAADtzNENgCAMBcB/p3gTuAWDVKhJQwRTi+L2Js7xboBLU3KgSdit2CTXcaKYa47uL3abMVxhF1oPSIN4PN0rSs/j0Bbrkjhw4MCBAwcOHDhw4MDhHz5QSwcIRsY+JlQAAAAAAAAAYAwAAAAAAABQSwMELQAIAAgAAAAhAAAAAAD//////////xkAFABQcm9DcmFmdE5hdGl2ZUJhY2t1cC5qc29uAQAQAAAAAAAAAAAAAAAAAAAAAABlTV1ugzAMvoufzZQ4CVCuUlUoBaNlBYKSwKRWvfs8tLdJtmx9vy+YYlp8gQ62FIfkp1KtvoSDq+wPHqu7Hx77BggHpxziCp1GKGHhfvZb5j6sw7yPPEI3+TkzSgwfIe65/zPk/5IpzJyhu75g9QtLtU/lO6bHx1eWAoQcnoIaXbfyf3pytYhJKdQtkpZDDdoGjcLGoalRyzQNaueQlEESQl8skrWCyaoWjUGFgrnLSWkyWNOvXTsSsxjMGePOQGdv79v7B1BLBwh7YZYCxQAAAAAAAAAcAQAAAAAAAFBLAQItAy0ACAAIAAAAIQBGxj4m//////////8MABQAAAAAAAAAAACAAQAAAABhcnR3b3JrLmpzb24BABAAYAwAAAAAAABUAAAAAAAAAFBLAQItAy0ACAAIAAAAIQB7YZYC//////////8ZABwAAAAAAAAAAACAAf////9Qcm9DcmFmdE5hdGl2ZUJhY2t1cC5qc29uAQAYABwBAAAAAAAAxQAAAAAAAACqAAAAAAAAAFBLBgYsAAAAAAAAAC0ALQAAAAAAAAAAAAIAAAAAAAAAAgAAAAAAAACxAAAAAAAAANIBAAAAAAAAUEsGBwAAAACDAgAAAAAAAAEAAABQSwUGAAAAAAIAAgCxAAAA0gEAAAAA";

    fn z16(bytes: &[u8], at: usize) -> u16 {
        u16::from_le_bytes(bytes[at..at + 2].try_into().unwrap())
    }
    fn z32(bytes: &[u8], at: usize) -> u32 {
        u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
    }
    fn put16(bytes: &mut [u8], at: usize, v: u16) {
        bytes[at..at + 2].copy_from_slice(&v.to_le_bytes());
    }
    fn put32(bytes: &mut [u8], at: usize, v: u32) {
        bytes[at..at + 4].copy_from_slice(&v.to_le_bytes());
    }
    #[derive(Clone, Copy)]
    struct Record {
        central: usize,
        local: usize,
        body: usize,
        compressed: usize,
    }
    fn records(bytes: &[u8]) -> (usize, Vec<(String, Record)>) {
        let end = bytes.len() - 22;
        assert_eq!(z32(bytes, end), 0x0605_4b50);
        let directory = z32(bytes, end + 16) as usize;
        let mut at = directory;
        let mut records = Vec::new();
        for _ in 0..z16(bytes, end + 10) {
            assert_eq!(z32(bytes, at), 0x0201_4b50);
            let (n, x, c) = (z16(bytes, at + 28) as usize, z16(bytes, at + 30) as usize, z16(bytes, at + 32) as usize);
            let name = std::str::from_utf8(&bytes[at + 46..at + 46 + n]).unwrap().to_owned();
            let local = z32(bytes, at + 42) as usize;
            assert_eq!(z32(bytes, local), 0x0403_4b50);
            let body = local + 30 + z16(bytes, local + 26) as usize + z16(bytes, local + 28) as usize;
            records.push((name, Record { central: at, local, body, compressed: z32(bytes, at + 20) as usize }));
            at += 46 + n + x + c;
        }
        assert_eq!(at, end);
        (directory, records)
    }
    fn record(bytes: &[u8], name: &str) -> Record {
        records(bytes).1.into_iter().find(|(n, _)| n == name).unwrap().1
    }
    // Insert physical data just before the next local header or the
    // directory. Repair *all* affected central offsets and the EOCD start
    // so a refusal cannot simply be attributed to an inconvenient offset.
    fn insert(bytes: &[u8], at: usize, extra: &[u8]) -> Vec<u8> {
        let (directory, entries) = records(bytes);
        assert!(at <= directory);
        let mut out = bytes.to_vec();
        out.splice(at..at, extra.iter().copied());
        let delta = extra.len();
        let end = out.len() - 22;
        put32(&mut out, end + 16, (directory + delta) as u32);
        for (_, e) in entries {
            if e.local >= at {
                put32(&mut out, e.central + delta + 42, (e.local + delta) as u32);
            }
        }
        out
    }
    fn mark_descriptor(bytes: &mut [u8], name: &str) {
        let e = record(bytes, name);
        let flags = z16(bytes, e.central + 8) | 8;
        put16(bytes, e.central + 8, flags);
        put16(bytes, e.local + 6, flags);
        for offset in [14, 18, 22] {
            put32(bytes, e.local + offset, 0);
        }
    }
    fn add_descriptor(bytes: &[u8], signed: bool) -> Vec<u8> {
        let e = record(bytes, "artwork.json");
        let mut descriptor = Vec::new();
        if signed {
            descriptor.extend_from_slice(&0x0807_4b50u32.to_le_bytes());
        }
        for offset in [16, 20, 24] {
            descriptor.extend_from_slice(&bytes[e.central + offset..e.central + offset + 4]);
        }
        let mut out = insert(bytes, e.body + e.compressed, &descriptor);
        mark_descriptor(&mut out, "artwork.json");
        out
    }
    fn repack_deflated(bytes: &[u8]) -> Vec<u8> {
        let old = LegacyZipReader::new(bytes).unwrap();
        let mut zip = ZipWriter::new();
        for name in old.names() {
            zip.add(name, &old.read(name).unwrap());
        }
        let out = zip.finish();
        let e = record(&out, "artwork.json");
        assert_eq!(z16(&out, e.central + 10), 8, "fixture document is actually deflated");
        out
    }
    fn deflate_suffix(bytes: &[u8], tail: &[u8]) -> Vec<u8> {
        let e = record(bytes, "artwork.json");
        assert_eq!(z16(bytes, e.central + 10), 8);
        let mut out = insert(bytes, e.body + e.compressed, tail);
        let n = (e.compressed + tail.len()) as u32;
        put32(&mut out, e.central + tail.len() + 20, n);
        put32(&mut out, e.local + 18, n);
        out
    }
    fn malformed(bytes: &[u8]) -> Vec<(&'static str, Vec<u8>)> {
        let e = record(bytes, "artwork.json");
        assert_eq!(z16(bytes, e.central + 10), 0);
        let mut bad = Vec::new();
        let mut method = bytes.to_vec();
        put16(&mut method, e.local + 8, 8);
        bad.push(("method", method));
        let mut flags = bytes.to_vec();
        put16(&mut flags, e.local + 6, z16(bytes, e.local + 6) | 1);
        bad.push(("flags", flags));
        for (name, offset) in [("crc", 14), ("compressed", 18), ("size", 22)] {
            let mut out = bytes.to_vec();
            put32(&mut out, e.local + offset, z32(bytes, e.local + offset) ^ 1);
            bad.push((name, out));
        }
        let mut missing = bytes.to_vec();
        mark_descriptor(&mut missing, "artwork.json");
        bad.push(("missing-descriptor", missing));
        let mut descriptor = add_descriptor(bytes, true);
        descriptor[e.body + e.compressed + 4] ^= 1;
        bad.push(("bad-descriptor", descriptor));
        bad.push(("unindexed-gap", insert(bytes, e.body + e.compressed, &[0x5a])));
        let compressed = repack_deflated(bytes);
        bad.push(("unused-deflate-suffix", deflate_suffix(&compressed, &[0xa5])));
        let second = miniz_oxide::deflate::compress_to_vec(b"not the admitted entry", 6);
        bad.push(("second-deflate-stream", deflate_suffix(&compressed, &second)));
        bad
    }
    fn legacy_exact(bytes: &[u8], valid: &[u8]) {
        let old = LegacyZipReader::new(bytes).unwrap();
        let expected = LegacyZipReader::new(valid).unwrap();
        assert!(old.names_agree());
        let names: Vec<_> = old.names().collect();
        assert_eq!(names, expected.names().collect::<Vec<_>>());
        for name in names {
            assert_eq!(
                old.read(name).unwrap(),
                expected.read(name).unwrap(),
                "old byte/digest gate alone would not detect this archive discrepancy"
            );
        }
    }
    fn all_entries(path: &Path) -> Result<NativeBackupReceipt> {
        let (zip, manifest, bytes) = read_archive(path)?;
        for e in &manifest.files {
            entry_bytes(&zip, e)?;
        }
        Ok(receipt(&manifest, &bytes))
    }
    #[test]
    fn native_backup_exact_zip_v1_and_independent_zip64_descriptor_admission() {
        let root = folder("backup-exact-zip-admission");
        fs::create_dir_all(&root).unwrap();
        let path = root.join("fixture.pcbak");
        let data = b"Exact native backup directory fixture is not an artwork document.\n".repeat(48);
        let manifest = Manifest {
            format: FORMAT_TAG.into(),
            version: BACKUP_VERSION,
            time_lapse_included: false,
            previous_versions_included: false,
            files: vec![Entry { name: "artwork.json".into(), size: data.len() as u64, sha256: digest(&data) }],
        };
        let metadata = serde_json::to_vec(&manifest).unwrap();
        let want = receipt(&manifest, &metadata);
        // Exactly the original v1 producer layout, unchanged since the
        // format debuted: stored members, alignment 1, then the manifest.
        let mut writer = ZipWriter::new();
        writer.add_aligned("artwork.json", &data, 1);
        writer.add_aligned(MANIFEST, &metadata, 1);
        let stored = writer.finish();
        let entry = record(&stored, "artwork.json");
        assert_eq!(z32(&stored, entry.central + 16), crc32(&data));
        for bytes in [
            stored.clone(),
            repack_deflated(&stored),
            add_descriptor(&stored, true),
            add_descriptor(&stored, false),
            menrva_engine::base64::decode(PYTHON_SEEK).unwrap(),
            menrva_engine::base64::decode(PYTHON_PIPE).unwrap(),
            menrva_engine::base64::decode(PYTHON_GLOBAL).unwrap(),
        ] {
            fs::write(&path, &bytes).unwrap();
            assert_eq!(all_entries(&path).unwrap(), want);
            assert_eq!(fs::read(&path).unwrap(), bytes);
        }
        for (name, bytes) in malformed(&stored) {
            legacy_exact(&bytes, &stored);
            fs::write(&path, &bytes).unwrap();
            assert!(all_entries(&path).is_err(), "{name}");
            assert_eq!(fs::read(&path).unwrap(), bytes);
        }
        #[cfg(unix)]
        {
            fs::write(&path, &stored).unwrap();
            let linked = root.join("linked.pcbak");
            std::os::unix::fs::symlink(&path, &linked).unwrap();
            assert!(all_entries(&linked).is_err());
            assert_eq!(fs::read(&path).unwrap(), stored);
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn earlier_private_copy_rebuilds_verified_cover_without_changing_the_kept_version() {
        use crate::history_size_tests::{gpu, new_canvas, opened};
        let gpu = gpu().expect("actual native GPU required for private earlier copy");
        let root = folder("earlier-private-stale-thumbnail");
        fs::create_dir_all(&root).unwrap();
        let gallery = crate::ArtworkStore::open(text(&root));
        let source = PathBuf::from(gallery.new_folder(None));
        let s = new_canvas(&gpu, 12, 10);
        s.insert_image(crate::ThumbnailImage { width: 12, height: 10, rgba: [0, 0, 255, 255].repeat(120) }, false)
            .unwrap();
        let private = s
            .insert_image(crate::ThumbnailImage { width: 12, height: 10, rgba: [255, 0, 0, 255].repeat(120) }, true)
            .unwrap();
        let full = s.canvas_thumbnail(12).unwrap();
        let filtered = s.time_lapse_frame(12).unwrap();
        assert_ne!(full, filtered);
        assert!(s.save_if_idle(text(&source)).unwrap());
        drop(s);
        let red = super::super::png_of(12, 10, &full.rgba).unwrap();
        fs::write(source.join("thumbnail.png"), &red).unwrap();
        assert!(crate::previous::keep(&source, crate::previous::Why::Opened).unwrap());
        let kept = source.join(crate::previous::FOLDER);
        let note = fs::read(kept.join("kept.txt")).unwrap();
        let document = fs::read(kept.join("artwork.json")).unwrap();
        assert_eq!(fs::read(kept.join("thumbnail.png")).unwrap(), red);
        let offer = gallery.earlier_copy_offer(text(&source)).unwrap();
        let copy = PathBuf::from(gallery.copy_earlier_version(text(&source), offer.clone()).unwrap());
        assert_ne!(copy, source);
        assert_eq!(gallery.list(None).len(), 2);
        let (_, _, rgba) =
            crate::brush_files::thumbnail_pixels(&fs::read(copy.join("thumbnail.png")).unwrap()).unwrap();
        assert_eq!(rgba, filtered.rgba);
        assert_eq!(fs::read(copy.join("artwork.json")).unwrap(), document);
        assert_eq!(fs::read(source.join("thumbnail.png")).unwrap(), red);
        assert_eq!(fs::read(kept.join("thumbnail.png")).unwrap(), red);
        assert_eq!(fs::read(kept.join("kept.txt")).unwrap(), note);
        assert_eq!(gallery.earlier_copy_offer(text(&source)), Some(offer));
        let recovered = opened(&copy, &gpu);
        assert!(recovered.layers().iter().find(|l| l.id == private).unwrap().private);
        assert_eq!(recovered.canvas_thumbnail(12).unwrap(), full);
        assert_eq!(recovered.time_lapse_frame(12).unwrap(), filtered);
        drop(recovered);
        assert_eq!(gpu.errors(), 0);
        drop(gallery);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn restored_private_thumbnail_uses_verified_public_pixels_not_stale_cover() {
        use crate::history_size_tests::{gpu, new_canvas, opened};
        let gpu = gpu().expect("actual native GPU required for private backup restore");
        let root = folder("backup-private-stale-thumbnail");
        fs::create_dir_all(&root).unwrap();
        let source = root.join("original");
        let archive = root.join("private.pcbak");
        let s = new_canvas(&gpu, 12, 10);
        let public = s
            .insert_image(crate::ThumbnailImage { width: 12, height: 10, rgba: [0, 0, 255, 255].repeat(120) }, false)
            .unwrap();
        let private = s
            .insert_image(crate::ThumbnailImage { width: 12, height: 10, rgba: [255, 0, 0, 255].repeat(120) }, true)
            .unwrap();
        let full = s.canvas_thumbnail(12).unwrap();
        let filtered = s.time_lapse_frame(12).unwrap();
        assert_eq!(&full.rgba[..4], &[255, 0, 0, 255]);
        assert_eq!(&filtered.rgba[..4], &[0, 0, 255, 255]);
        assert!(s.save_if_idle(text(&source)).unwrap());
        drop(s);
        // Deliberately archive a structurally valid but stale private-red
        // display derivative: manifest integrity alone cannot identify it.
        let red = super::super::png_of(12, 10, &full.rgba).unwrap();
        fs::write(source.join("thumbnail.png"), &red).unwrap();
        let want = export_saved_native_backup(&source, &archive, &|| false, &|_| {}).unwrap();
        let archived = fs::read(&archive).unwrap();
        let zip = LegacyZipReader::new(&archived).unwrap();
        let originals: Vec<_> =
            zip.names().filter(|n| *n != MANIFEST).map(|n| (n.to_owned(), zip.read(n).unwrap())).collect();
        assert_eq!(zip.read("thumbnail.png").unwrap(), red);
        let gallery = crate::ArtworkStore::open(text(&root.join("gallery")));
        let (made, back) = gallery.restore_native_backup(&archive, None, &|| false, &|_| {}).unwrap();
        assert_eq!(back, want);
        assert_eq!(gallery.list(None).len(), 1);
        let made = PathBuf::from(made);
        // Before opening the restored artwork for editing, its public cover
        // is actual filtered native pixels, not the stale full composite.
        let png = fs::read(made.join("thumbnail.png")).unwrap();
        let (w, h, rgba) = crate::brush_files::thumbnail_pixels(&png).unwrap();
        assert_eq!((w, h), (12, 10));
        assert_eq!(rgba, filtered.rgba);
        for (n, bytes) in &originals {
            assert_eq!(&fs::read(source.join(n)).unwrap(), bytes);
            if n != "thumbnail.png" {
                assert_eq!(&fs::read(made.join(n)).unwrap(), bytes);
            }
        }
        assert_eq!(fs::read(&archive).unwrap(), archived);
        let recovered = opened(&made, &gpu);
        assert!(recovered.layers().iter().find(|l| l.id == private).unwrap().private);
        assert!(!recovered.layers().iter().find(|l| l.id == public).unwrap().private);
        assert_eq!(recovered.canvas_thumbnail(12).unwrap(), full);
        assert_eq!(recovered.time_lapse_frame(12).unwrap(), filtered);
        assert!(recovered.undo().is_some());
        assert!(recovered.redo().is_some());
        assert_eq!(recovered.canvas_thumbnail(12).unwrap(), full);
        drop(recovered);
        // An unavailable derivative must never leave the old pixels behind.
        publish_restored_thumbnail(&made, RestoredThumbnail::Private(None)).unwrap();
        assert!(!made.join("thumbnail.png").exists());
        assert!(made.join("artwork.json").exists());
        assert_eq!(gpu.errors(), 0);
        drop(gallery);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn actual_native_backup_strict_archive_refusal_preserves_gallery_source_and_history() {
        use crate::history_size_tests::{gpu, new_canvas, opened};
        let gpu = gpu().expect("actual native GPU required for the backup restore witness");
        let root = folder("backup-exact-native-restore");
        fs::create_dir_all(&root).unwrap();
        let source = root.join("original");
        let archive = root.join("exact.pcbak");
        let gallery_root = root.join("gallery");
        let s = new_canvas(&gpu, 12, 10);
        let id = s.shared.lock().doc.current().0;
        assert!(s.rename_layer(id, "Portable original pixels".into()));
        s.set_color(1.0, 0.0, 0.0);
        assert!(s.fill_layer(id));
        let red = s.copy_layer_contents(id).unwrap().rgba;
        assert_eq!(red, [255, 0, 0, 255].repeat(120));
        s.set_color(0.0, 0.0, 1.0);
        assert!(s.fill_layer(id));
        let blue = s.copy_layer_contents(id).unwrap().rgba;
        assert_ne!(red, blue);
        assert!(s.undo().is_some());
        assert_eq!(s.copy_layer_contents(id).unwrap().rgba, red);
        assert!(s.save_if_idle(text(&source)).unwrap());
        drop(s);
        let want = export_saved_native_backup(&source, &archive, &|| false, &|_| {}).unwrap();
        let good = fs::read(&archive).unwrap();
        let old = LegacyZipReader::new(&good).unwrap();
        let originals: Vec<_> =
            old.names().filter(|n| *n != MANIFEST).map(|name| (name.to_owned(), old.read(name).unwrap())).collect();
        assert!(originals.iter().any(|(n, _)| n.starts_with("history/")));
        let gallery = crate::ArtworkStore::open(text(&gallery_root));
        assert!(gallery.list(None).is_empty());
        // Genuine original v1 archive plus equally exact valid signed
        // descriptor and DEFLATE repacks. Each restores through the actual Gallery
        // import journal and native GPU verification, including redo.
        for (name, bytes) in [
            ("original", good.clone()),
            ("descriptor", add_descriptor(&good, true)),
            ("deflated", repack_deflated(&good)),
        ] {
            let path = root.join(format!("positive-{name}.pcbak"));
            fs::write(&path, &bytes).unwrap();
            let (made, back) = gallery.restore_native_backup(&path, None, &|| false, &|_| {}).unwrap();
            assert_eq!(back, want);
            let made = PathBuf::from(made);
            assert_ne!(made, source);
            for (n, expected) in &originals {
                assert_eq!(&fs::read(made.join(n)).unwrap(), expected);
            }
            let recovered = opened(&made, &gpu);
            assert_eq!(recovered.copy_layer_contents(id).unwrap().rgba, red);
            assert!(recovered.redo().is_some());
            assert_eq!(recovered.copy_layer_contents(id).unwrap().rgba, blue);
            assert!(recovered.undo().is_some());
            assert_eq!(recovered.copy_layer_contents(id).unwrap().rgba, red);
            drop(recovered);
            assert_eq!(fs::read(&path).unwrap(), bytes);
        }
        assert_eq!(gallery.list(None).len(), 3);
        let listed = || fs::read_dir(&gallery_root).unwrap().map(|e| e.unwrap().file_name()).collect::<BTreeSet<_>>();
        let before = listed();
        for (name, bytes) in malformed(&good) {
            legacy_exact(&bytes, &good);
            let path = root.join(format!("refused-{name}.pcbak"));
            fs::write(&path, &bytes).unwrap();
            assert!(gallery.restore_native_backup(&path, None, &|| false, &|_| {}).is_err(), "{name}");
            assert_eq!(gallery.list(None).len(), 3);
            assert_eq!(listed(), before, "no partially published or stranded import directory: {name}");
            assert_eq!(fs::read(&path).unwrap(), bytes);
            for (n, expected) in &originals {
                assert_eq!(&fs::read(source.join(n)).unwrap(), expected);
            }
        }
        assert_eq!(fs::read(&archive).unwrap(), good);
        assert_eq!(gpu.errors(), 0);
        drop(gallery);
        fs::remove_dir_all(root).unwrap();
        eprintln!(
            "STRICT NATIVE BACKUP EXECUTED: complete legacy-v1, descriptor and deflated restore, actual redo, ten byte-equivalent malformed containers refused without publication."
        );
    }
}
